"""Window-scoped Windows controls and input. Coordinates are physical pixels."""
import ctypes as C
from dataclasses import dataclass
import time

user = C.windll.user32
user.SetProcessDpiAwarenessContext(C.c_void_p(-4))
import win32api as api
import win32gui as gui
from pywinauto.uia_defines import IUIA, get_elem_interface
from pywinauto.keyboard import send_keys

uia = IUIA().iuia
types = IUIA().UIA_dll
mouse = api.GetCursorPos()
stopped = False


class Stop(Exception):
    pass


def guard(h=None):
    global stopped
    if stopped or api.GetAsyncKeyState(0x77) & 0x8000 or api.GetAsyncKeyState(0x1b) & 0x8000:
        stopped = True
        raise Stop("stopped")
    if mouse != api.GetCursorPos():
        stopped = True
        raise Stop("paused on mouse movement")
    if h and gui.GetForegroundWindow() != h:
        raise Stop("focus changed")


def wait(seconds, h=None):
    until = time.monotonic() + seconds
    while True:
        guard(h)
        if time.monotonic() >= until:
            return
        time.sleep(.02)


@dataclass
class Control:
    element: object
    name: str
    role: str
    box: tuple
    rid: tuple

    def pattern(self, kind):
        return get_elem_interface(self.element, kind)

    def state(self, kind, field):
        try:
            return getattr(self.pattern(kind), "Current" + field)
        except Exception:
            return None

    @property
    def center(self):
        l,t,r,b = self.box
        return ((l+r)//2, (t+b)//2)


def read_controls(h, private=False):
    root = uia.ElementFromHandle(h)
    found = root.FindAll(4, uia.CreateTrueCondition())
    l,t,r,b = gui.GetWindowRect(h)
    result = []
    for i in range(found.Length):
        e = found.GetElement(i)
        try:
            if e.CurrentIsOffscreen:
                continue
            if e.CurrentIsPassword:
                if private:
                    raise Stop("password window")
                continue
            rect = e.CurrentBoundingRectangle
            box = max(l,rect.left), max(t,rect.top), min(r,rect.right), min(b,rect.bottom)
            if box[0] >= box[2] or box[1] >= box[3]:
                continue
            result.append(Control(e, e.CurrentName or "", e.CurrentLocalizedControlType,
                                  box, tuple(e.GetRuntimeId())))
        except Stop:
            raise
        except Exception:
            continue  # element vanished during enumeration
    return result


def uncovered(h, c):
    guard(h)
    p = c.center
    if gui.GetAncestor(gui.WindowFromPoint(p), 2) != h:
        return False
    node = uia.ElementFromPoint(types.tagPOINT(*p))
    for _ in range(12):
        if not node:
            break
        if uia.CompareElements(node, c.element):
            return True
        node = uia.RawViewWalker.GetParentElement(node)
    return False


def click_point(h, c):
    global mouse
    if not uncovered(h, c):
        raise ValueError("covered")
    guard(h)
    api.SetCursorPos(c.center)
    mouse = c.center
    wait(.12, h)
    if not uncovered(h, c):
        raise ValueError("covered after hover")
    guard(h)
    api.mouse_event(2, 0, 0, 0, 0)
    api.mouse_event(4, 0, 0, 0, 0)


def type_text(h, c, text):
    guard(h)
    if c.element.CurrentIsPassword:
        raise ValueError("private")
    try:
        value = c.pattern("Value")
    except Exception:
        value = None
    if value is not None and not value.CurrentIsReadOnly:
        guard(h)
        value.SetValue(text)
        return "Value"
    c.element.SetFocus()
    wait(.1,h)
    if not c.element.CurrentHasKeyboardFocus:
        raise ValueError("unfocused")
    for char in text:
        guard(h)
        send_keys("{"+char+"}" if char in "{}+^%~()" else char, pause=0, with_spaces=True)
    return "keys"


def signature(controls):
    return [(c.rid,c.box,c.role,c.name) for c in controls]


def press(h, c, before, check, *, idempotent=False):
    guard(h)
    for kind, method in (("SelectionItem","Select"), ("Toggle","Toggle"), ("Invoke","Invoke")):
        try:
            pattern = c.pattern(kind)
            break
        except Exception:
            pass
    else:
        click_point(h, c)
        return "mouse"
    guard(h)
    getattr(pattern, method)()
    # An Invoke return alone does not say whether an app already handled it.
    # Only a repeat-safe target with a known observable state can use fallback.
    if idempotent:
        for _ in range(3):
            wait(.25,h)
            now = read_controls(h)
            if check(now) or signature(now) != signature(before):
                return method
        same = next((x for x in now if x.rid == c.rid), None)
        if same and uncovered(h, same):
            click_point(h, same)
            return method + "+mouse"
    return method
