"""Development only. Sends real input to one disposable foreground Win32 fixture."""
import ctypes as C
import hashlib
import json
import os
from pathlib import Path
import queue
import subprocess
import sys
import threading
import time

import win32con as wc
import win32gui as gui
from win32process import GetWindowThreadProcessId


def fixture(ready):
    instance = gui.GetModuleHandle(None)
    cls = gui.WNDCLASS()
    cls.hInstance = instance
    cls.lpszClassName = "ODKeyboardSurface"
    cls.hbrBackground = wc.COLOR_WINDOW + 1

    def root_proc(h, msg, w, l):
        if msg == wc.WM_COMMAND and w == 80 and l == 0:
            gui.SetWindowText(status, "Renamed")
            return 0
        if msg == wc.WM_DESTROY:
            gui.PostQuitMessage(0)
            return 0
        return gui.DefWindowProc(h, msg, w, l)

    cls.lpfnWndProc = root_proc
    gui.RegisterClass(cls)
    root = gui.CreateWindowEx(0, cls.lpszClassName, "OpenDive disposable keyboard test",
                              wc.WS_OVERLAPPEDWINDOW, 120, 120, 540, 300, 0, 0, instance, None)
    def child(kind, title, idx):
        return gui.CreateWindowEx(0, kind, title, wc.WS_VISIBLE | wc.WS_CHILD | wc.WS_BORDER,
                                  20, 40 * idx, 350, 32, root, idx, instance, None)
    a = child("Edit", "Draft", 1)
    b = child("Edit", "Second", 2)
    status = child("Static", "Ready", 3)
    old = {}

    def proc(h, msg, w, l):
        if msg == wc.WM_KEYDOWN:
            if w == wc.VK_TAB:
                gui.SetFocus(b if h == a else a)
                return 0
            if w == wc.VK_F2:
                gui.SetWindowText(status, "Renaming")
                return 0
        return gui.CallWindowProc(old[h], h, msg, w, l)
    for h in [a, b]:
        old[h] = gui.SetWindowLong(h, wc.GWL_WNDPROC, proc)
    menu = gui.CreateMenu()
    popup = gui.CreatePopupMenu()
    gui.AppendMenu(popup, wc.MF_STRING, 80, "&Rename")
    gui.AppendMenu(menu, wc.MF_POPUP, popup, "&Options")
    gui.SetMenu(root, menu)
    gui.ShowWindow(root, wc.SW_SHOW)
    gui.UpdateWindow(root)
    try:
        gui.SetForegroundWindow(root)
    except Exception:
        pass
    gui.SetFocus(a)
    gui.SendMessage(a, wc.EM_SETSEL, 0, 0)
    ready.put((root, a, b, status))
    gui.PumpMessages()


def control(h):
    thread, pid = GetWindowThreadProcessId(h)
    assert pid == os.getpid()
    return dict(handle=h, thread=thread, id=gui.GetDlgCtrlID(h), **{"class": gui.GetClassName(h)})


def gui_state(root):
    class Info(C.Structure):
        _fields_ = [("size", C.c_uint32), ("flags", C.c_uint32),
                    ("active", C.c_void_p), ("focus", C.c_void_p), ("capture", C.c_void_p),
                    ("menu", C.c_void_p), ("moving", C.c_void_p), ("caret", C.c_void_p),
                    ("rect", C.c_int32 * 4)]
    info = Info()
    info.size = C.sizeof(info)
    assert C.windll.user32.GetGUIThreadInfo(GetWindowThreadProcessId(root)[0], C.byref(info))
    assert info.active == root
    return info


