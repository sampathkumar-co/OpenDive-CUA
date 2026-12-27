"""Owned, attended Windows fixture for one real semantic reflex and its outcome."""
import argparse
import ctypes as C
import json
import os
from pathlib import Path
import queue
import subprocess
import threading
import time
from ctypes import wintypes as W

import win32con as wc
import win32event
import win32gui as gui
import win32ui

WIDTH, HEIGHT = 660, 350
TITLE = "OpenDive disposable semantic reflex"
CLASS = "OpenDiveSemanticReflexFixture"
BUTTON = (70, 46, 355, 126)
TRIGGER = (60, 158, 420, 225)
OUTCOME = (60, 260, 420, 330)
ICON = (490, 48, 540, 98)
PUBLISH = wc.WM_APP + 79
USER = C.WinDLL("user32", use_last_error=True)
USER.SetThreadDpiAwarenessContext.argtypes = [C.c_void_p]
USER.SetThreadDpiAwarenessContext.restype = C.c_void_p
USER.GetDpiForWindow.argtypes = [W.HWND]
USER.GetDpiForWindow.restype = W.UINT
DWM = C.WinDLL("dwmapi")
DWM.DwmGetWindowAttribute.argtypes = [W.HWND, W.DWORD, C.c_void_p, W.DWORD]
DWM.DwmGetWindowAttribute.restype = C.c_long
DPI_AWARENESS = {"per-monitor-v2": -4, "system": -2, "unaware": -1}


def bounds(rect):
    x, y, right, bottom = rect
    return {"x": x, "y": y, "width": right - x, "height": bottom - y}


def fixture(stop, ready, state, awareness):
    previous = USER.SetThreadDpiAwarenessContext(C.c_void_p(DPI_AWARENESS[awareness]))
    assert previous, "fixture DPI context unavailable"
    background = gui.CreateSolidBrush(0xFFFFFF)
    panel = gui.CreateSolidBrush(0xE5E5E5)
    ink = gui.CreateSolidBrush(0x1A1A1A)
    font = win32ui.CreateFont({"name": "Segoe UI", "height": -30, "weight": 600})

    def paint(hwnd):
        dc, ps = gui.BeginPaint(hwnd)
        old = gui.SelectObject(dc, font.GetSafeHandle())
        try:
            gui.FillRect(dc, (0, 0, WIDTH, HEIGHT), background)
            gui.FillRect(dc, BUTTON, panel)
            gui.SetBkMode(dc, wc.TRANSPARENT)
            gui.SetTextColor(dc, 0x000000)
            flags = wc.DT_SINGLELINE | wc.DT_CENTER | wc.DT_VCENTER
            gui.DrawText(dc, "Open preview", -1, BUTTON, flags)
            for r in [(496, 52, 506, 92), (506, 52, 533, 62), (506, 68, 526, 79),
                      (510, 84, 534, 94)]:
                gui.FillRect(dc, r, ink)
            if state["producer_ns"]:
                gui.DrawText(dc, "Preview ready", -1, TRIGGER, flags)
            if state["clicks"]:
                gui.DrawText(dc, "Preview expanded", -1, OUTCOME, flags)
        finally:
            gui.SelectObject(dc, old)
            gui.EndPaint(hwnd, ps)

    def proc(hwnd, msg, wparam, lparam):
        if msg == wc.WM_PAINT:
            paint(hwnd)
            return 0
        if msg == PUBLISH:
            state["producer_ns"] = time.perf_counter_ns()
            gui.InvalidateRect(hwnd, None, False)
            gui.UpdateWindow(hwnd)
            return 0
        if msg == wc.WM_LBUTTONUP:
            x, y = lparam & 0xFFFF, lparam >> 16 & 0xFFFF
            if BUTTON[0] <= x < BUTTON[2] and BUTTON[1] <= y < BUTTON[3]:
                state["clicks"] += 1
                state["click_received_ns"] = time.perf_counter_ns()
                gui.InvalidateRect(hwnd, None, False)
                gui.UpdateWindow(hwnd)
                return 0
        return gui.DefWindowProc(hwnd, msg, wparam, lparam)

    cls = gui.WNDCLASS()
    cls.hInstance = gui.GetModuleHandle(None)
    cls.lpszClassName = CLASS
    cls.lpfnWndProc = proc
    gui.RegisterClass(cls)
    hwnd = gui.CreateWindowEx(wc.WS_EX_APPWINDOW, CLASS, TITLE, wc.WS_POPUP,
                             120, 120, WIDTH, HEIGHT, 0, 0, cls.hInstance, None)
    try:
        gui.ShowWindow(hwnd, wc.SW_SHOW)
        gui.UpdateWindow(hwnd)
        # Request standard activation once. Windows may deny it. The driver
        # still requires observed foreground and never sends activation input.
        if gui.GetForegroundWindow() != hwnd:
            try:
                gui.SetForegroundWindow(hwnd)
            except gui.error:
                pass
        ready.put(hwnd)
        while not stop.is_set():
            win32event.MsgWaitForMultipleObjects((), False, 20, wc.QS_ALLINPUT)
            gui.PumpWaitingMessages()
    finally:
        gui.DestroyWindow(hwnd)
        gui.UnregisterClass(CLASS, cls.hInstance)
        for brush in (background, panel, ink):
            gui.DeleteObject(brush)
        USER.SetThreadDpiAwarenessContext(previous)


