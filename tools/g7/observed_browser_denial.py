"""Real observed browser route, no paid model request.
Independent server event oracle; inspect exact model-consent payload.
"""
import argparse,json,os,subprocess,sys,tempfile
from pathlib import Path
sys.path.insert(0,str(Path(__file__).resolve().parents[1]))
import g3_workflows as g3
def main():
    p=argparse.ArgumentParser();p.add_argument('exe',type=Path);p.add_argument('out',type=Path);a=p.parse_args()
    a.out.mkdir(exist_ok=False,parents=True);exe=a.exe.resolve()
    g3.SELECTORS='dom'
    original=g3.page
    def page(app,token):
        return original(app,token).replace('<input id="editor"', '<input value="PRIVATE_EXISTING_VALUE" id="editor"')
    g3.page=page
    outside,g3.outside_url=g3.launch(True);server,origin=g3.launch()
    try:
        with tempfile.TemporaryDirectory(prefix='g7-observed-') as td:
            root=Path(td);w=root/'w';c=root/'cache';w.mkdir();c.mkdir();req=root/'request.json'
            env=os.environ.copy();env.pop('OPENDIVE_API_KEY',None);env.pop('OPENDIVE_MODEL',None)
            app=g3.APPS[0];token='observed-deny'
            g3.records[token]={'app':app,'events':[],'navigations':0,'state_reads':0}
            req.write_text(json.dumps({'intent':'Change the value to New Label','url':origin+'/app/'+app[0]+'?token='+token,'expected_title':app[1],'learn':True}),encoding='utf8')
            cmd=[str(exe),'adaptive','--trusted-observed-browser',str(w),str(c),str(req),origin,sys.executable,'--cloud']
            # cache, navigate, inspect, network denial
            r=subprocess.run(cmd,input='y\ny\ny\nn\n',text=True,encoding='utf8',errors='replace',capture_output=True,timeout=60,env=env)
            prefix='Send exact browser intent and observed control metadata to OpenAI? '
            lines=[line for line in r.stderr.splitlines() if line.startswith(prefix)]
            payload=json.loads(lines[0][len(prefix):-6]) if len(lines)==1 and lines[0].endswith(' [y/N]') else {}
            controls={x['selector']:x for x in payload.get('controls',[])}
            rec=g3.records[token]
            summary=dict(scope='actual Chromium observation and network denial, not model inference',
                terminal_denial=r.returncode!=0 and 'browser model consent denied' in r.stderr,
                observed_edit=controls.get('dom_id:editor',{}).get('kind')=='edit',
                observed_checkbox=controls.get('dom_id:option',{}).get('checked') is False,
                observed_select=app[5] in controls.get('dom_id:choice',{}).get('options',[]),
                observed_text=controls.get('dom_id:summary',{}).get('text')==app[2],
                no_password_or_input_value=bool(payload) and all(s not in json.dumps(payload) for s in ('PRIVATE_FIXTURE','PRIVATE_EXISTING_VALUE','dom_id:password')),
                no_model_attempt='model_call_attempt' not in r.stdout,no_mutation=not rec['events'] and rec['navigations']==1,
                no_completion='adaptive_browser_completed' not in r.stdout,no_learning=not list(c.glob('*.skill')),outside_requests=len(g3.outside_requests))
            (a.out/'summary.json').write_text(json.dumps(summary,indent=2),encoding='utf8')
            (a.out/'events.json').write_text(json.dumps(dict(stdout=r.stdout,stderr=r.stderr,exit=r.returncode),indent=2),encoding='utf8')
            print('G7_OBSERVED_BROWSER_DENIAL '+json.dumps(summary),flush=True)
            if not all(v for k,v in summary.items() if k not in ('scope','outside_requests')) or summary['outside_requests']:raise SystemExit(1)
    finally:
        server.shutdown();server.server_close();outside.shutdown();outside.server_close()
if __name__=='__main__':main()
