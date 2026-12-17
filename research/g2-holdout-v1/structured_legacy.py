"""End-to-end structured goal selection in owned WinForms controls."""
import json,os,random,tempfile,time
from pathlib import Path
from owned import OwnedTree,candidates
from replay_session import Session,eligible
from structured_selection import process_created,select_goal
from provider_transfer import state,native_controls
from msaa_selection_experiment import snapshot

def trial(k,j):
    rng=random.Random(45100+10*k+j)
    label="K"+str(rng.getrandbits(44));title=label+"Window";role=50019 if k==0 else 50007
    labels=[label,label if j==3 else label+"X"]
    slot=j%2
    if slot:labels.reverse()
    row=dict(kind=k,seed=45100+10*k+j,expected_refusal=j>=3,passed=False)
    tree=None;temp=None
    mutation={5:"reorder",6:"replace"}.get(j)
    try:
        args=[title,str(k),*labels,str(rng.randint(5,45)),str(rng.randint(100,9000)),"forms"]
        if mutation:
            temp=tempfile.TemporaryDirectory(prefix="od-structured-selection-")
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
        parent,=native_controls(tree,root,k,"forms")
        before=snapshot(root,parent,role)
        matches=[x[0] for x in before if x[3]==label]
        assert len(matches)==(2 if j==3 else 1)
        live=parent;inventory=before
        def check_target(t):
            assert t["parent"]==parent and t["child_id"]==matches[0]
            assert [(x["id"],x["name"]) for x in t["inventory"]]==[(x[0],x[3]) for x in before]
        def before_write():
            nonlocal live,inventory
            assert tree.owns(root["pid"]) and candidates(tree,eligible)==roots
            assert state(tree,root,k,"forms")==[0] and snapshot(root,parent,role)==before
            if mutation:
                trigger.write_text("mutate",encoding="ascii")
                deadline=time.monotonic()+5
                ack=Path(str(trigger)+".ack")
                while not ack.exists() and time.monotonic()<deadline:time.sleep(.025)
                assert ack.exists() and ack.read_text()=="done"
                live,=native_controls(tree,root,k,"forms")
                inventory=snapshot(root,live,role)
                if mutation=="replace":assert live!=parent
                else:
                    assert live==parent and inventory!=before
                    assert [x[0] for x in inventory if x[3]==label]!=matches
                assert state(tree,root,k,"forms")==[0]
        created=process_created(tree,root["pid"])
        if j==4:created^=1
        error={3:"selection target absent or ambiguous",4:"stale selection scope process",5:"legacy stale approval",6:"legacy stale approval"}.get(j)
        with Session(str(Path("target/release/opendive.exe").resolve()),goals=True) as session:
            result=select_goal(session,root,created,role,label,"desktop_legacy_select",check_target,before_write,error,j==7)
            if j>=3:
                assert result["refused"] and state(tree,root,k,"forms")==[0]
                assert snapshot(root,live,role)==inventory
            else:
                assert result["verified"] and state(tree,root,k,"forms")==[slot+1]
                after=snapshot(root,parent,role)
                assert [(x[0],x[1],x[3]) for x in after]==[(x[0],x[1],x[3]) for x in before]
                assert [x[0] for x in after if x[2]&2]==matches
            row.update(result,passed=True)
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
        for j in range(8):
            row=trial(k,j);print("G2_STRUCTURED_LEGACY_TRIAL",json.dumps(row),flush=True);rows.append(row)
    verified=sum(r["passed"] and r.get("verified",False) and not r["expected_refusal"] for r in rows)
    refused=sum(r["passed"] and r.get("refused",False) and r["expected_refusal"] for r in rows)
    print("G2_STRUCTURED_LEGACY_RESULT",json.dumps(dict(planned=16,received=len(rows),mutation_trials=6,refusal_trials=10,verified_mutations=verified,verified_refusals=refused,qualification=False)),flush=True)
    raise SystemExit(int(len(rows)!=16 or verified!=6 or refused!=10))
