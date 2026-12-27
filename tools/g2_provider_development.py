"""Development probe. Only drives an owned ProviderProbe compiled from the repo.
Use from repository root with arguments <opendive.exe> <ProviderProbe.exe>.
Requires pywin32 and comtypes. Never run as an optimized Python script.
"""
import argparse, hashlib, json, pathlib, subprocess, sys, time, uuid
if not __debug__:
    raise SystemExit("assertions required")
sys.path.insert(0, str(pathlib.Path("research/g2-holdout-v1").resolve()))
import win32gui as gui
from win32process import GetWindowThreadProcessId
from oracle import U, CreateObject
from replay_session import Session


def root_of(child, name, binary):
    deadline = time.monotonic() + 8
    with Session(binary) as session:
        while time.monotonic() < deadline:
            assert child.poll() is None
            windows = session.act(dict(type="desktop_inspect"))["windows"]
            owned = [w for w in windows if w["pid"] == child.pid and w["name"] == name]
            if owned:
                assert len(owned) == 1
                return owned[0]
            time.sleep(.12)
    raise TimeoutError("owned root")


def identity_oracle(w, role, label):
    ui = CreateObject(U.CUIAutomation, interface=U.IUIAutomation)
    root = ui.ElementFromHandle(w["handle"])
    assert root.CurrentProcessId == w["pid"]
    matches = root.FindAll(U.TreeScope_Descendants, ui.CreatePropertyCondition(U.UIA_ControlTypePropertyId, role))
    found = [e for i in range(matches.Length) if (e := matches.GetElement(i)).CurrentName == label]
    assert len(found) == 1
    e = found[0]
    assert e.CurrentProcessId == w["pid"] and not e.CurrentIsPassword
    data = {}
    for field, read in (("direct", e.GetRuntimeId), ("property", lambda: e.GetCurrentPropertyValueEx(U.UIA_RuntimeIdPropertyId, True))):
        try:
            value = read()
            if field == "property" and ui.CheckNotSupported(value):
                data[field+"_unsupported"] = True
            else:
                data[field] = list(value or ())
        except Exception as error:
            data[field+"_error"] = str(error)[:160]
    return data


