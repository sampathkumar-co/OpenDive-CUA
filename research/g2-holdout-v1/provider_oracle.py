"""Independent direct native-provider observation, disposable fixture only.

The executor target is deliberately not an input. All independently
enumerated native controls are checked against the exact frozen selector.
"""
import json
import sys
import win32gui as gui
import win32process
from oracle import U, CreateObject


def observe(handle, pid, goal, handles):
    assert 1 <= len(handles) <= 64 and len(set(handles)) == len(handles)
    ui = CreateObject(U.CUIAutomation, interface=U.IUIAutomation)
    root = ui.ElementFromHandle(handle)
    assert root.CurrentProcessId == pid and root.CurrentNativeWindowHandle == handle
    result = []
    for h in handles:
        assert gui.IsChild(handle, h) and win32process.GetWindowThreadProcessId(h)[1] == pid
        e = ui.ElementFromHandle(h)
        assert e.CurrentProcessId == pid and e.CurrentNativeWindowHandle == h
        if e.CurrentControlType != goal["role"] or e.CurrentName != goal["name"]:
            continue
        if not e.CurrentIsEnabled or e.CurrentIsOffscreen or e.CurrentIsPassword:
            continue
        expanded = bool(gui.SendMessage(h, 0x157, 0, 0))
        if e.GetCurrentPropertyValue(U.UIA_IsExpandCollapsePatternAvailablePropertyId):
            p = e.GetCurrentPattern(U.UIA_ExpandCollapsePatternId).QueryInterface(U.IUIAutomationExpandCollapsePattern)
            assert p.CurrentExpandCollapseState == int(expanded)
        result.append(dict(name=e.CurrentName, automation_id=e.CurrentAutomationId,
                           value=None, selected=None, expanded="Expanded" if expanded else "Collapsed",
                           native_handle=h, runtime=list(e.GetRuntimeId())))
    assert root.CurrentProcessId == pid and root.CurrentNativeWindowHandle == handle
    return result


if __name__ == "__main__":
    if not __debug__:
        raise SystemExit("assertions required")
    print(json.dumps(observe(*json.loads(sys.argv[1]))))
