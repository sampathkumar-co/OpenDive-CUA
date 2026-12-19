"""Physical development fixture. Targets are drawn by an owned GDI canvas."""
import ctypes as C
import json
import os
import queue
import subprocess
import sys
import threading
import time

import win32con as wc
import win32event
import win32gui as gui

RESET = wc.WM_APP + 90
CASES = ("Search", "Find", "Preferences", "Reload", "Duplicate", "Absent", "Bare", "Settings")
POSITIVE_CASES = (0, 1, 2, 3, 7)


def canvas(stop, ready):
    assert C.windll.user32.SetThreadDpiAwarenessContext(C.c_void_p(-4))
    cls = gui.WNDCLASS()
    cls.hInstance = gui.GetModuleHandle(None)
    cls.lpszClassName = "OdVisualControlDevelopment"
    cls.hbrBackground = wc.COLOR_WINDOW + 1
    state = {"case": 0, "writes": 0, "done": False}
    brush = gui.CreateSolidBrush(0xB1DCEC)
    other = gui.CreateSolidBrush(0xC7BABA)
    font_spec = gui.LOGFONT()
    font_spec.lfHeight = -32
    font_spec.lfFaceName = "Segoe UI"
    font = gui.CreateFontIndirect(font_spec)

    def layout():
        case = state["case"]
        x, y = [(63, 55), (362, 209), (155, 98), (430, 36)][case % 4]
        target = (x, y, x + 255, y + 62)
        distractor = (430 if x < 300 else 20, 126, 682 if x < 300 else 272, 188)
        caption = CASES[case] if case in POSITIVE_CASES else ("Search" if case in (4, 6) else "Browse")
        return target, distractor, caption

    def redraw(h):
        gui.InvalidateRect(h, None, True)
        gui.UpdateWindow(h)

    def proc(h, msg, w, l):
        if msg == RESET:
            state.update(case=w, writes=0, done=False)
            redraw(h)
            return 1
        if msg == wc.WM_LBUTTONUP:
            x, y = C.c_short(l & 65535).value, C.c_short(l >> 16).value
            target, _, _ = layout()
            state["writes"] += 1
            state["done"] = target[0] < x < target[2] and target[1] < y < target[3]
            redraw(h)
            return 0
        if msg == wc.WM_PAINT:
            dc, ps = gui.BeginPaint(h)
            try:
                old = gui.SelectObject(dc, font)
                gui.SetBkMode(dc, 1)
                target, other_rect, caption = layout()
                for j, (rect, label, bg) in enumerate(((target, caption, brush),
                      (other_rect, "Find" if state["case"] == 4 else "Overview", other))):
                    left, top, right, bottom = rect
                    if not (j == 0 and state["case"] == 6):
                        gui.FillRect(dc, rect, bg)
                        # A different, unrelated geometric mark in each layout.
                        n = 6 + ((state["case"] + j) % 4) * 3
                        gui.Rectangle(dc, left + 12, top + 21, left + 12 + n, top + 21 + n)
                    gui.DrawText(dc, label, -1, (left + 50, top, right, bottom),
                                 wc.DT_SINGLELINE | wc.DT_VCENTER)
                if state["done"]:
                    gui.DrawText(dc, "Completed", -1, (45, 340, 620, 402), wc.DT_LEFT)
                gui.SelectObject(dc, old)
            finally:
                gui.EndPaint(h, ps)
            return 0
        return gui.DefWindowProc(h, msg, w, l)

    cls.lpfnWndProc = proc
    gui.RegisterClass(cls)
    hwnd = gui.CreateWindowEx(wc.WS_EX_APPWINDOW, cls.lpszClassName,
        "OpenDive disposable control discovery", wc.WS_POPUP, 80, 40, 800, 480, 0, 0, cls.hInstance, None)
    try:
        gui.ShowWindow(hwnd, wc.SW_SHOW)
        try:
            gui.SetForegroundWindow(hwnd)
        except Exception:
            pass
        ready.put((hwnd, state, layout))
        while not stop.is_set():
            win32event.MsgWaitForMultipleObjects((), False, 20, wc.QS_ALLINPUT)
            gui.PumpWaitingMessages()
    finally:
        gui.DestroyWindow(hwnd)
        gui.UnregisterClass(cls.lpszClassName, cls.hInstance)
        for obj in (brush, other, font):
            gui.DeleteObject(obj)


def run(exe):
    stop = threading.Event()
    ready = queue.Queue()
    thread = threading.Thread(target=canvas, args=(stop, ready))
    thread.start()
    try:
        hwnd, state, layout = ready.get(timeout=10)
        until = time.monotonic() + 45
        while gui.GetForegroundWindow() != hwnd and time.monotonic() < until:
            time.sleep(.1)
        assert gui.GetForegroundWindow() == hwnd
        times = [C.c_uint64() for _ in range(4)]
        assert C.windll.kernel32.GetProcessTimes(C.c_void_p(-1), *[C.byref(t) for t in times])
        root = {"handle": hwnd, "pid": os.getpid(), "name": gui.GetWindowText(hwnd), "class":gui.GetClassName(hwnd)}
        capture = {"window":root,"process_created":times[0].value}
        failures=[]
        for case, name in enumerate(CASES):
            assert gui.SendMessage(hwnd, RESET, case, 0) == 1
            intent = {2:"preferences", 3:"refresh", 7:"preferences"}.get(case, "search")
            frame = {"request":"visual_control_goal", "goal":{"capture":capture,"intent":intent,"witness":"Completed"}}
            with subprocess.Popen([exe,"desktop-session","--execute","--trusted-desktop-session","--goals","--visual-input"],
                    stdin=subprocess.PIPE,stdout=subprocess.PIPE,text=True,encoding="utf8") as p:
                def send(line):
                    p.stdin.write(line+"\n")
                    p.stdin.flush()
                try:
                    assert json.loads(p.stdout.readline())["ready"]
                    send(json.dumps(frame))
                    for line in p.stdout:
                        event = json.loads(line)
                        if event.get("approval_required"):
                            action = event["action"]
                            r = action["request"]
                            assert r["window"] == root and r["process_created"] == times[0].value
                            if action["type"] == "desktop_visual_click":
                                assert case in POSITIVE_CASES and r["witness"] == "Completed"
                                left, top, right, bottom = layout()[0]
                                assert r["target"] == dict(x=left,y=top,width=right-left,height=bottom-top)
                            else:
                                assert action["type"] in ("desktop_visual_model_image","desktop_visual_ground")
                            send("y")
                        elif event.get("observation",{}).get("adapter")=="wgc_local_ocr":
                            o=event["observation"]
                            print(json.dumps({"case":name,"ocr_status":o["status"],"recognized_matches":o["candidates"]}),flush=True)
                        elif event.get("goal_done"):
                            print(json.dumps({"case":name,"oracle":state,"result":event}),flush=True)
                            expected = case in POSITIVE_CASES
                            if not (event["ok"] == state["done"] == expected and state["writes"] == int(expected)):
                                failures.append(name)
                            break
                    else:
                        raise AssertionError("missing outcome")
                finally:
                    p.stdin.close()
                    p.wait(timeout=8)
        assert not failures,failures
    finally:
        stop.set()
        thread.join(5)


if __name__ == "__main__":
    if not __debug__ or os.environ.get("OPENDIVE_PHYSICAL_VALIDATION") != "1":
        raise SystemExit("physical test opt-in required")
    run(sys.argv[1])
