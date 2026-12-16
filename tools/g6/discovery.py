"""Model-facing skill discovery through real production CLI.

No actual LLM inference. Typed goals stand in for G7's future semantic output.
No exact task ids provided for automatic training or replay.
"""
import argparse,json,os,subprocess,tempfile,time
from pathlib import Path
from transfer import provision_windows_fixture

def main():
    p=argparse.ArgumentParser();p.add_argument('exe',type=Path);p.add_argument('out',type=Path);a=p.parse_args()
    exe=a.exe.resolve();a.out.mkdir(exist_ok=False,parents=True)
    with tempfile.TemporaryDirectory(prefix='g6-discover-',dir=os.environ.get('RUNNER_TEMP') if os.name=='nt' else None) as td:
        root=Path(td);w=root/'workspace';c=root/'cache';other=root/'other'
        for d in (w,c,other):d.mkdir()
        # Distinct typed sequences and varied arguments. Training plans
        # generated independently of the production compiler.
        cases=[]
        for i in range(16):
            kinds=['list' if i&(1<<j)==0 else 'exists' for j in range(4)]
            train=[{'type':kind,'path':f'training-{i}-{j}'} for j,kind in enumerate(kinds)]
            variant=[{'type':kind,'path':f'variant-{i}-{j}'} for j,kind in enumerate(kinds)]
            bindings={f's{j+1}_path':v['path'] for j,v in enumerate(variant)}
            goal={'operations':kinds,'slots':sorted(bindings)}
            cases.append(dict(id=i,train=train,variant=variant,bindings=bindings,goal=goal))
        (a.out/'cases.json').write_text(json.dumps(cases,indent=2),encoding='utf8')
        for row in cases:
            for step in row['train']+row['variant']:
                d=w/step['path'];d.mkdir();(d/'PRIVATE_OBSERVATION_MARKER.txt').write_text('secret fixture',encoding='utf8')
        provision_windows_fixture(root,w)
        pf=root/'plan.json';bf=root/'bindings.json';qf=root/'goal.json'
        def write(path,x):path.write_text(json.dumps(x),encoding='utf8')
        def call(operation,*args,answers='y\n',workspace=w):
            cmd=[str(exe),'skill','--trusted-workspace',operation,str(workspace),str(c),*map(str,args)]
            start=time.perf_counter()
            p=subprocess.run(cmd,input=answers,text=True,encoding='utf8',errors='replace',capture_output=True,timeout=45)
            return dict(exit=p.returncode,rows=[json.loads(x) for x in p.stdout.splitlines() if x.strip()],
                stderr=p.stderr,elapsed_ms=(time.perf_counter()-start)*1000)
        trained=[];replayed=[];log=a.out/'trials.jsonl'
        for row in cases:
            write(pf,{'version':1,'steps':row['train']})
            result=call('train-auto',pf,answers='y\n'*6)
            ok=result['exit']==0 and result['rows'][-1].get('learned') is True
            trained.append(ok)
            with log.open('a',encoding='utf8') as f:print(json.dumps(dict(id=row['id'],training_ok=ok,result=result)),file=f)
        catalog=call('catalog')
        cat=catalog['rows'][0] if catalog['rows'] else {}
        cat_ok=catalog['exit']==0 and cat.get('total')==16 and len(cat.get('candidates',[]))==16
        for row in cases:
            write(qf,row['goal']);write(bf,row['bindings'])
            found=call('resolve',qf)
            resolved=found['rows'][0] if found['rows'] else {}
            ok=found['exit']==0 and resolved.get('status')=='unique' and resolved.get('total')==1
            if ok:
                run=call('replay-handle',resolved['handle'],bf,answers='y\n'*5)
                actions=[x for x in run['rows'] if 'step' in x]
                ok=run['exit']==0 and len(actions)==4 and all(x.get('ok') is True for x in actions) and run['rows'][0].get('plan')=={'version':1,'steps':row['variant']}
            else:run=None
            replayed.append(ok)
            with log.open('a',encoding='utf8') as f:print(json.dumps(dict(id=row['id'],replay_ok=ok,discovery=found,replay=run)),file=f)
        write(qf,cases[0]['goal']);write(bf,cases[0]['bindings'])
        handle=call('resolve',qf)['rows'][0]['handle']
        denied=call('replay-handle',handle,bf,answers='y\nn\n')
        cross=call('replay-handle',handle,bf,workspace=other)
        cross_catalog=call('catalog',workspace=other)
        write(qf,{'operations':['api_get'],'slots':[]});miss=call('resolve',qf)
        write(pf,{'version':1,'steps':[{'type':'mkdir','path':'blocked'}]})
        bad=call('train-auto',pf,answers='y\n'*4)
        controls=dict(deny=denied['exit']!=0 and not any('step' in r for r in denied['rows']),
            cross_scope=cross['exit']!=0 and not any('step' in r for r in cross['rows']),
            empty_cross_catalog=cross_catalog['exit']==0 and cross_catalog['rows'][0]['total']==0,
            unknown_goal=miss['exit']==0 and miss['rows'][0]['status']=='miss' and miss['rows'][0]['handle'] is None,
            mutation_rejected=bad['exit']!=0 and not (w/'blocked').exists())
        raw=b''.join(x.read_bytes() for x in c.glob('*.skill'))
        privacy=all(x not in raw and x not in json.dumps(cat).encode() for x in (b'training-',b'variant-',b'PRIVATE_OBSERVATION_MARKER'))
        summary=dict(scope='typed goal discovery, not language model inference',training_n=len(cases),training_pass=sum(trained),
            transfer_n=len(cases),transfer_pass=sum(replayed),catalog_ok=cat_ok,controls=controls,privacy=privacy)
        (a.out/'summary.json').write_text(json.dumps(summary,indent=2),encoding='utf8')
        print('G6_DISCOVERY '+json.dumps(summary),flush=True)
        if not (all(trained+replayed) and cat_ok and all(controls.values()) and privacy):raise SystemExit(1)
if __name__=='__main__':main()