def run(binary, fixture, kind, baseline, property_probe, negotiate_role):
    title = "Development-" + uuid.uuid4().hex
    label = "Second-" + uuid.uuid4().hex[:6]
    child = subprocess.Popen([fixture, title, str(kind), label, "Third", "32", "318", "unicode"])
    try:
        w = root_of(child, title, binary)
        if property_probe:
            live = subprocess.run([property_probe,str(w["handle"]),str(child.pid)], timeout=10, text=True, capture_output=True)
            assert live.returncode == 0, live.stderr
            data = json.loads(live.stdout)
            ui = CreateObject(U.CUIAutomation, interface=U.IUIAutomation)
            el = ui.ElementFromHandle(w["handle"])
            assert el.CurrentProcessId == child.pid
            assert list(el.GetCurrentPropertyValueEx(U.UIA_RuntimeIdPropertyId, True)) == data["runtime_property"]
            print(json.dumps(data),flush=True)
        def owned(h):
            assert child.poll() is None and gui.IsChild(w["handle"], h) and GetWindowThreadProcessId(h)[1] == child.pid
            return h
        if kind == 2:
            h = owned(gui.GetDlgItem(w["handle"], 318))
            with Session(binary) as s:
                obs = s.act(dict(type="desktop_edit_controls", window=w))
                target, = [v for v in obs["controls"] if v["target"]["handle"] == h]
                assert target["value"] == "initial"
                before = target["selection"]
                for key, mods, expected in [("a",["ctrl"],[0,7]),("home",["ctrl"],[0,0]),("right",["ctrl","shift"],[0,7])]:
                    action = dict(type="desktop_edit_selection", target=target["target"], expected="initial", before=before,
                                  selection=dict(kind="shortcut",key=key,modifiers=mods))
                    result = s.act(action)
                    actual = gui.SendMessage(owned(h), 0xB0, 0, 0)
                    assert [actual & 65535, actual >> 16] == expected == result["selection"]
                    assert gui.SendMessage(owned(h), 0xE, 0, 0) == 7
                    print(json.dumps(dict(key=key, mods=mods, selection=expected, dispatch_us=result["dispatch_us"])),flush=True)
                    before = expected
            # Windows retains an enabled child style when its owner is disabled.
            # Simulate this modal block on the owned root only.
            assert child.poll() is None and GetWindowThreadProcessId(w["handle"])[1] == child.pid
            gui.EnableWindow(w["handle"], False)
            with Session(binary) as s:
                try:
                    s.act(dict(type="desktop_edit_selection",target=target["target"],expected="initial",before=before,
                               selection=dict(kind="shortcut",key="home",modifiers=["ctrl"])))
                except RuntimeError as exc:
                    assert "disabled root" in str(exc)
                    assert gui.SendMessage(owned(h),0xB0,0,0) == (7 << 16)
                    print(json.dumps(dict(disabled_owner_refused=True)),flush=True)
                else:
                    raise AssertionError("disabled owner accepted write")
            return
        role = [50019,50007][kind]
        identity = identity_oracle(w,role,label)
        print(json.dumps(dict(role=role,oracle=identity)),flush=True)
        with Session(binary) as s:
            try:
                strict = s.act(dict(type="desktop_uia_observe_named",window=w,role=role,name=label))
            except RuntimeError as exc:
                print(json.dumps(dict(strict_refusal=str(exc))),flush=True)
                assert "runtime" in str(exc).lower()
            else:
                item, = strict["controls"]
                source = item.get("runtime_source", "direct" if baseline else None)
                assert source and item["target"]["runtime"] == identity[source]
                print(json.dumps(dict(strict_source=source)),flush=True)
        if negotiate_role:
            with Session(binary) as absent_session:
                try:
                    absent_session.act(dict(type="desktop_selection_observe",window=w,role=0,name="Absent-"+uuid.uuid4().hex))
                except RuntimeError as error:
                    assert "absent" in str(error)
                    print(json.dumps(dict(absent_refused=True,role=role)),flush=True)
                else:
                    raise AssertionError("an absent label yielded a proposal")
        with Session(binary) as s:
            proposal = s.act(dict(type="desktop_selection_observe",window=w,role=0 if negotiate_role else role,name=label))
            if negotiate_role:
                assert proposal["resolved_role"] == role and proposal["role_negotiated"] is True
            op = proposal["action"]
            t = op["target"]
            assert proposal["input_dispatched"] is False and proposal["authorization"] == "proposal_only"
            assert op["type"] in ["desktop_uia_select","desktop_legacy_select"]
            assert t["role"] == role and t["name"] == label and t["root"] == w
            controls = []
            gui.EnumChildWindows(w["handle"],lambda h,_: controls.append(h),None)
            native, = [h for h in controls if ("systabcontrol32","listbox")[kind] in gui.GetClassName(h).lower()]
            def index():
                return gui.SendMessage(owned(native), (0x130B,0x188)[kind], 0, 0)
            assert index() == 0
            result = s.act(op)
            assert result["verified"] and index() == 1
            print(json.dumps(dict(route=op["type"],role=role,index=1,dispatch_us=result["dispatch_us"],negotiated=negotiate_role,
                discovery_us=proposal.get("discovery_us"),provider_preparation_us=proposal.get("provider_preparation_us"),
                revalidate_us=proposal.get("revalidate_us"))),flush=True)
    finally:
        if child.poll() is None:
            child.terminate()
        child.wait(timeout=5)


if __name__ == "__main__":
    parser = argparse.ArgumentParser()
    parser.add_argument("binary")
    parser.add_argument("fixture")
    parser.add_argument("--baseline",action="store_true")
    parser.add_argument("--property-probe")
    parser.add_argument("--negotiate-role",action="store_true")
    args = parser.parse_args()
    print(hashlib.sha256(pathlib.Path(args.binary).read_bytes()).hexdigest(),flush=True)
    failed = False
    for kind in range(2 if args.baseline else 3):
        try:
            run(args.binary,args.fixture,kind,args.baseline,args.property_probe,args.negotiate_role)
        except Exception:
            import traceback
            traceback.print_exc()
            failed = True
    sys.exit(int(failed))
