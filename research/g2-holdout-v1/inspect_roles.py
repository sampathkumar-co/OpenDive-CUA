"""Read-only role and label diagnostics for owned, failed benchmark applications.
Never exports observed names or values. No scoring or UI actions.
"""
import os,json,pathlib,sys,subprocess,time,hashlib,re,collections
from owned import OwnedTree,candidates
from oracle import U,CreateObject

def normalized(s):
    return " ".join(re.findall(r"\w+",s.casefold().replace("&","")))

def examine(tree,w,app):
    ui=CreateObject(U.CUIAutomation,interface=U.IUIAutomation)
    root=ui.ElementFromHandle(w['handle'])
    assert root.CurrentProcessId==w['pid'] and tree.owns(w["pid"])
    nodes=root.FindAll(U.TreeScope_Descendants,ui.CreatePropertyCondition(U.UIA_ProcessIdPropertyId,w["pid"]))
    counts=collections.Counter()
    result={g['id']:dict(exact=0,normalized=0,other=[],hidden=0,role=0,partial=0) for g in app['goals']}
    lost=0
    for i in range(min(nodes.Length,512)):
        try:
            n=nodes.GetElement(i)
            if n.CurrentProcessId!=w["pid"] or n.CurrentIsPassword:continue
            role=n.CurrentControlType
            shown=n.CurrentIsEnabled and not n.CurrentIsOffscreen
            if shown:counts[role]+=1
            label=n.CurrentName or ""
            for g in app["goals"]:
                r=result[g["id"]]
                if role==g["role"] and shown:r['role']+=1
                if 'name' not in g:continue
                name=g['name']
                if label==name:
                    if role!=g["role"]:r['other'].append(role)
                    elif shown:r['exact']+=1
                    else:r['hidden']+=1
                elif shown and role==g["role"]:
                    if normalized(label)==normalized(name):r['normalized']+=1
                    elif normalized(name) in normalized(label):r['partial']+=1
        except Exception:lost+=1
    return dict(total=nodes.Length,limited=nodes.Length>512,lost=lost,roles=counts,goals=result,
                descendant=w["pid"]!=tree.pid)

if __name__=="__main__":
    if not __debug__ or os.environ.get("OPENDIVE_PHYSICAL_VALIDATION")!="1":raise SystemExit(2)
    manifest=pathlib.Path(__file__).with_name('manifest.json').read_text(encoding='utf8')
    assert hashlib.sha256(manifest.encode()).hexdigest()=="ea377905fc5ad36df468525112f2b1c7c5c0ae44b3f7c13c2f245f9fb0a1f88e"
    app=next(a for a in json.loads(manifest)['apps'] if a['id']==sys.argv[1])
    args=[os.path.expandvars(x) for x in app["args"]]
    assert all("{fixture}" not in a for a in args)
    tree=OwnedTree(os.path.expandvars(app['exe']),args)
    try:
        time.sleep(4)
        roots=candidates(tree,lambda w:True)
        for w in roots:
            assert tree.owns(w['pid'])
            print(json.dumps(dict(app=app['id'],**examine(tree,w,app))),flush=True)
    finally:
        assert tree.close()
