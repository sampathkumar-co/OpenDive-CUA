"""Isolated one-step UIA transfer and refusal tests. Disposable windows only."""
import ctypes as C
import json
import os
import random
from pathlib import Path
import win32gui as gui
import win32process
from transfer import roles
from owned import OwnedTree, resolve, candidates
from capabilities import plan, identity
from replay_session import Session, eligible, oracle


def state(tree, root, k, app):
    controls = []
    def inspect(h, _):
        cls = gui.GetClassName(h).lower()
        if ("systabcontrol32", "listbox", "edit", "combobox")[k] in cls:
            controls.append(h)
        return True
    gui.EnumChildWindows(root["handle"], inspect, None)
    assert len(controls) == (1 if k < 2 else 2), "control count"
    result = []
    for h in sorted(controls, key=lambda h: gui.GetWindowRect(h)[1]):
        assert tree.owns(win32process.GetWindowThreadProcessId(h)[1])
        if app != "forms":
            assert bool(C.windll.user32.IsWindowUnicode(C.c_void_p(h))) == (app == "wide")
        if k == 2:
            buf = C.create_unicode_buffer(128)
            C.windll.user32.SendMessageW(C.c_void_p(h), 13, len(buf), buf)
            result.append(buf.value)
        else:
            result.append(gui.SendMessage(h, (0x130b, 0x188, 0, 0x157)[k], 0, 0))
    return result


def observe(root, goal, target, tree, k, app, slot):
    if k != 3 or not target.get("native_handle"):
        return oracle(root, goal)
    # Expanded popups can repeat descendants. Rebind to the approved HWND
    # in this independent client and verify its runtime identity as well.
    from oracle import U, CreateObject
    ui = CreateObject(U.CUIAutomation, interface=U.IUIAutomation)
    h = target["native_handle"]
    assert gui.IsChild(root["handle"], h) and tree.owns(win32process.GetWindowThreadProcessId(h)[1])
    e = ui.ElementFromHandle(h)
    assert e.CurrentProcessId == root["pid"] and e.CurrentNativeWindowHandle == h
    assert list(e.GetRuntimeId()) == target["runtime"]
    assert e.CurrentControlType == goal["role"] and e.CurrentName == goal["name"]
    assert e.CurrentIsEnabled and not e.CurrentIsOffscreen and not e.CurrentIsPassword
    expanded = bool(state(tree, root, k, app)[slot])
    if e.GetCurrentPropertyValue(U.UIA_IsExpandCollapsePatternAvailablePropertyId):
        p = e.GetCurrentPattern(U.UIA_ExpandCollapsePatternId).QueryInterface(U.IUIAutomationExpandCollapsePattern)
        assert p.CurrentExpandCollapseState == int(expanded)
    return dict(name=e.CurrentName, automation_id=e.CurrentAutomationId,
                expanded="Expanded" if expanded else "Collapsed")


def trial(app, k, kind, j):
    seed = 41700 + 10*k + j
    rng = random.Random(seed)
    def token():
        return "K"+str(rng.getrandbits(44))
    label, title = token(), token()
    duplicate = j == 3
    labels = [label, label if duplicate else label+"X"]
    slot = j % 2
    if slot:
        labels.reverse()
    goal = dict(role=roles[kind], name=label, op="open")
    if k == 2:
        goal.update(op="edit", value=token()+("\u03a9" if j==4 else ""))
    initial = [[0], [0], ["initial", "initial"], [0, 0]][k]
    expected = initial.copy()
    if k < 2:
        expected[0] = slot+1
    else:
        expected[slot] = goal.get("value", 1)
    row = dict(app=app, kind=kind, seed=seed, duplicate=duplicate, passed=False)
    args = [title, str(k), *labels, str(rng.randint(5,45)), str(rng.randint(100,9000)), app]
    tree = OwnedTree(str(Path("ProviderProbe.exe").resolve()), args)
    root = None
    try:
        with Session(str(Path("target/release/opendive.exe").resolve())) as session:
            row["stage"] = "resolve"
            try:
                root, control, scope = resolve(tree, eligible, session, goal, row)
            except RuntimeError as e:
                if duplicate and "ambiguous control" in str(e) and row.get("matches")==2:
                    root, = candidates(tree, eligible)
                    assert root["name"] == title and state(tree,root,k,app) == initial
                    row.update(passed=True, refused=True)
                    return row
                raise
            assert not duplicate, "duplicate resolved"
            row["stage"] = "before"
            assert root["name"] == title and state(tree,root,k,app) == initial
            before = observe(root, goal, control['target'], tree, k, app, slot)
            row["stage"] = "plan"
            action, check = plan(control, goal, before)
            assert action["type"] == "desktop_uia_"+("select","select","set_value","expand")[k]
            assert tree.owns(root["pid"]) and candidates(tree,eligible)==scope
            row["stage"] = "dispatch"
            try:
                reply = session.act(action)
            except RuntimeError as e:
                if app=="ansi" and j==4 and "ANSI edit requires lossless ASCII" in str(e):
                    assert state(tree,root,k,app)==initial
                    row.update(passed=True, refused=True)
                    return row
                raise
            assert not (app=="ansi" and j==4), "lossy edit accepted"
            row.update(dispatch_us=reply["dispatch_us"], verified=reply["verified"], stage="check")
            after = observe(root, goal, control['target'], tree, k, app, slot)
            identity(control, after)
            assert reply["verified"] and check(after)
            assert state(tree,root,k,app) == expected, "wrong native state"
            row.update(passed=True, stage="complete")
    except Exception as e:
        row.update(error=repr(e)[:240])
        if root:
            try:
                actual = state(tree,root,k,app)
                row.update(changed=actual!=initial, reached=actual==expected)
            except Exception as err:
                row["read_error"] = repr(err)[:100]
    finally:
        assert tree.close()
    return row


if __name__ == "__main__":
    if not __debug__ or os.environ.get("OPENDIVE_PHYSICAL_VALIDATION") != "1":
        raise SystemExit("opt in required")
    results = []
    for k, kind in enumerate(roles):
        for app in (("forms",) if k<2 else ("forms","ansi","wide")):
            for j in range(5 if k==2 else 4):
                row = trial(app,k,kind,j)
                print("PROBE",json.dumps(row), flush=True)
                results.append(row)
    raise SystemExit(int(not all(r["passed"] for r in results)))
