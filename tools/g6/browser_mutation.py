"""Real browser skill mutation transfer with independent G3 server event oracle.
Reuse existing synthetic G3 apps and real worker, no benchmark rules in runtime.
Training and replay use new server records, changed form values and selectors.
"""
import argparse,json,sys,subprocess,tempfile,time
from pathlib import Path
sys.path.insert(0,str(Path(__file__).resolve().parents[1]))
import g3_workflows as g3
import os

# This harness answers approvals itself. Plain piped input is refused by default.
os.environ.setdefault("OPENDIVE_SUPERVISED_STDIN", "1")

def main():
    p=argparse.ArgumentParser();p.add_argument('exe',type=Path);p.add_argument('out',type=Path);a=p.parse_args()
    exe=a.exe.resolve();a.out.mkdir(exist_ok=False,parents=True)
    g3.SELECTORS='dom'
    outside,g3.outside_url=g3.launch(True);server,origin=g3.launch()
    cases=[]
    # Four goals and six app domains. All are existing G3 synthetic fixtures,
    # not independent external applications. Replay changes text & options.
    for app in g3.APPS:
        for goal in ('edit','toggle','select','configure'):
            ident=app[0]+'-'+goal
            variant=(app[0],app[1]+' variant',app[2]+' changed',app[3]+' revised',app[4]+' revised',app[5]+' alternate')
            cases.append(dict(id=ident,goal=goal,train=list(app),variant=list(variant)))
    (a.out/'cases.json').write_text(json.dumps(cases,indent=2),encoding='utf8')
    def prepare(row,phase,token):
        app=tuple(row[phase])
        with g3.lock:g3.records[token]={'app':app,'events':[],'navigations':0,'state_reads':0}
        steps,expected=g3.build(row['id'],app,row['goal'],token,origin)
        return {'version':1,'steps':steps},expected
    def oracle(token,expected):
        with g3.lock:
            rec=g3.records[token]
            return rec['events']==expected and rec['navigations']==1 and rec['state_reads']==1 and rec.get('context_prior')==['empty']
    # Convert typed plan fields into externally supplied binding slots.
    # This is only fixture input construction, not production semantics.
    def bindings(plan):
        b={}
        for i,s in enumerate(plan['steps'],1):
            key=f's{i}_';kind=s['type']
            if kind in ('navigate','api_get'):b[key+'url']=s['url'][len(origin):]
            if kind=='navigate':b[key+'title']=s['expected_title']
            if kind=='api_get':b[key+'json']=json.dumps(s['expected'],sort_keys=True,separators=(',',':'),ensure_ascii=False)
            if 'id' in s:b[key+'selector']=s['id']
            if 'value' in s:b[key+'value']=s['value']
            if 'verify_id' in s:b[key+'witness']=s['verify_id']
            if kind in ('read','activate'):b[key+'expected']=s['expected']
        return b
    def operations(plan):
        return [s['type'] if s['type'] in ('navigate','read','api_get') else 'browser_'+s['type'] for s in plan['steps']]
    try:
        with tempfile.TemporaryDirectory(prefix='g6-mutation-') as td:
            root=Path(td);w=root/'workspace';c=root/'cache';w.mkdir();c.mkdir()
            pf=root/'plan.json';bf=root/'bindings.json';gf=root/'goal.json'
            def write(p,x):p.write_text(json.dumps(x),encoding='utf8')
            def call(op,*args,answers):
                cmd=[str(exe),'skill','--trusted-local-browser',op,str(w),str(c),*map(str,args)]
                start=time.perf_counter()
                try:
                    r=subprocess.run(cmd,input=answers,text=True,encoding='utf8',errors='replace',capture_output=True,timeout=60)
                    return dict(exit=r.returncode,rows=[json.loads(x) for x in r.stdout.splitlines() if x.strip()],stderr=r.stderr,ms=(time.perf_counter()-start)*1000)
                except Exception as e:return dict(exit=-1,rows=[],stderr=repr(e),ms=(time.perf_counter()-start)*1000)
            outcomes=[]
            for row in cases:
                tid='train-'+row['id'];vid='variant-'+row['id']
                train,expected=prepare(row,'train',tid)
                new,expected_new=prepare(row,'variant',vid)
                write(pf,train)
                tr=call('train-auto',pf,origin,sys.executable,answers='y\n'*(2+len(train['steps'])))
                train_ok=tr['exit']==0 and oracle(tid,expected)
                b=bindings(new);write(bf,b);write(gf,{'operations':operations(new),'slots':sorted(b)})
                found=call('resolve',gf,origin,answers='y\n')
                desc=found['rows'][0] if found['rows'] else {}
                re=None;ok=False
                if desc.get('status')=='unique':
                    re=call('replay-handle',desc['handle'],bf,origin,sys.executable,answers='y\n'*(1+len(new['steps'])))
                    ok=re['exit']==0 and oracle(vid,expected_new) and re['rows'][0].get('plan')==new
                result=dict(id=row['id'],training_ok=train_ok,replay_ok=ok,train=tr,resolve=found,replay=re)
                outcomes.append(result)
                with (a.out/'trials.jsonl').open('a',encoding='utf8') as f:print(json.dumps(result),file=f)
                print('G6_BROWSER_MUTATION_TRIAL '+json.dumps(dict(id=row['id'],training_ok=train_ok,replay_ok=ok,training_error=tr['stderr'][-300:] if not train_ok else None,replay_error=re['stderr'][-300:] if re and not ok else None)),flush=True)
            # Deny before navigation. Password input must be refused at runtime.
            row=cases[0];bad_plan,_=prepare(row,'variant','denial')
            b=bindings(bad_plan);write(bf,b);write(gf,{'operations':operations(bad_plan),'slots':sorted(b)})
            found=call('resolve',gf,origin,answers='y\n');handle=found['rows'][0].get('handle') if found['rows'] else None
            controls={}
            if handle:
                deny=call('replay-handle',handle,bf,origin,sys.executable,answers='y\nn\n')
                controls['denied_no_navigation']=deny['exit']!=0 and g3.records['denial']['navigations']==0
                for i,step in enumerate(bad_plan['steps'],1):
                    if step['type']=='fill':b[f's{i}_selector']='dom_id:password'
                write(bf,b)
                denied=call('replay-handle',handle,bf,origin,sys.executable,answers='y\n'*(1+len(bad_plan['steps'])))
                controls['password_rejected']=denied['exit']!=0 and not g3.records['denial']['events']
            else:controls={'denied_no_navigation':False,'password_rejected':False}
            raw=b''.join(x.read_bytes() for x in c.glob('*.skill'))
            privacy=all(x not in raw for x in (b'127.0.0.1',b'/app/',b'/state?',b'PRIVATE_FIXTURE',b'dom_id:summary',b' revised',b' alternate'))
            summary=dict(scope='existing synthetic G3 application goals with changed inputs; actual server oracle',training_n=len(cases),
                training_pass=sum(x['training_ok'] for x in outcomes),transfer_n=len(cases),transfer_pass=sum(x['replay_ok'] for x in outcomes),
                controls=controls,privacy=privacy,outside_requests=len(g3.outside_requests),records=len(list(c.glob('*.skill'))))
            (a.out/'summary.json').write_text(json.dumps(summary,indent=2),encoding='utf8')
            print('G6_BROWSER_MUTATION '+json.dumps(summary),flush=True)
            if not all(x['training_ok'] and x['replay_ok'] for x in outcomes) or not all(controls.values()) or not privacy or g3.outside_requests:raise SystemExit(1)
    finally:
        server.shutdown();server.server_close();outside.shutdown();outside.server_close()
if __name__=='__main__':main()
