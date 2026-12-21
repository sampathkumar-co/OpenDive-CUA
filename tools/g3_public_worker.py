import json, os, time
from g3_public_session import PublicSession

def main():
    if sys.stdin.buffer.readline(64)!=b"OPENDIVE_BROWSER_START_V1\n":
        return
    grant=json.loads(sys.stdin.buffer.readline(16385))
    print(json.dumps(dict(ready=True,worker_pid=os.getpid())),flush=True)
    if sys.stdin.buffer.readline(64)!=b"OPENDIVE_BROWSER_GO_V1\n":
        return
    start=time.perf_counter_ns()
    with PublicSession(grant["urls"],lambda _:True,scripts=grant["scripts"],posts=grant["posts"],redirects=grant["redirects"],research_only=grant.get("research_only",False)) as session:
        launch=(time.perf_counter_ns()-start)//1000
        for index in range(1,33):
            raw=sys.stdin.buffer.readline(16385)
            if not raw or len(raw)>16384 or not raw.endswith(b"\n"):
                return
            frame=json.loads(raw)
            a=frame["action"]
            if (frame["sequence"]!=index or frame["task"]!=1 or
                frame["last"]!=(a["type"]=="finish") or frame["source_url"]!=session.page.url):
                raise ValueError("stale public browser scope")
            result=session.execute(a,lambda _:session.page.url==frame["source_url"],pin=frame["pin"])
            result["current_url"]=session.page.url
            result["requests_remaining"]=session.remaining
            closed=0
            if frame["last"]:
                start=time.perf_counter_ns()
                session.context.close()
                session.context=None
                closed=(time.perf_counter_ns()-start)//1000
            print(json.dumps(dict(task=1,sequence=index,worker_pid=os.getpid(),ok=True,
                observation=result,browser_start_us=launch if index==1 else 0,
                context_closed=frame["last"],context_close_us=closed)),flush=True)
            if frame["last"]:
                return

try:
    main()
except Exception as e:
    print(json.dumps({"ok":False,"error":type(e).__name__+" in public worker; no replay"}),flush=True)
