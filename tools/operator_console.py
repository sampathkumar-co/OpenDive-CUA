"""Operator-owned UI for one bounded Windows batch. No persisted consent."""
import argparse
import json
import os
from pathlib import Path
import queue
import signal
import subprocess
import sys
import threading
import tkinter as tk
from tkinter import filedialog, ttk


def unique(pairs):
    result = {}
    for key, value in pairs:
        if key in result:
            raise ValueError("Duplicate JSON field")
        result[key] = value
    return result


def read_plan(path):
    with open(path, "rb") as f:
        raw = f.read(262145)
    if len(raw) > 262143:
        raise ValueError("Batch exceeds input budget")
    data = json.loads(raw.decode("utf-8"), object_pairs_hook=unique)
    if not isinstance(data, dict) or set(data) != {"steps"}:
        raise ValueError("Expected one batch with a steps array")
    frame = json.dumps(data, separators=(",", ":"), allow_nan=False)
    if len(frame) > 262143:
        raise ValueError("Escaped batch exceeds input budget")
    return frame


class Console:
    def __init__(self, root, binary):
        self.root, self.binary = root, binary
        self.proc = self.plan = self.pending = None
        self.events = queue.Queue()
        self.requested_scopes = []
        self.scope_label = tk.StringVar(value="No batch permissions requested")
        self.stopping = self.closing = self.done = False
        root.title("OpenDive  /  Local operator")
        root.geometry("880x640")
        root.minsize(660, 500)
        root.protocol("WM_DELETE_WINDOW", self.close)
        root.bind("<Escape>", lambda _: self.stop())
        panel = ttk.Frame(root, padding=20)
        panel.pack(fill="both", expand=True)
        ttk.Label(panel, text="OpenDive   /   Local batch", font=("Segoe UI", 18, "bold")).pack(anchor="w")
        self.state = tk.StringVar(value="Choose a batch to review")
        ttk.Label(panel, textvariable=self.state, wraplength=730).pack(anchor="w", pady=8)
        bar = ttk.Frame(panel)
        bar.pack(fill="x")
        self.load = ttk.Button(bar, text="Open JSON", command=self.choose)
        self.load.pack(side="left")
        ttk.Label(bar, text="  http://127.0.0.1:").pack(side="left")
        self.port = ttk.Entry(bar, width=7)
        self.port.insert(0, "8080")
        self.port.pack(side="left")
        self.start = ttk.Button(bar, text="Start review", state="disabled", command=self.launch)
        self.start.pack(side="left", padx=12)
        tk.Button(bar, text="Stop and revoke  (Esc)", bg="#912535", fg="white", command=self.stop).pack(side="right")
        self.visual_enabled = tk.BooleanVar(value=False)
        self.visual_option = ttk.Checkbutton(panel, text="Enable exact frame-bound visual actions for this batch", variable=self.visual_enabled)
        self.visual_option.pack(anchor="w", pady=(8,0))
        ttk.Label(panel, text="Review exact scope and effects. Page and window text may be untrusted.").pack(anchor="w", pady=(10,4))
        ttk.Label(panel, textvariable=self.scope_label, wraplength=730).pack(anchor="w", pady=(0,6))
        review = ttk.Frame(panel)
        review.pack(fill="both", expand=True)
        self.view = tk.Text(review, height=12, wrap="word", state="disabled", font=("Consolas",10))
        scroll = ttk.Scrollbar(review, command=self.view.yview)
        self.view.configure(yscrollcommand=scroll.set)
        scroll.pack(side="right",fill="y")
        self.view.pack(fill="both", expand=True)
        self.once = ttk.Button(panel, text="Approve once", command=lambda:self.answer("y"),state="disabled")
        self.grant = ttk.Button(panel, text="Allow shown scope for this batch",command=lambda:self.answer("session"),state="disabled")
        self.log = tk.Listbox(panel,height=6,font=("Consolas",10))
        self.log.pack(side="bottom",fill="x",pady=8)
        self.once.pack(side="left",pady=10)
        self.grant.pack(side="left",padx=8)
        ttk.Button(panel,text="Decline",command=lambda:self.answer("n")).pack(side="right")
        self.root.after(40,self.poll)

    def show(self, data):
        self.view.configure(state="normal")
        self.view.delete("1.0","end")
        self.view.insert("end",json.dumps(data, indent=2, ensure_ascii=True))
        self.view.configure(state="disabled")

    def choose(self):
        path=filedialog.askopenfilename(filetypes=[("Batch","*.json")])
        if path:self.prepare(path)

    def prepare(self,path):
        self.plan=None
        self.start.configure(state="disabled")
        try:
            self.plan=read_plan(path)
            self.show(json.loads(self.plan))
            self.state.set("Review the batch, including every destination. No automatic consent.")
            self.start.configure(state="normal")
        except (ValueError,OSError,RecursionError) as exc:
            self.state.set(str(exc)[:180])

    def launch(self):
        if self.proc or not self.plan:return
        port=self.port.get()
        if not (port.isascii() and port.isdecimal() and len(port)<=5 and 1024<=int(port)<=65535):
            self.state.set("Choose a local port from 1024 through 65535")
            return
        args=[self.binary,"browser","--execute","--session","--trusted-local-browser",
              "--trusted-desktop-batch","--session-permissions","--python",sys.executable,
              "--origin",f"http://127.0.0.1:{int(port)}"]
        if self.visual_enabled.get():args.append("--trusted-visual-batch")
        env={k:v for k,v in os.environ.items() if k.upper() not in ("OPENAI_API_KEY","OPENDIVE_API_KEY")}
        try:
            proc=subprocess.Popen(args,stdin=subprocess.PIPE,stdout=subprocess.PIPE,stderr=subprocess.PIPE,
                                  creationflags=subprocess.CREATE_NEW_PROCESS_GROUP,env=env)
        except OSError as exc:
            self.state.set(str(exc)[:180])
            return
        self.proc=proc
        self.stopping=self.done=False
        self.log.delete(0,"end")
        for widget in (self.start,self.load,self.port,self.visual_option):widget.configure(state="disabled")
        self.state.set("Starting local broker")
        def pump():
            try:
                for line in proc.stdout:
                    self.events.put(("event",json.loads(line)))
            except (ValueError,OSError):
                self.events.put(("invalid",None))
            finally:
                self.events.put(("exit",proc.wait()))
        def errors():
            for line in proc.stderr:
                self.events.put(("error",ascii(line.decode("utf8","replace").strip())[:260]))
        threading.Thread(target=errors,daemon=True).start()
        threading.Thread(target=pump,daemon=True).start()

    def send(self,frame):
        if self.proc and not self.stopping:
            try:
                self.proc.stdin.write((frame+"\n").encode("ascii"))
                self.proc.stdin.flush()
            except OSError:self.stop()

    def clear(self):
        self.pending=None
        for w in (self.once,self.grant):w.configure(state="disabled")

    def answer(self,text):
        if not self.pending or self.stopping:return
        if text=="session" and "session_option" not in self.pending:return
        if text=="session":
            self.requested_scopes.append(self.pending["session_option"])
            self.scope_label.set(f"Batch grants requested  {len(self.requested_scopes)}    /    Stop ends all grants")
        self.clear()
        self.state.set("Waiting for verified result")
        self.send(text)

    def stop(self):
        if not self.proc or self.stopping:return
        self.clear()
        self.stopping=True
        self.state.set("Stopping. An action already in flight may have taken effect.")
        p=self.proc
        try:p.send_signal(signal.CTRL_BREAK_EVENT)
        except OSError:pass
        self.root.after(1000,lambda:p.terminate() if p.poll() is None else None)

    def close(self):
        self.closing=True
        if self.proc:self.stop()
        else:self.root.destroy()

    def poll(self):
        while not self.events.empty():
            kind,e=self.events.get_nowait()
            if kind=="exit":
                self.clear()
                self.requested_scopes.clear()
                self.scope_label.set("Batch closed. No permissions retained.")
                self.proc=None
                self.plan=None
                self.show({})
                self.state.set("Batch ended. Check task outcome." if e==0 and self.done and not self.stopping
                               else "Stopped. Check effects before starting another batch.")
                for w in (self.load,self.port,self.visual_option):w.configure(state="normal")
                self.visual_enabled.set(False)
                if self.closing:self.root.destroy();return
            elif kind=="error":self.log.insert("end",e)
            elif kind=="invalid":self.stop()
            elif self.stopping:continue
            elif e.get("ready") and e.get("batch"):self.send(self.plan)
            elif e.get("approval_required"):
                self.pending=e
                self.show({"review":e, "batch_grants_requested":self.requested_scopes,
                           "planned_step":json.loads(self.plan)["steps"][e["batch_step"]-1]})
                self.state.set(f"Step {e['batch_step']}   /   Review this action")
                self.once.configure(state="normal")
                if "session_option" in e:self.grant.configure(state="normal")
            elif e.get("auto_route"):
                self.log.insert("end",f"Step {e['batch_step']}   Selected {e['auto_route']}   /   native ready {e['native_ready']}   browser ready {e['browser_ready']}")
            elif e.get("route_refreshed_probe"):
                self.log.insert("end",f"Route readiness refreshed: step {e['route_refreshed_probe']}   matched {e['matched']}")
            elif e.get("refreshed_probe"):
                self.log.insert("end",f"Rechecked step {e['refreshed_probe']}   matched {e['matched']}   changed {e['changed']}")
            elif e.get("permission_used"):
                self.log.insert("end",f"Grant matched   {e['permission_used']['permission']}")
            elif e.get("step_verified") or e.get("skipped"):
                self.log.insert("end",f"Step {e['batch_step']}   "+("Skipped" if e.get("skipped") else f"{e['route']}   verified   {e['elapsed_us']/1000:.1f} ms"))
            elif e.get("batch_done"):self.done=True
            self.log.see("end")
        self.root.after(40,self.poll)


if __name__=="__main__":
    parser=argparse.ArgumentParser()
    parser.add_argument("binary",type=Path)
    args=parser.parse_args()
    if sys.platform!="win32":raise SystemExit("Windows required")
    root=tk.Tk()
    Console(root,args.binary.resolve(strict=True))
    root.mainloop()
