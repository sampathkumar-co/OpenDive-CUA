"""Explicitly opted-in Windows fixture. Independent UIA and WPF object checks."""
import pathlib,os,tempfile,time
from navigation import navigate
from owned import OwnedTree
from replay_session import Session,eligible,oracle

base=pathlib.Path(__file__).resolve().parent
binary=str(base.parents[1]/"target/debug/opendive.exe")
if not __debug__ or os.environ.get("OPENDIVE_PHYSICAL_VALIDATION")!="1":raise SystemExit("opt in required")
cases=[
 ("details+choices",[dict(op="open",role=50019,name="Details"),dict(op="expand",role=50003,name="Choices")]),
 ("menu",[dict(op="open",role=50011,name="Inspect")])]
with tempfile.TemporaryDirectory() as td:
    errors=[]
    for tag,goals in cases:
        proof=pathlib.Path(td)/(tag+".txt")
        exe=str(pathlib.Path(os.environ["SystemRoot"])/"System32/WindowsPowerShell/v1.0/powershell.exe")
        tree=OwnedTree(exe,["-STA","-NoProfile","-NonInteractive","-File",str(base/"navigation.ps1"),str(proof)])
        try:
            def approve(a):
                target=a["target"]
                return (tree.owns(target["root"]["pid"]) and
                        target["root"]["name"]=="OpenDive navigation fixture" and
                        (a["type"],target["automation_id"]) in {
                          ("desktop_uia_select","details-tab"),
                          ("desktop_uia_expand","choices"),
                          ("desktop_uia_expand","inspect-parent")})
            with Session(binary) as s:
                result=navigate(tree,eligible,s,goals,oracle,approve)
                assert proof.read_text().splitlines()==[tag]
                print(tag,result,flush=True)
        except Exception as exc:
            errors.append((tag,repr(exc)[:320],proof.exists()))
        finally:
            assert tree.close()
    assert not errors,errors
