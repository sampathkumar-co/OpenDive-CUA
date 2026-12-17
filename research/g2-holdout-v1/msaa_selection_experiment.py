"""Experimental legacy selection on owned disposable fixtures, NOT production.

The native MSAA snapshot supplies parent-local child identity independently of
UIA. Never accept a missing/ambiguous identity or retry an uncertain mutation.
"""
import json
import os
import random
import re
import subprocess
import sys
import tempfile
import time
from pathlib import Path

from oracle import U, CreateObject
from provider_transfer import native_controls, state
from owned import OwnedTree, candidates
from replay_session import eligible

def snapshot(root, parent, role):
    r = subprocess.run([str(Path("MsaaProbe.exe").resolve()), str(root["handle"]),
                        str(parent), str(root["pid"])], capture_output=True,
                       text=True, timeout=8)
    assert r.returncode == 0, ("native snapshot unavailable", r.returncode, r.stdout[-300:])
    lines = r.stdout.splitlines()
    header = re.fullmatch(r"MSAA_PARENT (\d+) .+ count=(\d+)", lines[0])
    assert header and int(header[1]) == parent
    items = []
    seen = 0
    expected_role = {50019:37,50007:34}[role]
    for line in lines[1:]:
        m = re.fullmatch(r"MSAA_CHILD (\d+) variant=(\d+) child_id=(\d+) role=(\d+) state=(\d+) name=(.*)",line)
        assert m, ("invalid native child",line)
        i, variant, child, role, flags = map(int, m.groups()[:5])
        assert i==seen, "incomplete enumeration"
        seen+=1
        # Page-content objects may appear beside tab selectors and change
        # when a tab is selected. They are not candidates for this operation.
        # Never silently drop an object of the requested selectable role.
        if role!=expected_role:
            continue
        assert variant==3 and child>0, "selectable child lacks simple identity"
        items.append((child,role,flags,m[6]))
    assert seen==int(header[2]) and items and len({x[0] for x in items})==len(items)
    return items

def resolve(ui, root, parent, role, label, native):
    expected_role = {50019:37,50007:34}[role]
    matches = [x for x in native if x[1]==expected_role and x[3]==label]
    if len(matches)!=1:
        return None
    child,_,flags,_ = matches[0]
    assert flags & 0x200000 and not flags & (1|2|0x8000|0x10000), "not a visible selectable unselected child"
    root_el=ui.ElementFromHandle(root["handle"])
    assert root_el.CurrentProcessId==root["pid"] and root_el.CurrentNativeWindowHandle==root["handle"]
    nodes=root_el.FindAll(U.TreeScope_Descendants,ui.CreatePropertyCondition(U.UIA_NamePropertyId,label))
    assert nodes.Length<=64
    found=[]
    for i in range(nodes.Length):
        el=nodes.GetElement(i)
        if el.CurrentControlType!=role or el.CurrentName!=label:
            continue
        assert el.CurrentProcessId==root["pid"] and el.CurrentIsEnabled and not el.CurrentIsOffscreen and not el.CurrentIsPassword
        par=ui.ControlViewWalker.GetParentElement(el)
        assert par.CurrentProcessId==root["pid"] and par.CurrentNativeWindowHandle==parent
        fresh_parent=ui.ElementFromHandle(parent)
        assert ui.CompareElements(par,fresh_parent)
        legacy=el.GetCurrentPattern(U.UIA_LegacyIAccessiblePatternId).QueryInterface(U.IUIAutomationLegacyIAccessiblePattern)
        assert legacy.CurrentChildId==child and legacy.CurrentRole==expected_role and legacy.CurrentName==label
        assert legacy.CurrentState & 0x200000 and not legacy.CurrentState & (1|2|0x8000|0x10000)
        found.append(legacy)
    assert len(found)==1, "UIA legacy identity not unique"
    return child,found[0]

