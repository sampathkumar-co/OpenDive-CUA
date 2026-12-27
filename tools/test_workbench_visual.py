"""Inspect the owned Workbench window at two sizes with optional real broker evidence."""
import argparse
import csv
import ctypes
from ctypes import wintypes
from pathlib import Path
import json
import re
import subprocess
import tempfile
import time
import tkinter as tk
from unittest.mock import patch

from PIL import ImageGrab
from operator_app import Workbench
from test_operator_app import wait


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("--binary", type=Path)
    parser.add_argument("--out", type=Path, default=Path("ui-preview"))
    args = parser.parse_args()
    args.out.mkdir(parents=True, exist_ok=False)
    checks = []
    timings = {}
    user = ctypes.WinDLL("user32")
    user.SetProcessDpiAwarenessContext(ctypes.c_void_p(-4))
    user.GetAncestor.argtypes = [wintypes.HWND, wintypes.UINT]
    user.GetAncestor.restype = wintypes.HWND
    with tempfile.TemporaryDirectory(prefix="opendive-ui-preview-") as scratch:
        base = Path(scratch)
        root = tk.Tk()
        if args.binary:
            app = Workbench(root, args.binary.resolve(strict=True), base / "state")
        else:
            with patch("operator_app.Vault"):
                app = Workbench(root, Path("synthetic-broker.exe"), base / "state")

        def capture(name):
            root.update_idletasks()
            root.update()
            hwnd = user.GetAncestor(root.winfo_id(), 2)
            bitmap = ImageGrab.grab(window=hwnd)
            if bitmap.width < 600 or bitmap.height < 500:
                raise AssertionError(f"window capture too small: {bitmap.size}")
            bitmap.save(args.out / (name+".png"))
            return list(bitmap.size)

        try:
            app.workspace.set(r"C:\Demo\Workspace")
            app.task.set("Check if notes.txt exists")
            app.voice.model.set("gemini-4-live")
            for width,height in ((1180,790),(820,660)):
                root.geometry(f"{width}x{height}+25+25")
                root.update()
                for index,name in enumerate(("task","models","workflows","history","voice")):
                    app.tabs.select(index)
                    root.update_idletasks()
                    root.update()
                    assert app.tabs.index("current")==index
                    if index==0:
                        assert app.run_button.winfo_ismapped() and app.allow.winfo_ismapped()
                        assert app.deny.winfo_ismapped() and app.review.winfo_height()>40
                        assert app.allow.instate(["disabled"]) and app.deny.instate(["disabled"])
                        assert app.allow.winfo_height()>=30 and app.deny.winfo_height()>=30
                        assert app.review.winfo_height()>=45
                    if index==4:
                        assert app.voice.hold.winfo_ismapped() and app.voice.hold.instate(["disabled"])
                        assert not app.voice.controls
                    size=capture(f"{name}-{width}")
                    checks.append({"page":name,"logical_size":[width,height],"image_size":size})
            if args.binary:
                workspace=base/"owned"
                workspace.mkdir()
                (workspace/"notes.txt").write_text("Disposable Workbench document",encoding="utf-8")
                sid=next(csv.reader(subprocess.check_output(["whoami.exe","/user","/fo","csv","/nh"],
                                                            text=True).splitlines()))[1].strip()
                assert re.fullmatch(r"S-1-(?:\d+-)*\d+",sid)
                subprocess.run(["icacls.exe",str(base),"/grant",f"*{sid}:RX"],check=True,capture_output=True)
                subprocess.run(["icacls.exe",str(workspace),"/grant",f"*{sid}:(OI)(CI)RX","/T"],
                               check=True,capture_output=True)

                app.workspace.set(str(workspace))
                app.tabs.select(0)
                root.geometry("1120x750+25+25")
                started=time.perf_counter()
                app.run_button.invoke()
                wait(root,lambda: app.pending is not None)
                assert not app.paused and app.allow.instate(["!disabled"])
                # Mask the machine-dependent workspace path in the screenshot.
                app.workspace.set(r"C:\Demo\OwnedFixture")
                capture("approval-real-broker")
                while app.process:
                    if app.pending:
                        app.allow.invoke()
                    wait(root,lambda: app.pending is not None or app.process is None)
                assert app.final_verified and app.checks>=1
                timings={"test_wall_ms":round((time.perf_counter()-started)*1000,3),
                         **app.last_verified_timing}
                capture("verified-real-broker")
        finally:
            if app.process:
                app.cancel(True)
                wait(root,lambda: app.process is None)
            root.destroy()
    result={"renders":checks,"actual_broker":bool(args.binary),"verified_timings":timings}
    (args.out/"checks.json").write_text(json.dumps(result,indent=2)+"\n",encoding="utf-8")
    print(json.dumps(result))


if __name__=="__main__":
    main()
