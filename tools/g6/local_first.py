"""Real worker reuse of locally grounded requests, no provider key.
The cold comparison denies model consent; NOT an actual model speed comparison.
"""
import argparse,json,os,subprocess,tempfile,time,hashlib
from pathlib import Path
from transfer import provision_windows_fixture

# This harness answers approvals itself. Plain piped input is refused by default.
os.environ.setdefault("OPENDIVE_SUPERVISED_STDIN", "1")
p=argparse.ArgumentParser();p.add_argument("exe",type=Path);p.add_argument("out",type=Path);a=p.parse_args()
a.out.mkdir(parents=True,exist_ok=False);exe=a.exe.resolve()
env=os.environ.copy();env.pop("OPENDIVE_API_KEY",None);env.pop("OPENDIVE_MODEL",None)
rows=[]
with tempfile.TemporaryDirectory(prefix="g6-local-first-",dir=os.environ.get("RUNNER_TEMP") if os.name=="nt" else None) as td:
 root=Path(td);w=root/"workspace";c=root/"cache";w.mkdir();c.mkdir()
 for name in ("reports","archives","projects","notes"):
  (w/name).mkdir();(w/name/"item.txt").write_text(name)
 provision_windows_fixture(root,w)
 req=root/"request.json";pf=root/"plan.json"
 for op in ("list","exists"):
  pf.write_text(json.dumps({"version":1,"steps":[{"type":op,"path":"reports"}]}))
  r=subprocess.run([str(exe),"skill","--trusted-workspace","train-auto",str(w),str(c),str(pf)],input="y\n"*6,text=True,capture_output=True,env=env,timeout=30)
  assert r.returncode==0,r.stderr
 cases=[("List the archives directory","list","archives"),("show files in projects","list","projects"),
        ("Could you list the notes folder?","list","notes"),("check if archives exists","exists","archives"),
        ("is projects present","exists","projects"),("Please check file notes","exists","notes")]
 for i,(intent,op,target) in enumerate(cases):
  for warm in (False,True):
   req.write_text(json.dumps({"kind":"natural","intent":intent,"use_skills":warm,"local_first":True}))
   r=subprocess.run([str(exe),"skill","--trusted-workspace","agent",str(w),str(c),str(req),"--cloud"],input="y\ny\n"+("y\n" if warm else "n\n"),text=True,capture_output=True,env=env,timeout=40)
   events=[json.loads(x) for x in r.stdout.splitlines() if x.startswith("{")]
   completion=[x for x in events if x.get("verified") is True and "model_calls" in x]
   planned=[x for x in events if "plan" in x]
   expected={"version":1,"steps":[{"type":op,"path":target}]}
   ok=(r.returncode==0 and len(completion)==1 and completion[0]["model_calls"]==0 and completion[0]["source"]=="grounded_local_reuse" and len(planned)==1 and planned[0]["plan"]==expected) if warm else (r.returncode!=0 and "model consent denied" in r.stderr and not completion)
   rows.append({"case":i,"warm":warm,"verified":ok,"model_attempt":any(x.get("event")=="model_call_attempt" for x in events),"stderr":r.stderr[-1000:] if not ok else ""})
 # Negative control: unsupported requests never auto-execute.
 for intent in ("delete archives","list missing","read notes","don't list archives"):
  req.write_text(json.dumps({"kind":"natural","intent":intent,"use_skills":True,"local_first":True}))
  r=subprocess.run([str(exe),"skill","--trusted-workspace","agent",str(w),str(c),str(req),"--cloud"],input="y\ny\nn\n",text=True,capture_output=True,env=env,timeout=30)
  rows.append({"case":intent,"warm":False,"verified":r.returncode!=0 and "model consent denied" in r.stderr and not r.stdout.strip(),"model_attempt":"model_call_attempt" in r.stdout})
summary={"scope":"bounded grounded local requests; cold model consent denied, no paid inference","planned":len(rows),"verified":sum(r["verified"] for r in rows),"warm_verified":sum(r["verified"] and r["warm"] for r in rows),"model_attempts":sum(r["model_attempt"] for r in rows),"qualification":False}
(a.out/"trials.json").write_text(json.dumps(rows,indent=2))
(a.out/"summary.json").write_text(json.dumps(summary,indent=2))
print("G6_LOCAL_FIRST",json.dumps(summary),flush=True)
assert all(r["verified"] and not r["model_attempt"] for r in rows),rows
