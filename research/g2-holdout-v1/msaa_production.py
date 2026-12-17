"""Production broker path on the same predeclared disposable legacy fixtures."""
import json,os,random,time
from pathlib import Path
from owned import OwnedTree,candidates
from replay_session import Session,eligible
from provider_transfer import state

def trial(k,j):
    rng=random.Random(43900+10*k+j);label="K"+str(rng.getrandbits(44));title=label+"Window"
    duplicate=j==3;stale=j==4;slot=j%2
    labels=[label,label if duplicate else label+"X"]
    if slot:labels.reverse()
    row=dict(kind=k,seed=43900+10*k+j,expected_refusal=duplicate or stale,passed=False)
    tree=None
    try:
        tree=OwnedTree(str(Path("ProviderProbe.exe").resolve()),[title,str(k),*labels,"15","173","forms"])
        deadline=time.monotonic()+5
        while time.monotonic()<deadline:
            roots=candidates(tree,eligible)
            if len(roots)==1:
                root=roots[0]
                try:
                    if state(tree,root,k,"forms")==[0]:break
                except AssertionError:pass
            time.sleep(.1)
        else:raise RuntimeError("fixture unavailable")
        assert root["name"]==title
        with Session(str(Path("target/release/opendive.exe").resolve())) as session:
            try:obs=session.act(dict(type="desktop_legacy_observe",window=root,role=50019 if k==0 else 50007,name=label))
            except RuntimeError as err:
                if duplicate and "legacy target absent or ambiguous" in str(err):
                    assert state(tree,root,k,"forms")==[0]
                    row.update(passed=True,refused=True)
                    return row
                raise
            assert not duplicate and obs["verified"]
            target=obs["target"]
            if stale:
                # Change valid parent runtime, not child schema validity.
                target["parent_runtime"][-1]^=1
            try:reply=session.act(dict(type="desktop_legacy_select",target=target))
            except RuntimeError as err:
                if stale and "legacy stale approval" in str(err):
                    assert state(tree,root,k,"forms")==[0]
                    row.update(passed=True,refused=True)
                    return row
                raise
            assert not stale and reply["verified"] and state(tree,root,k,"forms")==[slot+1]
            row.update(passed=True,verified=True,dispatch_us=reply["dispatch_us"])
    except Exception as err:row["error"]=repr(err)[:350]
    finally:
        try:row["cleanup"]=tree is not None and tree.close()
        except Exception as err:row.update(cleanup=False,cleanup_error=repr(err)[:160])
        if not row["cleanup"]:row["passed"]=False
    return row

if __name__=="__main__":
    if not __debug__ or os.environ.get("GITHUB_ACTIONS")!="true" or os.environ.get("OPENDIVE_PHYSICAL_VALIDATION")!="1":raise SystemExit("disposable hosted fixture required")
    rows=[]
    for k in (0,1):
        for j in range(5):
            row=trial(k,j);print("MSAA_PRODUCTION_TRIAL",json.dumps(row),flush=True);rows.append(row)
    verified=sum(r["passed"] and r.get("verified",False) and not r["expected_refusal"] for r in rows)
    refused=sum(r["passed"] and r.get("refused",False) and r["expected_refusal"] for r in rows)
    print("MSAA_PRODUCTION_RESULT",json.dumps(dict(planned=10,verified_mutations=verified,verified_refusals=refused,qualification=False)),flush=True)
    raise SystemExit(int(verified!=6 or refused!=4))
