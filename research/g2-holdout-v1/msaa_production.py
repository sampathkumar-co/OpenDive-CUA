"""Production broker path on the same predeclared disposable legacy fixtures."""
import json,os,random,time,tempfile
from pathlib import Path
from owned import OwnedTree,candidates
from replay_session import Session,eligible
from provider_transfer import state,native_controls
from msaa_selection_experiment import snapshot

def trial(k,j):
    rng=random.Random(43900+10*k+j);label="K"+str(rng.getrandbits(44));title=label+"Window"
    duplicate=j==3;stale=j==4;slot=j%2
    mutation={5:'reorder',6:'replace'}.get(j)
    decline=j==7;stale_process=j==8
    labels=[label,label if duplicate else label+"X"]
    if slot:labels.reverse()
    row=dict(kind=k,seed=43900+10*k+j,expected_refusal=j>=3,passed=False)
    tree=None;temp=None
    try:
        args=[title,str(k),*labels,"15","173","forms"]
        if mutation:
            temp=tempfile.TemporaryDirectory(prefix="od-msaa-production-")
            trigger=Path(temp.name)/"request"
            args.extend([str(trigger),mutation])
        tree=OwnedTree(str(Path("ProviderProbe.exe").resolve()),args)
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
            parent,=native_controls(tree,root,k,"forms")
            role=50019 if k==0 else 50007
            before=snapshot(root,parent,role)
            assert target["parent"]==parent and target["role"]==role
            assert [(x["id"],x["name"]) for x in target["inventory"]]==[(x[0],x[3]) for x in before]
            assert [x[0] for x in before if x[3]==label]==[target["child_id"]]
            if mutation:
                trigger.write_text("mutate",encoding="ascii")
                deadline=time.monotonic()+5
                ack=Path(str(trigger)+".ack")
                while not ack.exists() and time.monotonic()<deadline:time.sleep(.025)
                assert ack.exists() and ack.read_text()=="done","fixture mutation not acknowledged"
                assert tree.owns(root["pid"]) and candidates(tree,eligible)==roots
                current,=native_controls(tree,root,k,"forms")
                changed=snapshot(root,current,role)
                if mutation=="replace":assert current!=parent
                else:
                    assert current==parent and changed!=before
                    assert [x[0] for x in changed if x[3]==label]!=[target["child_id"]]
                assert state(tree,root,k,"forms")==[0]
                row["fixture_mutation"]=mutation
            if decline:
                # Exact broker action is displayed, but authorization is refused.
                action=dict(type="desktop_legacy_select",target=target)
                session.p.stdin.write(json.dumps(action)+"\n");session.p.stdin.flush()
                prompt=session.read()
                assert prompt["approval_required"] and prompt["action"]==action
                session.p.stdin.write("n\n");session.p.stdin.flush()
                code=session.p.wait(timeout=10)
                assert code!=0 and state(tree,root,k,"forms")==[0]
                assert snapshot(root,parent,role)==before
                row.update(passed=True,refused=True,consent_declined=True)
                return row
            if stale_process:
                target["process_created"]^=1
                assert target["process_created"]>0
            if stale:
                # Change valid parent runtime, not child schema validity.
                target["parent_runtime"][-1]^=1
            try:reply=session.act(dict(type="desktop_legacy_select",target=target))
            except RuntimeError as err:
                expected=("stale legacy process" if stale_process else "legacy stale approval")
                if (stale or stale_process or mutation) and expected in str(err):
                    assert state(tree,root,k,"forms")==[0]
                    live,=native_controls(tree,root,k,"forms")
                    assert snapshot(root,live,role)==(changed if mutation else before)
                    row.update(passed=True,refused=True)
                    return row
                raise
            assert j<3 and reply["verified"] and state(tree,root,k,"forms")==[slot+1]
            after=snapshot(root,parent,role)
            assert [(x[0],x[1],x[3]) for x in after]==[(x[0],x[1],x[3]) for x in before]
            assert [x[0] for x in after if x[2]&2]==[target["child_id"]]
            row.update(passed=True,verified=True,dispatch_us=reply["dispatch_us"])
    except Exception as err:row["error"]=repr(err)[:350]
    finally:
        try:row["cleanup"]=tree is not None and tree.close()
        except Exception as err:row.update(cleanup=False,cleanup_error=repr(err)[:160])
        if temp is not None:
            try:temp.cleanup()
            except Exception as err:row.update(cleanup=False,cleanup_error=repr(err)[:160])
        if not row["cleanup"]:row["passed"]=False
    return row

if __name__=="__main__":
    if not __debug__ or os.environ.get("GITHUB_ACTIONS")!="true" or os.environ.get("OPENDIVE_PHYSICAL_VALIDATION")!="1":raise SystemExit("disposable hosted fixture required")
    rows=[]
    for k in (0,1):
        for j in range(9):
            row=trial(k,j);print("MSAA_PRODUCTION_TRIAL",json.dumps(row),flush=True);rows.append(row)
    verified=sum(r["passed"] and r.get("verified",False) and not r["expected_refusal"] for r in rows)
    refused=sum(r["passed"] and r.get("refused",False) and r["expected_refusal"] for r in rows)
    print("MSAA_PRODUCTION_RESULT",json.dumps(dict(planned=18,mutation_trials=6,refusal_trials=12,verified_mutations=verified,verified_refusals=refused,qualification=False)),flush=True)
    raise SystemExit(int(verified!=6 or refused!=12))
