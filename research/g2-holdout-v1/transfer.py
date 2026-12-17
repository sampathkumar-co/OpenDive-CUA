"""One-step G2 transfer probes on disposable generated WPF controls."""
import json, os, random, tempfile
from pathlib import Path
from owned import OwnedTree, resolve, candidates
from capabilities import plan, identity
from replay_session import Session, eligible, oracle

base = Path(__file__).resolve().parent
binary = str(base.parents[1]/"target/debug/opendive.exe")
exe = os.path.expandvars(r"%SystemRoot%\System32\WindowsPowerShell\v1.0\powershell.exe")
roles = {"TabItem":50019, "ListBoxItem":50007, "TextBox":50004, "ComboBox":50003}


def run(folder, seed, kind, duplicate):
    rng = random.Random(seed)
    token = lambda: "K" + str(rng.getrandbits(48))
    label, key, title = token(), token(), token()
    goal = dict(role=roles[kind], name=label, op="open")
    if kind == "TextBox":
        goal.update(op="edit", value=token())
    def item(name, aid, text):
        props = f'Name="{name}" AutomationProperties.Name="{text}" AutomationProperties.AutomationId="{aid}"'
        inner = {"TabItem":' Header="'+text+'"', "ListBoxItem":' Content="'+text+'"',
                 "TextBox":' Text="initial"', "ComboBox":''}[kind]
        content = '<ComboBoxItem Content="One"/>' if kind=="ComboBox" else ''
        return f'<{kind} {props}{inner}>{content}</{kind}>'
    pair = [item("A",key,label), item("B",token(),label if duplicate else label+"X")]
    rng.shuffle(pair)
    body = "".join(pair)
    if kind in ("TabItem","ListBoxItem"):
        parent = "TabControl" if kind=="TabItem" else "ListBox"
        body = f'<{parent} SelectedIndex="0"><{kind}/>{body}</{parent}>'
    for _ in range(seed%3):
        body = "<GroupBox><StackPanel>"+body+"</StackPanel></GroupBox>"
    blocks = [body, f'<Button Content="{label}"/>', '<TextBlock Text="Other"/>'*rng.randint(1,4)]
    rng.shuffle(blocks)
    xml = ('<Window xmlns="http://schemas.microsoft.com/winfx/2006/xaml/presentation" '
           f'Title="{title}" ShowActivated="False" Width="540" Height="330">'
           '<StackPanel>'+''.join(blocks)+'</StackPanel></Window>')
    (folder/"window.xml").write_text(xml)
    events = folder/"events"
    row = dict(kind=kind, seed=seed, duplicate=duplicate, passed=False)
    tree = OwnedTree(exe,["-STA","-NoProfile","-NonInteractive","-File",str(base/"transfer.ps1"),str(folder)])
    try:
        with Session(binary) as session:
            try:
                root,c,scope = resolve(tree,eligible,session,goal,row)
            except RuntimeError as err:
                if duplicate and "ambiguous control" in str(err) and row.get("matches")==2:
                    row.update(passed=not events.exists(), refused=True)
                    return row
                raise
            assert not duplicate, "ambiguous target resolved"
            before = oracle(root,goal)
            action, check = plan(c,goal,before)
            t = action["target"]
            assert root["name"]==title and t["automation_id"]==key
            assert tree.owns(root["pid"]) and candidates(tree,eligible)==scope
            assert action["type"] in ("desktop_uia_select","desktop_uia_set_value","desktop_uia_expand")
            assert not events.exists()
            reply = session.act(action)
            row.update(dispatch_us=reply["dispatch_us"], verified=reply["verified"])
            after = oracle(root,goal)
            identity(c,after)
            assert tree.owns(root["pid"]) and reply["verified"] and check(after)
            assert events.read_text().splitlines()==[key], "incorrect app event"
            row["passed"]=True
    except Exception as e:
        row.update(error=repr(e)[:250])
    finally:
        row["event"]=events.exists()
        assert tree.close()
    return row


if __name__=="__main__":
    if not __debug__ or os.environ.get("OPENDIVE_PHYSICAL_VALIDATION")!="1":
        raise SystemExit("opt in required")
    results=[]
    for i,kind in enumerate(roles):
        for j in range(4):
            with tempfile.TemporaryDirectory() as folder:
                result=run(Path(folder),27180+12*i+j,kind,j==3)
                print(json.dumps(result),flush=True)
                results.append(result)
    raise SystemExit(int(not all(r["passed"] for r in results)))