def run(binary, awareness):
    stop, ready = threading.Event(), queue.Queue()
    state = {"producer_ns": 0, "click_received_ns": 0, "clicks": 0}
    thread = threading.Thread(target=fixture, args=(stop, ready, state, awareness))
    thread.start()
    producer = None
    try:
        hwnd = ready.get(timeout=10)
        print("Select the OpenDive disposable semantic reflex window and leave it in front.", flush=True)
        deadline = time.monotonic() + 45
        while gui.GetForegroundWindow() != hwnd and time.monotonic() < deadline:
            time.sleep(.05)
        assert gui.GetForegroundWindow() == hwnd, "foreground unavailable; no capture"
        physical = W.RECT()
        assert DWM.DwmGetWindowAttribute(hwnd, 9, C.byref(physical), C.sizeof(physical)) == 0
        width = physical.right - physical.left
        height = physical.bottom - physical.top
        assert width > 0 and height > 0
        def physical_bounds(rect):
            left, top, right, bottom = rect
            return (left * width // WIDTH, top * height // HEIGHT,
                    right * width // WIDTH, bottom * height // HEIGHT)
        button_scope = physical_bounds(BUTTON)
        times = [C.c_uint64() for _ in range(4)]
        assert C.windll.kernel32.GetProcessTimes(C.c_void_p(-1), *[C.byref(v) for v in times])
        window = {"handle":hwnd,"pid":os.getpid(),"class":CLASS,"name":TITLE}
        with subprocess.Popen([str(binary), "desktop-session", "--execute", "--trusted-desktop-session",
                               "--goals", "--visual-input"],
                              stdin=subprocess.PIPE, stdout=subprocess.PIPE, text=True,
                              encoding="utf-8") as proc:
            def recv():
                line = proc.stdout.readline()
                if not line:
                    raise RuntimeError("broker closed")
                return json.loads(line)

            def send(line):
                proc.stdin.write(line + "\n")
                proc.stdin.flush()

            def drive(action):
                nonlocal producer
                send(json.dumps(action))
                while True:
                    row = recv()
                    if row.get("approval_required"):
                        action = row["action"]
                        kind = action["type"]
                        assert kind in {"desktop_visual_model_image", "desktop_visual_ground_batch",
                                        "desktop_visual_feature_watch", "desktop_visual_click"}, row
                        if kind == "desktop_visual_ground_batch":
                            assert all(request["window"] == window for request in action["requests"]), row
                        else:
                            request = action["request"]
                            assert request.get("window", request.get("watch", {}).get("window")) == window, row
                        assert gui.GetForegroundWindow() == hwnd, "fixture left foreground"
                        if kind == "desktop_visual_feature_watch":
                            assert producer is None
                            assert request["watch"]["window"] == window
                        if kind == "desktop_visual_click":
                            target = request["target"]
                            assert request["witness"] == "Preview expanded" and state["producer_ns"]
                            x, y = target["x"] + target["width"] // 2, target["y"] + target["height"] // 2
                            assert button_scope[0] <= x < button_scope[2] and button_scope[1] <= y < button_scope[3]
                        send("y")
                        if kind == "desktop_visual_feature_watch":
                            producer = threading.Timer(.5, gui.PostMessage, args=(hwnd, PUBLISH, 0, 0))
                            producer.start()
                    elif row.get("goal_done"):
                        assert row["ok"], row
                        return row["observation"]

            try:
                assert recv()["semantic_reflex"]
                enrollment = drive({"request":"semantic_enroll","goal":{"scope":{"window":window,
                    "process_created":times[0].value},"controls":[
                        {"id":"open","label":"Open preview"},
                        {"id":"ready","label":"Preview ready","seed":bounds(physical_bounds(TRIGGER))},
                        {"id":"symbol","seed":bounds(physical_bounds(ICON))}]}})
                assert enrollment["controls"][1]["evidence"] == "label_not_observed", enrollment
                result = drive({"request":"semantic_react","goal":{"duration_ms":2000,"target":"open",
                    "trigger":"ready","outcome":"Preview expanded","wake_region":bounds(physical_bounds(TRIGGER))}})
                verified_ns = time.perf_counter_ns()
                assert result["verified"] and result["result"]["visible_witness_verified"], result
                assert state["clicks"] == 1 and state["producer_ns"] > 0
                print("G4_SEMANTIC_REFLEX", json.dumps({"qualification":False,"physical_fixture":True,
                    "independent_click_count":state["clicks"],
                    "fixture_dpi_awareness":awareness,"fixture_window_dpi":USER.GetDpiForWindow(hwnd),
                    "fixture_logical_size":[WIDTH,HEIGHT],"fixture_physical_size":[width,height],
                    "producer_to_click_us":(state["click_received_ns"]-state["producer_ns"])//1000,
                    "producer_to_verified_us":(verified_ns-state["producer_ns"])//1000,
                    "result":result}), flush=True)
                proc.stdin.close()
                assert proc.wait(timeout=10) == 0
            finally:
                if proc.poll() is None:
                    proc.kill()
                    proc.wait(timeout=5)
    finally:
        stop.set()
        if producer:
            producer.cancel()
            producer.join(timeout=5)
        thread.join(timeout=5)


if __name__ == "__main__":
    if not __debug__ or os.environ.get("OPENDIVE_PHYSICAL_VALIDATION") != "1":
        raise SystemExit("launch only from the attended development fixture")
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("binary", type=Path)
    parser.add_argument("--dpi-awareness", choices=DPI_AWARENESS, default="per-monitor-v2")
    args = parser.parse_args()
    run(args.binary.resolve(strict=True), args.dpi_awareness)
