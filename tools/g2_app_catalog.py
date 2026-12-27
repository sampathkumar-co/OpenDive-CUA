"""Actual native catalog/identity protocol. No app-specific engine logic.
By default only read metadata of the disposable test-owned fixture.
Activation test is separately opted in: it may open/reuse an app, never closes it.
"""
import argparse,ctypes as C,json,os,pathlib,subprocess,time,queue,threading
from ctypes import wintypes as W

# This harness answers approvals itself. Plain piped input is refused by default.
os.environ.setdefault("OPENDIVE_SUPERVISED_STDIN", "1")
p=argparse.ArgumentParser();p.add_argument("--test-registration",action="store_true");p.add_argument("--binary",required=True);p.add_argument("--fixture",required=True);p.add_argument("--activate-name");a=p.parse_args()
assert os.name=="nt"
binary=str(pathlib.Path(a.binary).resolve());fixture=str(pathlib.Path(a.fixture).resolve())
class Session:
 def __enter__(self):
  self.p=subprocess.Popen([binary,"desktop-session","--execute","--trusted-desktop-session"],stdin=subprocess.PIPE,stdout=subprocess.PIPE,stderr=subprocess.DEVNULL,text=True,encoding="utf8")
  self.q=queue.Queue()
  def pump():
   for line in self.p.stdout:self.q.put(line)
   self.q.put(None)
  threading.Thread(target=pump,daemon=True).start();assert self.read()["ready"];return self
 def read(self):
  line=self.q.get(timeout=22);assert line is not None,"worker closed";return json.loads(line)
 def act(self,action,approve=True):
  self.p.stdin.write(json.dumps(action)+"\n");self.p.stdin.flush();v=self.read()
  assert v["approval_required"] and v["action"]==action,v
  self.p.stdin.write(("y" if approve else "n")+"\n");self.p.stdin.flush()
  if not approve:
   assert self.p.wait(timeout=20)!=0;return None
  v=self.read();assert v["ok"],v;return v["observation"]
 def __exit__(self,*_):
  if self.p.poll() is None:self.p.stdin.close()
  try:self.p.wait(timeout=5)
  except subprocess.TimeoutExpired:self.p.kill();self.p.wait(timeout=5)
def act(action,approve=True):
 with Session() as s:return s.act(action,approve)
def row(name,fn):
 try:result=fn();r={"case":name,"verified":True,"details":result}
 except Exception as e:r={"case":name,"verified":False,"error":repr(e)[:1000]}
 print("G2_APP_TRIAL",json.dumps(r),flush=True);return r
def search(q):
 v=act({"type":"desktop_app_catalog","query":q});assert v["authorization"]=="observation_only";return v
def catalog_match():
 v=search("Calculator")
 assert v["apps"] and any("calc" in (x["name"]+x["app_id"]).lower() for x in v["apps"]),v
 return {"matches":len(v["apps"]),"truncated":v["truncated"]}
def absent():
 v=search("OpenDiveAbsentFixture_8291859");assert v["apps"]==[] and not v["truncated"],v
 return {"matches":0}
def classic_catalog():
 v=act({"type":"desktop_classic_app_catalog","query":"exe"})
 assert v["authorization"]=="observation_only" and len(v["registrations"])<=64,v
 for item in v["registrations"]:
  assert item["executable_name"].lower().endswith(".exe") and pathlib.PureWindowsPath(item["registered_path"]).is_absolute(),item
 return {"registrations":len(v["registrations"]),"truncated":v["truncated"],"unresolved_views":v["unresolved_views"]}
def classic_absent():
 v=act({"type":"desktop_classic_app_catalog","query":"OpenDiveAbsentFixture_8291859"})
 assert v["registrations"]==[] and not v["truncated"],v
 return {"matches":0,"unresolved_views":v["unresolved_views"]}
def denied():
 act({"type":"desktop_app_catalog","query":"Calculator"},False);return {"denied":True}
def owned_identity():
 child=subprocess.Popen([fixture,"907"],stdout=subprocess.DEVNULL,stderr=subprocess.DEVNULL)
 try:
  time.sleep(.7)
  with Session() as s:
   snapshot=s.act({"type":"desktop_inspect"});matches=[w for w in snapshot["windows"] if w["pid"]==child.pid];assert len(matches)==1,matches
   v=s.act({"type":"desktop_window_identity","window":matches[0]})
   assert v["pid"]==child.pid and v["image_name"].lower()==pathlib.Path(fixture).name.lower() and v["process_created"]>0 and not v["owned_process"]
   return {"pid_verified":True,"image_verified":True,"app_id":v["app_id"]}
 finally:
  if child.poll() is None:child.terminate();child.wait(timeout=5)
