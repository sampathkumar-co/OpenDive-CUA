"""Development-only visual smoke test (no broker, mic, keys or network)."""
from pathlib import Path
import ctypes
import json
import tempfile
import tkinter as tk
from unittest.mock import patch
from PIL import ImageGrab
from operator_app import Workbench

out = Path("ui-preview")
out.mkdir(exist_ok=True)
checks = []
with tempfile.TemporaryDirectory(prefix="opendive-ui-preview-") as scratch:
    root = tk.Tk()
    with patch("operator_app.Vault"):
        app = Workbench(root, Path("synthetic-broker.exe"), Path(scratch))

    def capture(name):
        root.update_idletasks()
        root.update()
        hwnd = ctypes.windll.user32.GetAncestor(root.winfo_id(), 2)
        bitmap = ImageGrab.grab(window=hwnd)
        if bitmap.width < 600 or bitmap.height < 500:
            raise AssertionError(f"window capture too small: {bitmap.size}")
        bitmap.save(out / (name + ".png"))

    app.workspace.set(r"C:\Demo\Workspace")
    app.task.set("Check whether the project notes exist")
    app.voice.model.set("gemini-4-live")
    for width, height in ((1180, 790), (820, 660)):
        root.geometry(f"{width}x{height}+0+0")
        root.update()
        for index, name in enumerate(("task", "models", "workflows", "history", "voice")):
            app.tabs.select(index)
            root.update_idletasks()
            root.update()
            assert app.tabs.index("current") == index
            if index == 0:
                assert app.run_button.winfo_ismapped()
                assert app.allow.winfo_ismapped()
                assert app.deny.winfo_ismapped()
                assert app.allow.instate(["disabled"])
                assert app.deny.instate(["disabled"])
                assert app.review.winfo_height() > 40
            if index == 4:
                assert app.voice.hold.winfo_ismapped()
                assert app.voice.hold.instate(["disabled"])
                assert not app.voice.controls
            capture(f"{name}-{width}")
            checks.append({"page": name, "width": width, "height": height, "status": "rendered"})
    root.destroy()
(out / "checks.json").write_text(json.dumps(checks, indent=2), encoding="utf-8")
print(json.dumps(checks))
