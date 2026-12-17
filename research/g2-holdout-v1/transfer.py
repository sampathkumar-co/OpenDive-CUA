"""One-step G2 transfer probes on disposable generated WPF controls."""
import json, os, random, tempfile, sys, time
from pathlib import Path
from owned import OwnedTree, resolve, candidates
from capabilities import plan, identity
from replay_session import Session, eligible, oracle

base = Path(__file__).resolve().parent
binary = str(base.parents[1]/"target/debug/opendive.exe")
exe = os.path.expandvars(r"%SystemRoot%\System32\WindowsPowerShell\v1.0\powershell.exe")
roles = {"TabItem":50019, "ListBoxItem":50007, "TextBox":50004, "ComboBox":50003}


def run(folder, seed, kind, duplicate, negotiated=False, structured=False):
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
        with Session(str(base.parents[1]/"target/release/opendive.exe") if negotiated else binary,goals=structured) as session:
            if negotiated:
                # Native window discovery is independent of the broker.
                deadline=time.monotonic()+8
                prev=[]
                while time.monotonic()<deadline:
                    time.sleep(.2)
                    roots=candidates(tree,eligible)
                    if roots==prev and len(roots)==1:break
                    prev=roots
                else:raise RuntimeError("fixture unavailable")
                root=roots[0]
                assert root["name"]==title and tree.owns(root["pid"])
                assert not events.exists()
                if not duplicate:
                    before=oracle(root,goal)
                    assert before["name"]==label and before["automation_id"]==key and before["selected"] is False
                if structured:
                    from structured_selection import select_goal,process_created
                    def check_target(t):
                        assert t["automation_id"]==key and t["runtime"]
                    def before_write():
                        assert not events.exists() and candidates(tree,eligible)==roots
                    result=select_goal(session,root,process_created(tree,root["pid"]),goal["role"],label,"desktop_uia_select",check_target,before_write,
                                       "selection target absent or ambiguous" if duplicate else None)
                    if duplicate:
                        assert result["refused"] and not events.exists()
                    else:
                        after=oracle(root,goal)
                        assert result["verified"] and after["name"]==label and after["automation_id"]==key and after["selected"] is True
                        assert events.read_text().splitlines()==[key]
                    row.update(result,passed=True,route="structured")
                    return row
                try:
                    proposal=session.act(dict(type="desktop_selection_observe",window=root,role=goal["role"],name=label))
                except RuntimeError as err:
                    if duplicate and "selection target absent or ambiguous" in str(err):
                        assert not events.exists()
                        row.update(passed=True,refused=True,route="negotiated")
                        return row
                    raise
                assert not duplicate and proposal["authorization"]=="proposal_only" and proposal["input_dispatched"] is False
                action=proposal["action"];t=action["target"]
                assert action["type"]=="desktop_uia_select","genuine modern UIA must not be replaced by legacy route"
                assert t["root"]==root and t["role"]==goal["role"] and t["name"]==label and t["automation_id"]==key and t["runtime"]
                assert not events.exists() and candidates(tree,eligible)==roots
                reply=session.act(action)
                after=oracle(root,goal)
                assert after["name"]==label and after["automation_id"]==key and after["selected"] is True
                assert reply["verified"] and events.read_text().splitlines()==[key]
                row.update(passed=True,verified=True,route=action["type"],dispatch_us=reply["dispatch_us"])
                return row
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
    structured=sys.argv[1:]==["--structured-selection"]
    negotiated=structured or sys.argv[1:]==["--selection-resolver"]
    assert negotiated or not sys.argv[1:], "unknown campaign mode"
    results=[]
    for i,kind in enumerate(roles):
        if negotiated and kind not in ("TabItem","ListBoxItem"):continue
        for j in range(4):
            with tempfile.TemporaryDirectory() as folder:
                result=run(Path(folder),(46100 if structured else 27180)+12*i+j,kind,j==3,negotiated,structured)
                print(json.dumps(result),flush=True)
                results.append(result)
    if negotiated:
        verified=sum(r.get("passed") and r.get("verified",False) and not r["duplicate"] for r in results)
        refused=sum(r.get("passed") and r.get("refused",False) and r["duplicate"] for r in results)
        print("G2_STRUCTURED_WPF_RESULT" if structured else "G2_WPF_NEGOTIATION_RESULT",json.dumps(dict(planned=8,received=len(results),verified_mutations=verified,mutation_trials=6,verified_refusals=refused,refusal_trials=2,qualification=False)),flush=True)
        raise SystemExit(int(len(results)!=8 or verified!=6 or refused!=2))
    raise SystemExit(int(not all(r["passed"] for r in results)))
