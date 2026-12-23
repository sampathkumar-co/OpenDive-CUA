"""Real unified broker route selection/consent checks, credential-free.
No model responses fabricated and no browser navigation needed for denial.
"""
import argparse,json,os,subprocess,sys,tempfile
from pathlib import Path
sys.path.insert(0,str(Path(__file__).resolve().parents[1]/'g6'))
from transfer import provision_windows_fixture
def main():
    p=argparse.ArgumentParser();p.add_argument('exe',type=Path);p.add_argument('out',type=Path);a=p.parse_args()
    exe=a.exe.resolve();a.out.mkdir(exist_ok=False,parents=True)
    with tempfile.TemporaryDirectory(prefix='g7-route-',dir=os.environ.get('RUNNER_TEMP') if os.name=='nt' else None) as td:
        root=Path(td);w=root/'workspace';c=root/'cache';w.mkdir();c.mkdir();(w/'reports').mkdir()
        provision_windows_fixture(root,w)
        env=os.environ.copy();env['OPENDIVE_SUPERVISED_STDIN']='1';env.pop('OPENDIVE_API_KEY',None);env.pop('OPENDIVE_MODEL',None)
        def invoke(request,answers):
            frame=json.dumps({'mode':'goal',**request})+'\n'
            r=subprocess.run([str(exe),'adaptive','--operator-objective',str(w),str(c),'--cloud'],input=frame+answers,text=True,encoding='utf8',errors='replace',capture_output=True,timeout=45,env=env)
            return dict(exit=r.returncode,stdout=r.stdout,stderr=r.stderr,rows=[json.loads(x) for x in r.stdout.splitlines() if x.strip()])
        single={'intent':'List my reports','filesystem':{'label':'Report files'}}
        # Select without model call; deny the selected execution scope.
        scope_deny=invoke(single,'n\n')
        # Select & approve scope, open cache, observe root, deny model payload.
        observed_deny=invoke(single,'y\ny\ny\nn\n')
        multi=dict(single,browser={'label':'Report form','origin':'http://127.0.0.1:18881','url':'http://127.0.0.1:18881/form','expected_title':'Report form','python':sys.executable})
        # No route action or observation before network consent.
        multi_deny=invoke(multi,'n\n')
        bad=dict(multi,browser=dict(multi['browser'],url='http://127.0.0.1:18882/form'))
        invalid=invoke(bad,'y\n'*10)
        empty=invoke({'intent':'List reports'},'y\n'*10)
        results=dict(scope_denied=scope_deny['exit']!=0 and 'objective approval declined' in scope_deny['stderr'] and not any(x['event']=='route_selected' for x in scope_deny['rows']),
            single_local_route=observed_deny['exit']!=0 and any(x['event']=='route_selected' and x['route']=='filesystem' for x in observed_deny['rows'])
                and 'objective approval declined' in observed_deny['stderr'],
            multi_network_denial=multi_deny['exit']!=0 and 'objective approval declined' in multi_deny['stderr'] and not any(x['event']=='route_selected' for x in multi_deny['rows']),
            invalid_scope_denial=invalid['exit']!=0 and not any(x['event']=='route_selected' for x in invalid['rows']) and 'origin denied' in invalid['stderr'],
            no_offers_denial=empty['exit']!=0 and not any(x['event']=='route_selected' for x in empty['rows']),
            no_learned_record=not list(c.glob('*.skill')),
            no_model_attempt=all('model_call_attempt' not in r['stdout'] for r in (scope_deny,observed_deny,multi_deny,invalid,empty)))
        (a.out/'events.json').write_text(json.dumps(dict(scope_deny=scope_deny,observed_deny=observed_deny,multi_deny=multi_deny,invalid=invalid,empty=empty),indent=2),encoding='utf8')
        (a.out/'summary.json').write_text(json.dumps(results,indent=2),encoding='utf8')
        print('G7_ROUTING_DENIAL '+json.dumps(results),flush=True)
        if not all(results.values()):raise SystemExit(1)
if __name__=='__main__':main()
