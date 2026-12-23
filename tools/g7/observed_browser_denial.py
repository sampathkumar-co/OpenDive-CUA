"""Real observed browser route, no paid model request.
Independent server event oracle; inspect exact model-consent payload.
"""
import argparse,json,os,subprocess,sys,tempfile
from http.server import BaseHTTPRequestHandler,ThreadingHTTPServer
from threading import Thread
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
    contracts=[]
    class Planner(BaseHTTPRequestHandler):
        def log_message(self,*_):pass
        def do_POST(self):
            query=json.loads(json.loads(self.rfile.read(int(self.headers['Content-Length'])))['messages'][1]['content']);contracts.append(query)
            reply={'requirements_by_word':[{'kind':'other','through_word':len(query['words'])}]}
            body=json.dumps({'choices':[{'message':{'content':json.dumps(reply)}}]}).encode()
            self.send_response(200);self.send_header('Content-Length',str(len(body)));self.end_headers();self.wfile.write(body)
    model=ThreadingHTTPServer(('127.0.0.1',0),Planner);Thread(target=model.serve_forever,daemon=True).start()
    planner=f'http://127.0.0.1:{model.server_port}/v1/chat/completions'
    try:
        with tempfile.TemporaryDirectory(prefix='g7-observed-') as td:
            root=Path(td);w=root/'w';c=root/'cache';w.mkdir();c.mkdir();req=root/'request.json'
            env=os.environ.copy();env['OPENDIVE_SUPERVISED_STDIN']='1';env['OPENDIVE_MODEL']='denied-before-use';env['OPENDIVE_PLANNING_ENDPOINT']=planner;env.pop('OPENDIVE_API_KEY',None)
            app=g3.APPS[0];token='observed-deny'
            g3.records[token]={'app':app,'events':[],'navigations':0,'state_reads':0}
            frame=json.dumps({'mode':'goal','intent':'Change the value to New Label','learn':True,'browser':{'label':'Fixture form','origin':origin,
                'url':origin+'/app/'+app[0]+'?token='+token,'expected_title':app[1],'python':sys.executable}})+'\n'
            cmd=[str(exe),'adaptive','--operator-objective',str(w),str(c),'--cloud']
            # contract disclosure, contract, page, then deny the control disclosure
            r=subprocess.run(cmd,input=frame+'y\ny\ny\nn\n',text=True,encoding='utf8',errors='replace',capture_output=True,timeout=60,env=env)
            prefix='Send the instruction, verified requirements and current control metadata to '
            lines=[line for line in r.stderr.splitlines() if line.startswith(prefix)]
            payload=json.loads(lines[0].split('? ',1)[1][:-6]) if len(lines)==1 and lines[0].endswith(' [y/N]') else {}
            controls={x['selector']:x for x in payload.get('observation',{}).get('controls',[])}
            rec=g3.records[token]
            summary=dict(scope='actual Chromium observation and network denial, not model inference',
                terminal_denial=r.returncode!=0 and 'objective approval declined' in r.stderr,
                observed_edit=controls.get('dom_id:editor',{}).get('kind')=='edit',
                observed_checkbox=controls.get('dom_id:option',{}).get('checked') is False,
                observed_select=app[5] in controls.get('dom_id:choice',{}).get('options',[]),
                # Text without a name of its own stays on this computer.
                unnamed_text_kept_local='dom_id:summary' not in controls and app[2] not in lines[0],
                no_password_or_input_value=bool(payload) and all(s not in json.dumps(payload) for s in ('PRIVATE_FIXTURE','PRIVATE_EXISTING_VALUE','dom_id:password')),
                only_the_contract_was_sent=r.stdout.count('model_call_attempt')==1 and len(contracts)==1,no_mutation=not rec['events'] and rec['navigations']==1,
                no_completion='"objective_verified":true' not in r.stdout,no_learning=not list(c.iterdir()),outside_requests=len(g3.outside_requests))
            (a.out/'summary.json').write_text(json.dumps(summary,indent=2),encoding='utf8')
            (a.out/'events.json').write_text(json.dumps(dict(stdout=r.stdout,stderr=r.stderr,exit=r.returncode),indent=2),encoding='utf8')
            print('G7_OBSERVED_BROWSER_DENIAL '+json.dumps(summary),flush=True)
            if not all(v for k,v in summary.items() if k not in ('scope','outside_requests')) or summary['outside_requests']:raise SystemExit(1)
    finally:
        server.shutdown();server.server_close();outside.shutdown();outside.server_close()
if __name__=='__main__':main()
