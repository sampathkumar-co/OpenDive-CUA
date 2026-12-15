# Appended to embedded g3_browser.py by Rust. Internal worker, not an approval boundary.
import sys,os
def embedded_main():
    with Browser(sys.argv[1],transport=sys.argv[2]) as browser:
        for _ in range(MAX_STEPS):
            raw=sys.stdin.buffer.readline(8193)
            if not raw:return
            if len(raw)>8192 or not raw.endswith(b"\n"):raise ValueError("invalid request")
            try:
                result=browser.execute(json.loads(raw),lambda _:True)
                reply={"ok":True,"observation":result,"worker_pid":os.getpid(),"sequence":browser.steps}
            except Exception as e:
                print(json.dumps({"ok":False,"error":str(e)[:512]}),flush=True);return
            print(json.dumps(reply),flush=True)
embedded_main()