def activate():
 v=search(a.activate_name);matches=[x for x in v["apps"] if x["name"].casefold()==a.activate_name.casefold() and "!" in x["app_id"]]
 assert len(matches)==1 and not v["truncated"],v
 action={"type":"desktop_app_activate","app":matches[0],"allow_existing":True}
 act(action,False)
 before=act({"type":"desktop_inspect"})
 assert not before["truncated"]
 v=act(action)
 assert v["scope_proposal"]["app_id"]==matches[0]["app_id"] and not v["owned_process"] and not v["task_completed"] and not v["input_dispatched"],v
 scope=v["scope_proposal"]
 assert v["verified"] and v["authorization"]=="activation_only" and not v["automatic_cleanup"]
 assert scope["verified"] and scope["authorization"]=="observation_only" and not scope["owned_process"]
 assert v["activation_pid"]>0 and scope["process_created"]>0
 assert v["window_match"]==("activation_pid" if scope["pid"]==v["activation_pid"] else "new_window_same_app")
 if v["window_match"]=="new_window_same_app":
  assert scope["window"]["handle"] not in {w["handle"] for w in before["windows"]}
 observed=act({"type":"desktop_window_identity","window":scope["window"]})
 assert all(observed[k]==value for k,value in scope.items()),"scope changed after activation"
 return {"verified_app_identity":True,"window_match":v["window_match"],"ready_us":v["ready_us"],"automatic_cleanup":False}
rows=[row("catalog_search",catalog_match),row("absent",absent),row("denied",denied),row("classic_window_identity",owned_identity),row("classic_registered_catalog",classic_catalog),row("classic_registered_absent",classic_absent)]
if a.activate_name:rows.append(row("explicit_packaged_activation",activate))
summary={"planned":len(rows),"verified":sum(r["verified"] for r in rows),"qualification":False,"activation_requested":bool(a.activate_name)}
print("G2_APP_RESULT",json.dumps(summary),flush=True)
assert all(r["verified"] for r in rows)

if a.test_registration:
 assert os.environ.get("GITHUB_ACTIONS")=="true" and os.environ.get("RUNNER_ENVIRONMENT")=="github-hosted"
 import winreg,uuid,hashlib,shutil,tempfile
 with tempfile.TemporaryDirectory() as td:
  name="OpenDiveTest"+uuid.uuid4().hex+".exe"
  image=pathlib.Path(td).resolve()/name
  shutil.copyfile(fixture,image)
  reg=r"SOFTWARE\Microsoft\Windows\CurrentVersion\App Paths"+"\\"+name
  hive=winreg.HKEY_LOCAL_MACHINE
  with winreg.CreateKeyEx(hive,reg,0,winreg.KEY_WRITE|winreg.KEY_WOW64_64KEY) as key:
   winreg.SetValueEx(key,"",0,winreg.REG_SZ,str(image))
  try:
   regs=act({"type":"desktop_classic_app_catalog","query":name})["registrations"]
   matches=[x for x in regs if x["source"]=="machine64" and x["registered_path"]==str(image)]
   assert len(matches)==1,regs
   action={"type":"desktop_launch_registered","app":matches[0],"sha256":hashlib.sha256(image.read_bytes()).hexdigest()}
   act(action,False)
   with Session() as s:
    bad=dict(action,sha256="0"*64)
    s.p.stdin.write(json.dumps(bad)+"\n");s.p.stdin.flush()
    assert s.read()["action"]==bad
    s.p.stdin.write("y\n");s.p.stdin.flush()
    failure=s.read();assert not failure["ok"] and "digest" in failure["error"],failure
   import ctypes as C
   from ctypes import wintypes as W
   k=C.WinDLL("kernel32");u=C.WinDLL("user32")
   k.OpenProcess.restype=W.HANDLE;k.OpenProcess.argtypes=[W.DWORD,W.BOOL,W.DWORD]
   k.WaitForSingleObject.argtypes=[W.HANDLE,W.DWORD];k.CloseHandle.argtypes=[W.HANDLE]
   with Session() as s:
    result=s.act(action)
    assert result["owned_process"] and not result["input_dispatched"] and not result["task_completed"]
    w=result["window"];pid=W.DWORD()
    assert u.GetWindowThreadProcessId(W.HWND(w["handle"]),C.byref(pid)) and pid.value==w["pid"]
    assert w["class"]=="ODProceduralFixture"
    h=k.OpenProcess(0x100000,False,pid.value);assert h and k.WaitForSingleObject(h,0)==258
   try:assert k.WaitForSingleObject(h,5000)==0
   finally:k.CloseHandle(h)
   print("G2_REGISTERED_RESULT denial digest identity cleanup passed",flush=True)
  finally:
   winreg.DeleteKeyEx(hive,reg,winreg.KEY_WOW64_64KEY)
