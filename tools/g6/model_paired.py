"""Opt-in paid paired natural-language G6 evaluation. Synthetic root only.
Same provider, prompt and inventory for cold and learned arms.
No retry, no credential output, no automatic dispatch by CI.
"""
import argparse,json,os,subprocess,tempfile,time,statistics,hashlib
from pathlib import Path

# This harness answers approvals itself. Plain piped input is refused by default.
os.environ.setdefault("OPENDIVE_SUPERVISED_STDIN", "1")
def main():
    p=argparse.ArgumentParser();p.add_argument('exe',type=Path);p.add_argument('out',type=Path);a=p.parse_args()
    if os.environ.get('OPENDIVE_EVAL_PAID')!='1' or not os.environ.get('OPENDIVE_API_KEY') or not os.environ.get('OPENDIVE_MODEL'):
        raise SystemExit('explicit paid authorization and configured provider required')
    exe=a.exe.resolve();a.out.mkdir(exist_ok=False,parents=True)
    cases=[]
    # Natural requests intentionally varied and bounded. These are authored
    # development fixtures, not independently sealed holdout tasks.
    for domain in ('orchard','museum','shipping','library','studio','weather','clinic','workshop'):
        cases.extend([
            {'intent':f'Could you enumerate what is in {domain}-records and confirm that {domain}-index.txt is here?',
             'steps':[{'type':'list','path':domain+'-records'},{'type':'exists','path':domain+'-index.txt'}]},
            {'intent':f'First verify that {domain}-index.txt exists, then display the items inside {domain}-records.',
             'steps':[{'type':'exists','path':domain+'-index.txt'},{'type':'list','path':domain+'-records'}]},
        ])
    (a.out/'cases.json').write_text(json.dumps(cases,indent=2))
    with tempfile.TemporaryDirectory(prefix='g6-model-') as td:
        root=Path(td);w=root/'workspace';c=root/'cache';w.mkdir();c.mkdir()
        for case in cases:
            for s in case['steps']:
                f=w/s['path']
                if s['type']=='list':f.mkdir(exist_ok=True);(f/'fixture.txt').write_text('synthetic')
                else:f.touch()
        (w/'training-folder').mkdir();(w/'training-index.txt').touch()
        plan=root/'plan.json';req=root/'request.json'
        base=[str(exe),'skill','--trusted-workspace']
        def invoke(args,answers):
            t=time.perf_counter()
            try:
                r=subprocess.run(base+args,input=answers,capture_output=True,text=True,encoding='utf8',errors='replace',timeout=60)
                return dict(exit=r.returncode,rows=[json.loads(x) for x in r.stdout.splitlines() if x.strip()],ms=(time.perf_counter()-t)*1000)
            except Exception as e:return dict(exit=-1,rows=[],ms=(time.perf_counter()-t)*1000,error=type(e).__name__)
        for steps in ([{'type':'list','path':'training-folder'},{'type':'exists','path':'training-index.txt'}],
                      [{'type':'exists','path':'training-index.txt'},{'type':'list','path':'training-folder'}]):
            plan.write_text(json.dumps({'version':1,'steps':steps}))
            t=invoke(['train-auto',str(w),str(c),str(plan)],'y\n'*4)
            if t['exit']!=0:raise RuntimeError('training failed')
        results=[]
        for i,case in enumerate(cases):
            record={'i':i}
            for mode in (('cold','learned') if i%2==0 else ('learned','cold')):
                req.write_text(json.dumps({'kind':'natural','intent':case['intent'],'use_skills':mode=='learned','learn':False}))
                # Synthetic benchmark only: approve cache, inventory, exact
                # payload, and bounded read-only proposals. Real CLI validates
                # action types/paths; independent oracle checks exact steps.
                r=invoke(['agent',str(w),str(c),str(req),'--cloud'],'y\n'*5)
                rows=r['rows'];attempts=sum(x.get('event')=='model_call_attempt' for x in rows)
                expected={'version':1,'steps':case['steps']}
                selected=[x for x in rows if 'plan' in x]
                verified=r['exit']==0 and len(selected)==1 and selected[0]['plan']==expected and rows[-1].get('verified') is True
                # Model action proposals are not accepted merely because exit=0.
                record[mode]=dict(verified=verified,attempts=attempts,ms=r['ms'],source=selected[0].get('source') if selected else None,rows=rows,exit=r['exit'])
            results.append(record)
            with (a.out/'trials.jsonl').open('a') as f:print(json.dumps(record),file=f)
        both=[r for r in results if r['cold']['verified'] and r['learned']['verified']]
        cold_calls=sum(r['cold']['attempts'] for r in results);warm_calls=sum(r['learned']['attempts'] for r in results)
        summary=dict(scope='authored synthetic natural-language development pairs; failures retained',
            model=os.environ['OPENDIVE_MODEL'],pairs=len(results),cold_pass=sum(r['cold']['verified'] for r in results),
            learned_pass=sum(r['learned']['verified'] for r in results),both_verified=len(both),
            actual_reuse=sum(r['learned']['source']=='model_reuse' for r in results),
            cold_attempts=cold_calls,learned_attempts=warm_calls,
            attempted_calls_reduction_pct=100*(1-warm_calls/cold_calls) if cold_calls else None,
            success_pair_latency_ratio_median=statistics.median(r['cold']['ms']/r['learned']['ms'] for r in both) if both else None,
            qualification=False)
        (a.out/'summary.json').write_text(json.dumps(summary,indent=2))
        print('G6_MODEL_PAIRED '+json.dumps(summary),flush=True)
        if len(both)!=len(cases):raise SystemExit(1)
if __name__=='__main__':main()
