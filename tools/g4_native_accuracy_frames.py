"""Capture two disposable native Windows dialogs for synthetic-only research."""
import base64
import ctypes as C
from ctypes import wintypes as W
import json
import os
from pathlib import Path
import struct
import sys
import threading
import time
import zlib

import win32con as wc
import win32gui as gui
from win32process import GetWindowThreadProcessId

user = C.WinDLL("user32", use_last_error=True)
gdi = C.WinDLL("gdi32", use_last_error=True)
comdlg = C.WinDLL("comdlg32", use_last_error=True)
user.PrintWindow.argtypes = [W.HWND, W.HDC, W.UINT]
gdi.CreateCompatibleDC.argtypes = [W.HDC]
gdi.CreateCompatibleDC.restype = W.HDC
gdi.CreateDIBSection.argtypes = [W.HDC, C.c_void_p, W.UINT, C.POINTER(C.c_void_p), W.HANDLE, W.DWORD]
gdi.CreateDIBSection.restype = W.HANDLE
gdi.SelectObject.argtypes = [W.HDC, W.HANDLE]
gdi.SelectObject.restype = W.HANDLE
gdi.DeleteObject.argtypes = [W.HANDLE]
gdi.DeleteDC.argtypes = [W.HDC]
user.MessageBoxW.argtypes = [W.HWND, W.LPCWSTR, W.LPCWSTR, W.UINT]


class ChooseColor(C.Structure):
    _fields_ = [("size", W.DWORD), ("owner", W.HWND), ("instance", W.HWND),
        ("result", W.DWORD), ("custom", C.POINTER(W.DWORD)), ("flags", W.DWORD),
        ("data", W.LPARAM), ("hook", C.c_void_p), ("template", W.LPCWSTR)]


def choose_color():
    values = (W.DWORD * 16)(*[0xffffff] * 16)
    dlg = ChooseColor()
    dlg.size = C.sizeof(dlg)
    dlg.custom = values
    dlg.result = 0xE29646
    dlg.flags = 0x3
    comdlg.ChooseColorW(C.byref(dlg))


def question():
    user.MessageBoxW(None, "Save the changes to SampleSketch?", "SampleSketch development prompt", 0x23)


def screenshot(hwnd):
    left, top, right, bottom = gui.GetWindowRect(hwnd)
    w,h = right-left,bottom-top
    assert 100 <= w <= 1400 and 40 <= h <= 900
    header = C.create_string_buffer(struct.pack("<IiiHHIIiiII",40,w,-h,1,32,0,0,0,0,0,0))
    dc = gdi.CreateCompatibleDC(None)
    pixels = C.c_void_p()
    bitmap = gdi.CreateDIBSection(dc, header, 0, C.byref(pixels), None, 0)
    assert dc and bitmap and pixels
    old = gdi.SelectObject(dc,bitmap)
    try:
        assert user.PrintWindow(hwnd,dc,2)
        bgr = C.string_at(pixels,w*h*4)
    finally:
        gdi.SelectObject(dc,old)
        gdi.DeleteObject(bitmap)
        gdi.DeleteDC(dc)
    assert len(set(bgr[::4])) > 2, "blank dialog capture"
    data = bytearray()
    for y in range(h):
        row = bgr[y*w*4:(y+1)*w*4]
        data.extend(b"\0")
        for b,g,r,_ in struct.iter_unpack("BBBB",row):
            data.extend((r,g,b))
    def chunk(kind, payload):
        return struct.pack(">I",len(payload))+kind+payload+struct.pack(">I",zlib.crc32(kind+payload))
    png=b"\x89PNG\r\n\x1a\n"+chunk(b"IHDR",struct.pack(">IIBBBBB",w,h,8,2,0,0,0))+chunk(b"IDAT",zlib.compress(data,5))+chunk(b"IEND",b"")
    return png,[w,h],(left,top)


def sample(launch,cases):
    thread=threading.Thread(target=launch,daemon=True)
    thread.start()
    window=None
    try:
        deadline=time.monotonic()+8
        while time.monotonic()<deadline:
            found=[]
            def locate(h,_):
                tid,pid=GetWindowThreadProcessId(h)
                if pid==os.getpid() and tid==thread.native_id and gui.GetClassName(h)=="#32770" and gui.IsWindowVisible(h):
                    found.append(h)
            gui.EnumWindows(locate,None)
            if found:
                assert len(found)==1
                window=found[0]
                break
            time.sleep(.06)
        assert window
        time.sleep(.2)
        png,size,(x,y)=screenshot(window)
        rows=[]
        for query,status,button in cases:
            rect=None
            if button is not None:
                control=gui.GetDlgItem(window,button)
                assert gui.IsWindowVisible(control) and gui.IsWindowEnabled(control)
                l,t,r,b=gui.GetWindowRect(control)
                rect=[l-x,t-y,r-x,b-y]
                assert 0<=rect[0]<rect[2]<=size[0] and 0<=rect[1]<rect[3]<=size[1],rect
            rows.append(dict(query=query,expected=status,box=rect,size=size,
                png=base64.b64encode(png).decode("ascii")))
        return rows
    finally:
        if window and gui.IsWindow(window):
            gui.PostMessage(window,wc.WM_CLOSE,0,0)
        thread.join(3)


if __name__ == "__main__":
    if os.environ.get("OPENDIVE_PHYSICAL_VALIDATION")!="1":
        sys.exit("physical validation opt-in required")
    assert user.SetProcessDpiAwarenessContext(C.c_void_p(-4))
    examples=sample(choose_color,[
        ("Commit the selected hue and close the chooser.","target",1),
        ("Leave the selected hue unchanged and dismiss this dialog.","target",2),
        ("Pick a swatch. I have not told you which hue.","ambiguous",None),
        ("Import an ICC color profile from a file.","not_found",None),
    ])+sample(question,[
        ("Discard the unsaved changes and continue closing.","target",7),
        ("Keep working on the current document without saving or discarding right now.","target",2),
        ("Preserve the new changes and continue closing.","target",6),
        ("Save these changes under a different filename.","not_found",None),
    ])
    Path(sys.argv[1]).write_text(json.dumps(examples),encoding="utf8")
    print("Captured",len(examples),"cases from two self-owned native dialog surfaces.")
