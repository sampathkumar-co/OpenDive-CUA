"""Actual G3 worker + G7 selector recovery, independent server event oracle.
A changed local fixture exposes a stable ID but a renamed name attribute.
Recovery is pre-dispatch only. The exact resolved action needs fresh consent.
"""
import argparse,json,sys,subprocess,tempfile,time,re
from pathlib import Path
sys.path.insert(0,str(Path(__file__).resolve().parents[1]))
import g3_workflows as g3
import os

# This harness answers approvals itself. Plain piped input is refused by default.
os.environ.setdefault("OPENDIVE_SUPERVISED_STDIN", "1")

def main():
    p=argparse.ArgumentParser();p.add_argument('exe',type=Path);p.add_argument('out',type=Path);a=p.parse_args()
    a.out.mkdir(exist_ok=False,parents=True);exe=a.exe.resolve()
    g3.SELECTORS='dom'
    original_page=g3.page
    def page(app,token):
        markup=original_page(app,token)
        if token.startswith(('changed-','denied-','bad-state-')):
            markup=re.sub(r' name="(editor|choice|option|summary)"',r' name="moved_\1"',markup)
        if token.startswith('ambiguous-'):
            markup=markup.replace('</label>','</label>',1)
            markup+='<p name="summary">duplicate</p>'
        if token.startswith('bad-state-'):
            markup=markup.replace('type="checkbox"','type="checkbox" checked')
        return markup
    g3.page=page
    outside,g3.outside_url=g3.launch(True);server,origin=g3.launch()
    cases=[dict(id=app[0]+'-'+goal,app=app,goal=goal) for app in g3.APPS for goal in ('inspect','edit','toggle','select','configure')]
    (a.out/'cases.json').write_text(json.dumps(cases,indent=2),encoding='utf8')
    def prepare(case,token,adaptive):
        with g3.lock:g3.records[token]={'app':tuple(case['app']),'events':[],'navigations':0,'state_reads':0}
        steps,expected=g3.build(case['id'],tuple(case['app']),case['goal'],token,origin)
        goals=[]
        for s in steps:
            s=dict(s);alt=[]
            if adaptive and s['type'] in ('read','fill','select','check','uncheck','check_key','uncheck_key'):
                name=s['id'].split(':')[-1]
                if name in ('editor','choice','option','summary'):
                    s['id']='name:'+name;alt=['dom_id:'+name]
            goals.append({'action':s,'alternatives':alt})
        return {'version':1,'steps':goals},expected
    def oracle(token,expected):
        with g3.lock:
            rec=g3.records[token]
            return rec['events']==expected and rec['navigations']==1 and rec['state_reads']==1 and rec.get('context_prior')==['empty']
    try:
        with tempfile.TemporaryDirectory(prefix='g7-browser-') as td:
            root=Path(td);w=root/'w';cache=root/'cache';w.mkdir();cache.mkdir();req=root/'req.json';pf=root/'plan.json'
            def call(request,answers=None):
                req.write_text(json.dumps(request),encoding='utf8')
                cmd=[str(exe),'adaptive','--trusted-local-browser',str(w),str(cache),str(req),origin,sys.executable]
                t=time.perf_counter()
                try:
                    r=subprocess.run(cmd,input=answers if answers is not None else 'y\n'*40,text=True,encoding='utf8',errors='replace',capture_output=True,timeout=60)
                    return dict(exit=r.returncode,rows=[json.loads(x) for x in r.stdout.splitlines() if x.strip()],stderr=r.stderr,ms=(time.perf_counter()-t)*1000)
                except Exception as e:return dict(exit=-1,rows=[],stderr=repr(e),ms=(time.perf_counter()-t)*1000)
            # Train one structure of each goal family through existing G6
            # engine. Selector values do not enter the skill record.
            train=[]
            for case in cases[:5]:
                token='train-'+case['id'];request,expected=prepare(case,token,True)
                steps=[s['action'] for s in request['steps']]
                pf.write_text(json.dumps({'version':1,'steps':steps}),encoding='utf8')
                r=subprocess.run([str(exe),'skill','--trusted-local-browser','train-auto',str(w),str(cache),str(pf),origin,sys.executable],
                    input='y\n'*(len(steps)+2),text=True,capture_output=True,timeout=60)
                train.append(r.returncode==0 and oracle(token,expected))
            results=[]
            for case in cases:
                for changed in (False,True):
                    token=('changed-' if changed else 'normal-')+case['id']
                    request,expected=prepare(case,token,True)
                    result=call(request)
                    selected=[x for x in result['rows'] if x.get('event')=='browser_selector_resolution']
                    done=[x for x in result['rows'] if x.get('event')=='adaptive_browser_completed']
                    expect=[dict(x['action'],id=x['alternatives'][0]) if changed and x['alternatives'] else x['action'] for x in request['steps']]
                    ok=result['exit']==0 and len(done)==1 and done[0]['source']=='typed_browser_skill' and done[0]['plan']=={'version':1,'steps':expect} and done[0]['verified'] is True and len(selected)==sum(bool(x['alternatives']) for x in request['steps']) and all(x['fallback']==changed for x in selected) and oracle(token,expected)
                    row=dict(id=case['id'],changed=changed,verified=ok,result=result);results.append(row)
                    with (a.out/'trials.jsonl').open('a',encoding='utf8') as f:print(json.dumps(row),file=f)
                    if not ok:print('G7_BROWSER_FAILURE '+json.dumps(row),flush=True)
            def terminal(r):return r['exit']!=0 and not any(x.get('event')=='adaptive_browser_completed' for x in r['rows'])
            inspect=cases[0];toggle=next(x for x in cases if x['goal']=='toggle')
            req1,_=prepare(inspect,'ambiguous-probe',True);ambiguous=call(req1)
            req2,_=prepare(toggle,'denied-fallback',True)
            # Cache, navigation, probe approved; exact resolved mutation denied.
            denied=call(req2,'y\ny\ny\nn\n')
            req3,_=prepare(toggle,'bad-state-toggle',True);stale=call(req3)
            req4,_=prepare(inspect,'invalid-origin',True);req4['steps'][0]['action']['url']=g3.outside_url+'/'
            invalid=call(req4)
            controls=dict(ambiguous_primary=terminal(ambiguous) and not any(x.get('event')=='browser_selector_resolution' for x in ambiguous['rows']),
                denied_fallback=terminal(denied) and not g3.records['denied-fallback']['events'],
                failed_action_no_retry=terminal(stale) and len([x for x in stale['rows'] if x.get('event')=='browser_selector_resolution'])==1 and not g3.records['bad-state-toggle']['events'],
                external_origin_denied=terminal(invalid) and not g3.outside_requests)
            summary=dict(scope='synthetic local browser tasks, selector changes before dispatch; not model reasoning',
                training_pass=sum(train),training_n=len(train),normal_pass=sum(x['verified'] for x in results if not x['changed']),normal_n=len(cases),
                changed_pass=sum(x['verified'] for x in results if x['changed']),changed_n=len(cases),
                false_completion=sum(not x['verified'] and any(r.get('event')=='adaptive_browser_completed' for r in x['result']['rows']) for x in results),
                controls=controls,outside_requests=len(g3.outside_requests))
            (a.out/'summary.json').write_text(json.dumps(summary,indent=2),encoding='utf8')
            (a.out/'controls.json').write_text(json.dumps(dict(ambiguous=ambiguous,denied=denied,stale=stale,invalid=invalid),indent=2),encoding='utf8')
            print('G7_BROWSER_ADAPTIVE '+json.dumps(summary),flush=True)
            if not all(train) or not all(x['verified'] for x in results) or not all(controls.values()) or g3.outside_requests:raise SystemExit(1)
    finally:
        server.shutdown();server.server_close();outside.shutdown();outside.server_close()
if __name__=='__main__':main()
