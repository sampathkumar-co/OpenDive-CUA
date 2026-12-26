# Appended to embedded g3_browser.py by Rust. Internal worker, not an approval boundary.
import sys,os
MAX_TASKS=32
def embedded_main():
    # Wait for the supervised broker after OS process-tree containment is attached.
    if sys.stdin.buffer.readline(64)!=b"OPENDIVE_BROWSER_START_V1\n":return
    print(json.dumps({"ready":True,"worker_pid":os.getpid()}),flush=True)
    if sys.stdin.buffer.readline(64)!=b"OPENDIVE_BROWSER_GO_V1\n":return
    active=None
    task=0
    seq=0
    launch_start=time.perf_counter_ns()
    # Keep optional dependency loading after the broker verifies our identity.
    # This still runs inside the original first-action deadline.
    from playwright.sync_api import sync_playwright
    proxy=OriginProxy(sys.argv[1]) if sys.argv[2] in ("proxy_http","proxy_direct") else None
    with sync_playwright() as pw:
        if len(sys.argv)!=4 or sys.argv[3] not in ("headless","headed","live","live_hidden"):raise ValueError("invalid display mode")
        if sys.argv[3]=="headed" and sys.argv[2]!="local_http":raise ValueError("local foreground only")
        site=sys.argv[1].startswith("https://")
        if site and (sys.argv[2]!="playwright" or sys.argv[3]=="headed"):raise ValueError("invalid public site mode")
        gate=Gate() if site else None
        # A person watches a Live page, and it may stay open for many instructions.
        hidden=sys.argv[3] in ("headless","live_hidden")
        steps=20000 if sys.argv[3].startswith("live") else SESSION_STEPS
        shared=SiteSession.launch(pw,gate,headless=hidden) if site else pw.chromium.launch(headless=hidden,**({"proxy":proxy.config()} if proxy else {}))
        stateless=StatelessLoopback(sys.argv[1]) if not site and sys.argv[2]=="local_http" and origin(sys.argv[1])[1]=="127.0.0.1" else None
        launch_us=(time.perf_counter_ns()-launch_start)//1000
        try:
            for _ in range(MAX_TASKS*steps):
                raw=sys.stdin.buffer.readline(16385)
                if not raw:return
                if len(raw)>16384 or not raw.endswith(b"\n"):raise ValueError("invalid request")
                try:
                    frame=json.loads(raw)
                    if set(frame)!={"task","sequence","last","action","pin"} or type(frame["last"]) is not bool:
                        raise ValueError("invalid internal frame")
                    setup_us=0
                    close_us=0
                    if active is None:
                        if frame["task"]!=task+1 or frame["sequence"]!=1 or task>=MAX_TASKS:
                            raise ValueError("invalid context sequence")
                        task+=1
                        seq=0
                        started=time.perf_counter_ns()
                        active=SiteSession(sys.argv[1],shared,gate) if site else Browser(
                            sys.argv[1],transport=sys.argv[2],shared_browser=shared,shared_proxy=proxy,stateless=stateless)
                        # The host bounds each plan; this bounds one session.
                        active.max_steps=steps
                        active.gentle=sys.argv[3].startswith("live")
                        active.__enter__()
                        setup_us=(time.perf_counter_ns()-started)//1000
                    if frame["task"]!=task or frame["sequence"]!=seq+1 or seq>=steps:
                        raise ValueError("invalid action sequence")
                    seq+=1
                    result=active.execute(frame["action"],lambda _:True,pin=frame["pin"])
                    if frame["last"]:
                        started=time.perf_counter_ns()
                        active.__exit__(None,None,None)
                        active=None
                        close_us=(time.perf_counter_ns()-started)//1000
                    reply={"ok":True,"observation":result,"worker_pid":os.getpid(),"task":task,"sequence":seq,
                           "context_closed":frame["last"],"browser_start_us":launch_us if task==seq==1 else 0,
                           "context_start_us":setup_us,"context_close_us":close_us}
                except Exception as e:
                    print(json.dumps({"ok":False,"error":str(e)[:512]}),flush=True)
                    return
                print(json.dumps(reply),flush=True)
        finally:
            try:
                if active is not None:active.__exit__(None,None,None)
            finally:
                try:shared.close()
                finally:
                    if stateless:stateless.close()
                    if proxy:proxy.close()
                    if gate:gate.close()
embedded_main()
