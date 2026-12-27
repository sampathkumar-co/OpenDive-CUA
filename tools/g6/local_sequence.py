"""Real supervised composite local reuse, no model credentials."""
import argparse,json,os,subprocess,tempfile
from pathlib import Path
from transfer import provision_windows_fixture

# This harness answers approvals itself. Plain piped input is refused by default.
os.environ.setdefault("OPENDIVE_SUPERVISED_STDIN", "1")
p=argparse.ArgumentParser();p.add_argument("exe",type=Path);p.add_argument("out",type=Path);a=p.parse_args()
a.out.mkdir(parents=True,exist_ok=False);exe=a.exe.resolve()
env=os.environ.copy();env.pop("OPENDIVE_API_KEY",None);env.pop("OPENDIVE_MODEL",None)
rows=[]
with tempfile.TemporaryDirectory(prefix="g6-sequence-",dir=os.environ.get("RUNNER_TEMP") if os.name=="nt" else None) as td:
 root=Path(td);w=root/"workspace";c=root/"cache";w.mkdir();c.mkdir()
 for name in ("reports","archives","projects","notes","invoices"):
  (w/name).mkdir();(w/name/"item.txt").write_text(name)
 provision_windows_fixture(root,w)
 req=root/"request.json";pf=root/"plan.json"
 def step(op,path):return {"type":op,"path":path}
 for ops in (("list","exists"),("exists","list","exists")):
  pf.write_text(json.dumps({"version":1,"steps":[step(op,"reports") for op in ops]}))
  r=subprocess.run([str(exe),"skill","--trusted-workspace","train-auto",str(w),str(c),str(pf)],input="y\n"*10,text=True,capture_output=True,env=env,timeout=40)
  assert r.returncode==0,r.stderr
 cases=[
 ("list archives; check if projects exists",[step("list","archives"),step("exists","projects")]),
 ("Could you show files in invoices; is notes present",[step("list","invoices"),step("exists","notes")]),
 ("check if notes exists; list the archives directory; is invoices present",[step("exists","notes"),step("list","archives"),step("exists","invoices")]),
 ("exists projects; show files in notes; check file archives",[step("exists","projects"),step("list","notes"),step("exists","archives")])]
 for intent,steps in cases:
  req.write_text(json.dumps({"kind":"natural","intent":intent,"use_skills":True,"local_first":True}))
  r=subprocess.run([str(exe),"skill","--trusted-workspace","agent",str(w),str(c),str(req),"--cloud"],input="y\n"*(2+len(steps)),text=True,capture_output=True,env=env,timeout=40)
  events=[json.loads(x) for x in r.stdout.splitlines() if x.startswith("{")]
  done=[e for e in events if e.get("verified") is True and e.get("source")=="grounded_local_reuse"]
  plan=[e["plan"] for e in events if "plan" in e]
  actual=[e for e in events if "observation_sha256" in e]
  ok=r.returncode==0 and len(done)==1 and done[0]["model_calls"]==0 and plan==[{"version":1,"steps":steps}] and len(actual)==len(steps) and all(e["ok"] for e in actual)
  rows.append({"intent":intent,"verified":ok,"kind":"composite","stderr":r.stderr[-1000:] if not ok else ""})
 for intent in ("list archives; delete reports","list archives; list missing","list archives; list reports","list archives; read reports","list archives;"):
  req.write_text(json.dumps({"kind":"natural","intent":intent,"use_skills":True,"local_first":True}))
  r=subprocess.run([str(exe),"skill","--trusted-workspace","agent",str(w),str(c),str(req),"--cloud"],input="y\ny\nn\n",text=True,capture_output=True,env=env,timeout=30)
  rows.append({"intent":intent,"kind":"denial","verified":r.returncode!=0 and "model consent denied" in r.stderr and not r.stdout.strip(),"stderr":r.stderr[-1000:]})
summary={"scope":"explicit grounded semicolon sequences; no model inference","planned":len(rows),"verified":sum(r["verified"] for r in rows),"composite_verified":sum(r["verified"] and r["kind"]=="composite" for r in rows),"qualification":False}
(a.out/"trials.json").write_text(json.dumps(rows,indent=2));(a.out/"summary.json").write_text(json.dumps(summary,indent=2))
print("G6_LOCAL_SEQUENCE",json.dumps(summary),flush=True)
assert all(r["verified"] for r in rows),rows
