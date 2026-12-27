"""Windows development observation of the idle operator, with no worker running."""
import ctypes as ct
import json
import os
from pathlib import Path
import sys
import time
import tkinter as tk
from operator_console import Console


class Counters(ct.Structure):
    _fields_ = [("cb",ct.c_ulong),("faults",ct.c_ulong),("peak",ct.c_size_t),
                ("working",ct.c_size_t),("rest",ct.c_size_t*6)]


def main():
    if sys.platform!="win32" or os.getenv("OPENDIVE_PHYSICAL_VALIDATION")!="1":
        raise SystemExit("Needs Windows physical validation opt-in")
    root=tk.Tk()
    app=Console(root,Path(sys.argv[1]).resolve(strict=True))
    root.protocol("WM_DELETE_WINDOW",root.destroy)
    data=[]
    def sample():
        if app.proc or app.plan:
            root.destroy()
            return
        c=Counters()
        c.cb=ct.sizeof(c)
        if not ct.windll.psapi.GetProcessMemoryInfo(ct.c_void_p(-1),ct.byref(c),c.cb):
            root.destroy()
            return
        data.append((time.monotonic(),time.process_time(),c.working))
        if data[-1][0]-data[0][0]>=60:
            root.destroy()
        else:
            root.after(1000,sample)
    # Disable loading any plan during idle measurement.
    app.load.configure(state="disabled")
    root.after(5000,sample)
    root.mainloop()
    if not data or data[-1][0]-data[0][0]<60:
        raise SystemExit("Incomplete idle observation")
    elapsed=data[-1][0]-data[0][0]
    print(json.dumps(dict(seconds=elapsed,one_core_cpu_pct=100*(data[-1][1]-data[0][1])/elapsed,
                          max_working_mib=max(x[2] for x in data)/1048576,samples=data,
                          scope="Tk operator only, idle without broker or voice helpers")))


if __name__=="__main__":
    main()
