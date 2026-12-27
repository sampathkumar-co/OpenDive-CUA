"""Isolated one-step UIA transfer and refusal tests. Disposable windows only."""
import ctypes as C
import json
import os
import random
import subprocess
import sys
from pathlib import Path
import win32gui as gui
import win32process
from transfer import roles
from owned import OwnedTree, resolve, candidates
from capabilities import plan, identity
from replay_session import Session, eligible, oracle


def native_controls(tree, root, k, app):
    controls = []
    def inspect(h, _):
        cls = gui.GetClassName(h).lower()
        if ("systabcontrol32", "listbox", "edit", "combobox")[k] in cls:
            controls.append(h)
        return True
    gui.EnumChildWindows(root["handle"], inspect, None)
    assert len(controls) == (1 if k < 2 else 2), "control count"
    controls.sort(key=lambda h: gui.GetWindowRect(h)[1])
    for h in controls:
        assert tree.owns(win32process.GetWindowThreadProcessId(h)[1])
        if app != "forms":
            assert bool(C.windll.user32.IsWindowUnicode(C.c_void_p(h))) == (app == "wide")
    return controls


def state(tree, root, k, app):
    result = []
    for h in native_controls(tree, root, k, app):
        if k == 2:
            buf = C.create_unicode_buffer(128)
            C.windll.user32.SendMessageW(C.c_void_p(h), 13, len(buf), buf)
            result.append(buf.value)
        else:
            result.append(gui.SendMessage(h, (0x130b, 0x188, 0, 0x157)[k], 0, 0))
    return result


def observe(root, goal, control, tree, k, app, slot):
    if k != 3:
        return oracle(root, goal)
    # Discover all native combo handles independently of the executor.
    # The fixture's predeclared slot is an independent identity witness,
    # not an input to the executor's target selection.
    handles = native_controls(tree, root, k, app)
    payload = json.dumps([root["handle"], root["pid"], goal, handles])
    r = subprocess.run([sys.executable, str(Path(__file__).with_name("provider_oracle.py")), payload],
                       capture_output=True, text=True, encoding="utf-8", timeout=20)
    if r.returncode:
        raise RuntimeError("provider oracle unavailable: " + r.stderr[-500:])
    matches = json.loads(r.stdout)
    assert len(matches) == 1, ("independent provider match count", len(matches))
    found = matches[0]
    assert found["native_handle"] == handles[slot], "independent fixture target mismatch"
    # Compare to executor only AFTER independent unique selection.
    target = control["target"]
    assert found["native_handle"] == target["native_handle"] and found["runtime"] == target["runtime"], "executor provider identity mismatch"
    native = state(tree, root, k, app)
    assert found["expanded"] == ("Expanded" if native[slot] else "Collapsed"), "provider/native state mismatch"
    return found


def trial(app, k, kind, j, negotiated=False):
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
    tree = None
    root = None
    try:
        tree = OwnedTree(str(Path("ProviderProbe.exe").resolve()), args)
        with Session(str(Path("target/release/opendive.exe").resolve())) as session:
            row["stage"] = "resolve"
            # Semantic selection role, not a framework, application name or
            # fixture layout, chooses the provider-neutral discovery request.
            if negotiated and goal["op"]=="open" and goal["role"] in (50007,50013,50019,50024,50029):
                from msaa_selection_experiment import snapshot
                import time
                deadline=time.monotonic()+5
                while time.monotonic()<deadline:
                    scope=candidates(tree,eligible)
                    if len(scope)==1:
                        root=scope[0]
                        try:
                            if state(tree,root,k,app)==initial:break
                        except AssertionError:pass
                    time.sleep(.1)
                else:raise RuntimeError("fixture unavailable")
                assert root["name"]==title
                parent,=native_controls(tree,root,k,app)
                before=snapshot(root,parent,goal["role"])
                try:
                    proposed=session.act(dict(type="desktop_selection_observe",window=root,role=goal["role"],name=label))
                except RuntimeError as err:
                    if duplicate and "selection target absent or ambiguous" in str(err):
                        assert sum(x[3]==label for x in before)==2
                        assert snapshot(root,parent,goal["role"])==before and state(tree,root,k,app)==initial
                        row.update(passed=True,refused=True,route="negotiated")
                        return row
                    raise
                assert not duplicate and proposed["authorization"]=="proposal_only" and proposed["input_dispatched"] is False
                action=proposed["action"];target=action["target"]
                assert action["type"] in ("desktop_legacy_select","desktop_uia_select")
                assert target["root"]==root and target["role"]==goal["role"] and target["name"]==label
                assert candidates(tree,eligible)==scope and tree.owns(root["pid"])
                assert snapshot(root,parent,goal["role"])==before and state(tree,root,k,app)==initial
                expected_child,=[x[0] for x in before if x[3]==label]
                if action["type"]=="desktop_legacy_select":
                    assert target["parent"]==parent and target["child_id"]==expected_child
                reply=session.act(action)
                after=snapshot(root,parent,goal["role"])
                assert [(x[0],x[1],x[3]) for x in after]==[(x[0],x[1],x[3]) for x in before]
                assert [x[0] for x in after if x[2]&2]==[expected_child]
                assert reply["verified"] and state(tree,root,k,app)==expected
                row.update(passed=True,verified=True,dispatch_us=reply["dispatch_us"],route=action["type"],stage="complete")
                return row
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
            before = observe(root, goal, control, tree, k, app, slot)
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
            after = observe(root, goal, control, tree, k, app, slot)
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
        try:
            row["cleanup"] = tree is not None and tree.close()
        except Exception as err:
            row.update(cleanup=False, cleanup_error=repr(err)[:160])
        if not row["cleanup"]:
            row["passed"] = False
    return row


if __name__ == "__main__":
    if not __debug__ or os.environ.get("OPENDIVE_PHYSICAL_VALIDATION") != "1":
        raise SystemExit("opt in required")
    negotiated = sys.argv[1:] == ['--selection-resolver']
    assert negotiated or not sys.argv[1:], 'unknown campaign mode'
    results = []
    for k, kind in enumerate(roles):
        for app in (("forms",) if k<2 else ("forms","ansi","wide")):
            for j in range(5 if k==2 else 4):
                row = trial(app,k,kind,j,negotiated)
                print("PROBE",json.dumps(row), flush=True)
                results.append(row)
    # Refusals are separate safety outcomes, not successful mutations.
    expected = {(kind,app,41700+10*k+j)
                for k,kind in enumerate(roles)
                for app in (("forms",) if k<2 else ("forms","ansi","wide"))
                for j in range(5 if k==2 else 4)}
    received = {(r["kind"],r["app"],r["seed"]) for r in results}
    assert len(expected)==35 and len(results)==len(received) and received==expected
    mutations = [r for r in results if not (r["duplicate"] or (r["kind"]==list(roles)[2] and r["app"]=="ansi" and r["seed"]==41724))]
    refusals = [r for r in results if r not in mutations]
    verified = sum(r["passed"] and r.get("cleanup") and r.get("verified") is True and not r.get("refused",False) for r in mutations)
    denied = sum(r["passed"] and r.get("cleanup") and r.get("refused") is True for r in refusals)
    summary = dict(planned=35, received=len(results), mutation_trials=len(mutations),
                   verified_mutations=verified, refusal_trials=len(refusals), verified_refusals=denied,
                   failed=35-verified-denied, qualification=False)
    print("G2_NEGOTIATED_PROVIDER_RESULT" if negotiated else "G2_PROVIDER_TRANSFER_RESULT",json.dumps(summary),flush=True)
    raise SystemExit(int(summary["failed"]!=0))