def test(exe, root, a, b, label):
    times = [C.c_uint64() for _ in range(4)]
    assert C.windll.kernel32.GetProcessTimes(C.c_void_p(-1), *map(C.byref, times))
    scope = dict(window={"handle": root, "pid": os.getpid(), "name": gui.GetWindowText(root),
                         "class": gui.GetClassName(root)}, process_created=times[0].value)
    args = [str(exe), "desktop-session", "--execute", "--trusted-desktop-session", "--goals", "--foreground-keys"]
    with subprocess.Popen(args, stdin=subprocess.PIPE, stdout=subprocess.PIPE, text=True, encoding="utf8") as p:
        def send(data):
            p.stdin.write(data + "\n")
            p.stdin.flush()

        def read():
            return json.loads(p.stdout.readline())

        def call(kind, **args):
            send(json.dumps(dict(request=kind, **args)))
            req = read()
            assert req["approval_required"] and req["kind"] == kind and "session_option" not in req
            assert all(req[k] == v for k, v in args.items())
            assert gui.GetForegroundWindow() == root
            send("y")
            row = read()
            print(json.dumps(row), flush=True)
            return row

        try:
            assert read()["foreground_keys"]
            deadline = time.monotonic() + 45
            while gui.GetForegroundWindow() != root and time.monotonic() < deadline:
                time.sleep(.05)
            s = call("keyboard_focus", scope=scope)["observation"]["focus"]
            assert s["control"] == control(a)
            first = s
            for key, mods, expect in [
                ("end", [], dict(kind="edit", text="Draft", selection=[5, 5])),
                ("left", ["shift"], dict(kind="edit", text="Draft", selection=[4, 5])),
                ("unicode", [], dict(kind="edit", text="Drafé中", selection=[6, 6])),
                ("tab", [], dict(kind="focus", control=control(b))),
                ("F2", [], dict(kind="label", control=control(label), text="Renaming")),
                ("O", ["alt"], dict(kind="menu", open=True)),
                ("F10", [], dict(kind="menu", open=False)),
                ("O", ["alt"], dict(kind="menu", open=True)),
                ("R", [], dict(kind="label", control=control(label), text="Renamed")),
            ]:
                stroke=dict(scope=scope, before=s, key=key, modifiers=mods, paste_sequence=None, expect=expect)
                if key == "unicode":
                    stroke["unicode"]="é中"
                r = call("keyboard_stroke", stroke=stroke)
                assert r["ok"] and r["observation"]["verified"]
                s = r["observation"]["focus"]
                if expect["kind"] == "edit":
                    assert gui.GetWindowText(a) == expect["text"]
                    sel = gui.SendMessage(a, wc.EM_GETSEL, 0, 0)
                    assert [sel & 65535, sel >> 16] == expect["selection"]
                elif key == "tab":
                    assert gui_state(root).focus == b and s["control"] == control(b)
                elif expect["kind"] == "label":
                    assert gui.GetWindowText(label) == expect["text"]
                elif expect["kind"] == "menu":
                    assert bool(gui_state(root).flags & 4) == expect["open"]
            stale = call("keyboard_stroke", stroke=dict(scope=scope, before=first, key="tab", modifiers=[],
                                                        paste_sequence=None, expect=dict(kind="focus", control=control(a))))
            assert stale["ok"] is False and "focus changed" in stale["error"]
        finally:
            p.stdin.close()
            p.wait(timeout=4)


if __name__ == "__main__":
    if not __debug__ or os.environ.get("OPENDIVE_PHYSICAL_VALIDATION") != "1":
        raise SystemExit("explicit opt-in required")
    exe = Path(sys.argv[1]).resolve()
    print(hashlib.sha256(exe.read_bytes()).hexdigest(), flush=True)
    ready = queue.Queue()
    thread = threading.Thread(target=fixture, args=(ready,), daemon=True)
    thread.start()
    handles = ready.get(timeout=10)
    try:
        test(exe, *handles)
    finally:
        gui.PostMessage(handles[0], wc.WM_CANCELMODE, 0, 0)
        gui.PostMessage(handles[0], wc.WM_CLOSE, 0, 0)
        thread.join(timeout=4)
