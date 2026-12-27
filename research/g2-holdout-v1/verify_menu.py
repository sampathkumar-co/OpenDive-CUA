"""Independent open-menu check. Never activates a menu command or modifies the frozen score."""
import hashlib,json,os,pathlib
from owned import OwnedTree
from navigation import navigate
from replay_session import Session,eligible,oracle

if not __debug__ or os.environ.get("OPENDIVE_PHYSICAL_VALIDATION")!="1":raise SystemExit("opt in required")
here=pathlib.Path(__file__).resolve().parent
raw=(here/"manifest.json").read_text(encoding="utf8")
assert hashlib.sha256(raw.encode()).hexdigest()=="ea377905fc5ad36df468525112f2b1c7c5c0ae44b3f7c13c2f245f9fb0a1f88e"
binary=str(here.parents[1]/"target/debug/opendive.exe")
for app in json.loads(raw)["apps"]:
    menus=[g for g in app["goals"] if g["role"]==50011 and g["op"]=="select" and "name" in g]
    exe=os.path.expandvars(app["exe"])
    if not menus or not os.path.isfile(exe) or any("{fixture}" in arg for arg in app["args"]):continue
    for menu in menus:
        for rep in range(3):
            tree=OwnedTree(exe,app["args"])
            row=dict(app=app["id"],goal=menu["id"],rep=rep+1,verified=False,qualification=False)
            try:
                goal=dict(op="expand",role=menu["role"],name=menu["name"])
                def approve(a):
                    t=a["target"]
                    return (a["type"]=="desktop_uia_expand" and t["role"]==goal["role"]
                            and t["name"]==goal["name"] and tree.owns(t["root"]["pid"]))
                with Session(binary) as s:
                    row["actions"]=navigate(tree,eligible,s,[goal],oracle,approve)
                    row["verified"]=True
            except Exception as e:row["error"]=repr(e)[:220]
            finally:assert tree.close()
            print(json.dumps(row),flush=True)