def trial(k,j):
    rng=random.Random(42900+10*k+j)
    label="K"+str(rng.getrandbits(44));other=label+"X";title=label+"Window"
    duplicate=j==3;stale=j==4;slot=j%2
    mutation={5:"reorder",6:"replace"}.get(j)
    labels=[label,label if duplicate else other]
    if slot: labels.reverse()
    row=dict(kind=k,seed=42900+10*k+j,expected_refusal=duplicate or stale or mutation is not None,passed=False)
    tree=None;temp=None
    try:
        args=[title,str(k),*labels,"15","173","forms"]
        if mutation:
            temp=tempfile.TemporaryDirectory(prefix="od-msaa-mutation-")
            trigger=Path(temp.name)/"request"
            args.extend([str(trigger),mutation])
        tree=OwnedTree(str(Path("ProviderProbe.exe").resolve()),args)
        deadline=time.monotonic()+5
        while time.monotonic()<deadline:
            roots=candidates(tree,eligible)
            if len(roots)==1:
                root=roots[0]
                try:
                    handles=native_controls(tree,root,k,"forms")
                    break
                except AssertionError:pass
            time.sleep(.1)
        else:raise RuntimeError("fixture unavailable")
        assert root["name"]==title and len(handles)==1
        parent=handles[0]
        assert state(tree,root,k,"forms")==[0]
        ui=CreateObject(U.CUIAutomation,interface=U.IUIAutomation)
        role=50019 if k==0 else 50007
        first=snapshot(root,parent,role)
        result=resolve(ui,root,parent,role,label,first)
        if duplicate:
            assert result is None and sum(x[3]==label for x in first)==2
            assert state(tree,root,k,"forms")==[0]
            row.update(passed=True,refused=True)
            return row
        assert result is not None
        child,_=result
        # A mismatched approved child ID is a synthetic stale-token denial,
        # not a claim of having physically reordered the fixture.
        approved_child=child+1 if stale else child
        if mutation:
            trigger.write_text("mutate",encoding="ascii")
            deadline=time.monotonic()+5
            ack=Path(str(trigger)+".ack")
            while not ack.exists() and time.monotonic()<deadline:
                time.sleep(.025)
            assert ack.exists() and ack.read_text()=="done", "fixture mutation not acknowledged"
            assert tree.owns(root["pid"]) and candidates(tree,eligible)==roots
            live,=native_controls(tree,root,k,"forms")
            second=snapshot(root,live,role)
            if mutation=="replace":
                assert live!=parent, "replacement failed to change parent handle"
            else:
                assert live==parent and second!=first, "reorder failed to change child inventory"
                moved=resolve(ui,root,live,role,label,second)
                assert moved is not None and moved[0]!=approved_child, "reorder did not change approved child ID"
            # The changed parent/inventory cannot use the old approval.
            assert live!=parent or second!=first
            assert state(tree,root,k,"forms")==[0], "unexpected selection after fixture mutation"
            row.update(passed=True,refused=True,fixture_mutation=mutation)
            return row
        second=snapshot(root,parent,role)
        current=resolve(ui,root,parent,role,label,second)
        assert current is not None and tree.owns(root["pid"]) and candidates(tree,eligible)==roots
        if second!=first or current[0]!=approved_child:
            assert stale and state(tree,root,k,"forms")==[0]
            row.update(passed=True,refused=True)
            return row
        assert not stale
        start=time.perf_counter_ns()
        current[1].Select(2) # SELFLAG_TAKESELECTION, one explicit selection
        row["dispatch_us"]=(time.perf_counter_ns()-start)//1000
        deadline=time.monotonic()+1
        while state(tree,root,k,"forms")!=[slot+1] and time.monotonic()<deadline:
            time.sleep(.01)
        assert state(tree,root,k,"forms")==[slot+1], "independent native selection mismatch"
        after=snapshot(root,parent,role)
        assert [(x[0],x[1],x[3]) for x in after]==[(x[0],x[1],x[3]) for x in first]
        assert [x[0] for x in after if x[2]&2]==[approved_child]
        row.update(passed=True,verified=True)
    except Exception as err:
        row["error"]=repr(err)[:350]
    finally:
        try:row["cleanup"]=tree is not None and tree.close()
        except Exception as err:row.update(cleanup=False,cleanup_error=repr(err)[:160])
        if temp is not None:
            try:temp.cleanup()
            except Exception as err:row.update(cleanup=False,cleanup_error=repr(err)[:160])
        if not row["cleanup"]:row["passed"]=False
    return row

if __name__=="__main__":
    if not __debug__ or os.environ.get("GITHUB_ACTIONS")!="true" or os.environ.get("OPENDIVE_PHYSICAL_VALIDATION")!="1":
        raise SystemExit("explicit hosted disposable fixture opt-in required")
    if len(sys.argv)==3:
        print(json.dumps(trial(int(sys.argv[1]),int(sys.argv[2]))),flush=True)
    else:
        rows=[]
        for k in (0,1):
            for j in range(7):
                try:
                    r=subprocess.run([sys.executable,__file__,str(k),str(j)],capture_output=True,text=True,timeout=35)
                    assert r.returncode==0,r.stderr[-500:]
                    row=json.loads(r.stdout.splitlines()[-1])
                except Exception as err:
                    row=dict(kind=k,seed=42900+10*k+j,expected_refusal=j>=3,passed=False,error=repr(err)[:350])
                print("MSAA_TRIAL",json.dumps(row),flush=True)
                rows.append(row)
        mutations=sum(r.get("passed") and r.get("verified",False) and not r["expected_refusal"] for r in rows)
        refusals=sum(r.get("passed") and r.get("refused",False) and r["expected_refusal"] for r in rows)
        print("MSAA_EXPERIMENT_RESULT",json.dumps(dict(planned=14,verified_mutations=mutations,mutation_trials=6,verified_refusals=refusals,refusal_trials=8,qualification=False)),flush=True)
        raise SystemExit(int(mutations!=6 or refusals!=8))
