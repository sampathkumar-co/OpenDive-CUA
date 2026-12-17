"""Test approval, denial and emergency stop against a local broker and test site."""
import http.server, json, os, pathlib, sys, tempfile, threading, time
import tkinter as tk
from operator_console import Console
from test_routed_batch import Page


def wait(root,predicate):
    deadline=time.monotonic()+25
    while not predicate():
        if time.monotonic()>deadline:raise TimeoutError("operator event")
        root.update()
        time.sleep(.02)


def main():
    if not __debug__ or os.environ.get("OPENDIVE_PHYSICAL_VALIDATION")!="1":
        raise SystemExit("requires disposable validation")
    with http.server.ThreadingHTTPServer(("127.0.0.1",0),Page) as server, tempfile.TemporaryDirectory() as tmp:
        thread=threading.Thread(target=server.serve_forever)
        thread.start()
        root=tk.Tk()
        c=Console(root,pathlib.Path(sys.argv[1]).resolve(strict=True))
        try:
            port=server.server_port
            c.port.delete(0,"end")
            c.port.insert(0,str(port))
            f=pathlib.Path(tmp)/"steps.json"
            actions=[dict(type="navigate",url=f"http://127.0.0.1:{port}/",expected_title="Local test"),
                     dict(type="read",id="dom_id:state",expected="ready"),dict(type="finish")]
            f.write_text(json.dumps({"steps":[dict(kind="browser",action=a) for a in actions]}))
            for mode in ("deny","stop","complete"):
                c.prepare(f)
                c.start.invoke()
                wait(root,lambda:c.pending)
                assert c.pending["action"]==actions[0]
                if mode=="deny":c.answer("n")
                else:
                    offered=c.pending["session_option"]
                    c.grant.invoke()
                    wait(root,lambda:c.pending)
                    assert c.pending["action"]==actions[1]
                    assert c.requested_scopes==[offered]
                    review=json.loads(c.view.get("1.0","end"))
                    assert review["planned_step"]["action"]==actions[1] and review["batch_grants_requested"]==[offered]
                    if mode=="stop":c.stop()
                    else:
                        c.once.invoke()
                        wait(root,lambda:c.pending)
                        assert c.pending["action"]==actions[2]
                        c.once.invoke()
                wait(root,lambda:c.proc is None)
                assert c.done==(mode=="complete") and c.pending is None and c.plan is None
                assert not c.requested_scopes
                print(mode,"verified",flush=True)
        finally:
            c.stop()
            wait(root,lambda:c.proc is None)
            root.destroy()
            server.shutdown()
            thread.join()


if __name__=="__main__":main()
