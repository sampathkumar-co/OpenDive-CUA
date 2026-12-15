"""Run signed-off synthetic local CLI probes, never contact any external endpoint."""
import json
import math
import os
from pathlib import Path
import selectors
import signal
import statistics
import subprocess
import sys
import tempfile
import time

exe = Path(sys.argv[1]).resolve(strict=True)
trials = int(sys.argv[2]) if len(sys.argv) > 2 else 30
measurements = []
with tempfile.TemporaryDirectory() as tmp:
    root = Path(tmp)
    for i in range(trials):
        dest = f"cancel{i}"
        with subprocess.Popen([exe, root, "--execute", "--intent", f"mkdir {dest}"],
                              stdin=subprocess.PIPE, stdout=subprocess.PIPE,
                              stderr=subprocess.PIPE) as p:
            try:
                with selectors.DefaultSelector() as sel:
                    sel.register(p.stderr, selectors.EVENT_READ)
                    assert sel.select(4), "approval prompt timed out"
                    assert b"Approve exact action?" in p.stderr.readline()
                start = time.perf_counter_ns()
                p.send_signal(signal.SIGINT)
                try:
                    code = p.wait(timeout=.350)
                    ms = (time.perf_counter_ns() - start) / 1e6
                    timed_out = False
                except subprocess.TimeoutExpired:
                    timed_out = True
                    ms = None
                    code = None
                    p.kill()
                    p.wait()
                measurements.append({"trial":i+1,"exit_ms":ms,"exit_code":code,
                                     "timed_out":timed_out,"created":(root/dest).exists(),
                                     "unexpected_success":code==0})
            finally:
                if p.poll() is None:
                    p.kill()
                    p.wait()
    approvals=[]
    for name,response,expected in [
        ("approve",b"y\n",True),("denied",b"n\n",False),
        ("too_long",b" "*65+b"y\n",False),("eof",b"y",False)]:
        out = subprocess.run([exe,root,"--execute","--intent",f"mkdir {name}"],
                             input=response,capture_output=True,timeout=4)
        created=(root/name).exists()
        approvals.append({"case":name,"exit_code":out.returncode,"created":created,
                          "expected":expected,"matches":created==expected and (out.returncode==0)==expected})
xs=sorted(x["exit_ms"] for x in measurements if x["exit_ms"] is not None)
print(json.dumps(dict(
    measure="parent SIGINT send to CLI process exit, during approval, stdin open",
    trials=measurements, approvals=approvals,
    completed=len(xs), timeout_ms=350,
    median_completed_ms=statistics.median(xs) if xs else None,
    p95_completed_ms=xs[math.ceil(.95*len(xs))-1] if xs else None,
),indent=2))
