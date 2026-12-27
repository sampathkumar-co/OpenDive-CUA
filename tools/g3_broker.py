"""Experimental local-only G3 CLI. No saved profile, model or external URLs.

Every action requires explicit consent. Child process is killed on denial,
error or deadline. Linux only; browser routing is not an OS network sandbox.
"""
import argparse,json,os,signal,subprocess,sys,time,selectors
from pathlib import Path
from g3_browser import Browser,origin,MAX_STEPS
MAX_LINE=65536
def worker(url):
    with Browser(url) as b:
        for _ in range(MAX_STEPS):
            raw=sys.stdin.buffer.readline(MAX_LINE+1)
            if not raw:return
            if len(raw)>MAX_LINE or not raw.endswith(b"\n"):raise ValueError("invalid request frame")
            try:
                r=b.execute(json.loads(raw),lambda _:True)
                reply={"ok":True,"observation":r,"worker_pid":os.getpid(),"sequence":b.steps}
            except Exception as e:
                print(json.dumps({"ok":False,"error":str(e)[:512]}),flush=True)
                return
            print(json.dumps(reply),flush=True)
def read_line(pipe,timeout,limit=MAX_LINE):
    fd=pipe.fileno();deadline=time.monotonic()+timeout;buf=bytearray()
    with selectors.DefaultSelector() as sel:
        sel.register(fd,selectors.EVENT_READ)
        while len(buf)<limit:
            left=deadline-time.monotonic()
            if left<=0 or not sel.select(left):raise TimeoutError("approval or worker deadline exceeded")
            b=os.read(fd,1)
            if not b:raise EOFError("input closed")
            buf.extend(b)
            if b==b"\n":return bytes(buf)
    raise ValueError("frame exceeds limit")
def main():
    p=argparse.ArgumentParser()
    p.add_argument("--origin",required=True)
    p.add_argument("--plan")
    p.add_argument("--execute",action="store_true")
    p.add_argument("--internal-worker",action="store_true")
    a=p.parse_args()
    origin(a.origin)
    if a.internal_worker:
        if a.plan or a.execute:raise ValueError("invalid worker arguments")
        worker(a.origin);return
    if not sys.platform.startswith("linux"):raise RuntimeError("Linux experimental broker only")
    if not a.plan:raise ValueError("plan required")
    with open(a.plan,"rb") as f:raw=f.read(MAX_LINE+1)
    if len(raw)>MAX_LINE:raise ValueError("plan too large")
    plan=json.loads(raw)
    if not isinstance(plan,dict) or set(plan)!={"version","steps"} or type(plan["version"]) is not int or plan["version"]!=1 or not isinstance(plan["steps"],list) or not 1<=len(plan["steps"])<=MAX_STEPS:
        raise ValueError("invalid plan")
    if not a.execute:
        print(json.dumps({"execute":False,"plan":plan}));return
    proc=None
    try:
        for seq,action in enumerate(plan["steps"],1):
            payload=json.dumps(action,ensure_ascii=True,separators=(",",":")).encode()+b"\n"
            if len(payload)>8192:raise ValueError("action exceeds budget")
            print("Approve exact action? "+payload.decode().strip()+" [y/N]",file=sys.stderr,flush=True)
            if read_line(sys.stdin,120,32).strip()!=b"y":raise PermissionError("action declined")
            if proc is None:
                proc=subprocess.Popen([sys.executable,str(Path(__file__).resolve()),"--internal-worker","--origin",a.origin],
                    stdin=subprocess.PIPE,stdout=subprocess.PIPE,stderr=subprocess.DEVNULL,start_new_session=True,bufsize=0)
            fd=proc.stdin.fileno();os.set_blocking(fd,False);left=memoryview(payload);deadline=time.monotonic()+5
            with selectors.DefaultSelector() as sel:
                sel.register(fd,selectors.EVENT_WRITE)
                while left:
                    rem=deadline-time.monotonic()
                    if rem<=0 or not sel.select(rem):raise TimeoutError("worker request deadline")
                    try:left=left[os.write(fd,left):]
                    except BlockingIOError:continue
            reply=json.loads(read_line(proc.stdout,15))
            if reply.get("ok") is not True:raise RuntimeError(reply.get("error","worker failed"))
            if reply.get("worker_pid")!=proc.pid or reply.get("sequence")!=seq or reply.get("observation",{}).get("verified") is not True:
                raise RuntimeError("worker verification identity mismatch")
            print(json.dumps(reply),flush=True)
    finally:
        if proc is not None:
            try:proc.stdin.close()
            except Exception:pass
            # Kill on any exit, including denial or failed verification.
            # Do not re-use the process group after reaping the group leader.
            try:os.killpg(proc.pid,signal.SIGKILL)
            except ProcessLookupError:pass
            proc.wait(timeout=3)
            proc.stdout.close()
if __name__=="__main__":
    try:main()
    except (Exception,KeyboardInterrupt) as e:
        print(str(e),file=sys.stderr);sys.exit(1)
