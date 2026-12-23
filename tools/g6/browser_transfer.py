"""Production G3 worker + learned read-only browser skills.
Local synthetic pages, changed routes/selectors/titles/data, independent server oracle.
No real websites or model calls. Keep every failed trial.
"""
import argparse,html,json,os,subprocess,sys,tempfile,threading,time
from pathlib import Path
from http.server import BaseHTTPRequestHandler,ThreadingHTTPServer
from urllib.parse import urlsplit

# This harness answers approvals itself. Plain piped input is refused by default.
os.environ.setdefault("OPENDIVE_SUPERVISED_STDIN", "1")
def main():
    p=argparse.ArgumentParser();p.add_argument('exe',type=Path);p.add_argument('out',type=Path);a=p.parse_args()
    exe=a.exe.resolve();a.out.mkdir(exist_ok=False,parents=True)
    pages={};hits=[];lock=threading.Lock()
    cases=[]
    for i in range(12):
        ident=f'browser-{i:02d}'
        row={'id':ident}
        for phase in ('train','variant'):
            slug=f'{phase}-{i:02d}'
            b={'page':f'/page/{slug}','title':f'{phase.title()} inventory {i}',
                'selector':f'dom_id:summary_{slug.replace("-","_")}',
                'content':f'PRIVATE_FIXTURE_{phase}_{i}','api':f'/api/{slug}',
                'expected_json':json.dumps({'count':i+1 if phase=='train' else i+101},separators=(',',':'))}
            pages[b['page']]=(f'<title>{html.escape(b["title"])}</title><p id="{b["selector"].split(":",1)[1]}">{html.escape(b["content"])}</p>','text/html')
            pages[b['api']]=(b['expected_json'],'application/json')
            row[phase]=b
        cases.append(row)
    (a.out/'frozen-cases.json').write_text(json.dumps(cases,indent=2),encoding='utf8')
    class Handler(BaseHTTPRequestHandler):
        def do_GET(self):
            path=urlsplit(self.path).path
            with lock:hits.append(path)
            body,kind=pages.get(path,('not found','text/plain'))
            raw=body.encode();self.send_response(200 if path in pages else 404)
            self.send_header('Content-Type',kind);self.send_header('Content-Length',str(len(raw)));self.end_headers();self.wfile.write(raw)
        def log_message(self,*args):pass
    server=ThreadingHTTPServer(('127.0.0.1',0),Handler)
    thread=threading.Thread(target=server.serve_forever,daemon=True);thread.start()
    origin=f'http://127.0.0.1:{server.server_port}'
    def plan(b):
        return {'version':1,'steps':[{'type':'navigate','url':origin+b['page'],'expected_title':b['title']},
            {'type':'read','id':b['selector'],'expected':b['content']},
            {'type':'api_get','url':origin+b['api'],'expected':json.loads(b['expected_json'])}]}
    try:
        with tempfile.TemporaryDirectory(prefix='g6-browser-') as tmp:
            root=Path(tmp);w=root/'workspace';c=root/'cache';w.mkdir();c.mkdir()
            bindings=root/'bindings.json';pf=root/'plan.json'
            def call(mode,ident,b,approvals,p=None,scope=origin):
                bindings.write_text(json.dumps(b),encoding='utf8')
                cmd=[str(exe),'skill','--trusted-local-browser',mode,str(w),str(c),ident,str(bindings)]
                if p is not None:
                    pf.write_text(json.dumps(p),encoding='utf8');cmd.append(str(pf))
                cmd.extend([scope,sys.executable])
                with lock:start_hits=len(hits)
                start=time.perf_counter()
                try:
                    r=subprocess.run(cmd,input=approvals,text=True,encoding='utf8',errors='replace',capture_output=True,timeout=50)
                    rows=[json.loads(line) for line in r.stdout.splitlines() if line.strip()]
                    result=dict(exit=r.returncode,rows=rows,stderr=r.stderr)
                except Exception as e:result=dict(exit=-1,rows=[],stderr=type(e).__name__+': '+str(e))
                with lock:result['hits']=hits[start_hits:]
                result['elapsed_ms']=(time.perf_counter()-start)*1000
                return result
            def verify(r,b,learned):
                rows=r['rows'];actions=[x for x in rows if x.get('route')=='browser']
                return (r['exit']==0 and bool(rows) and rows[0].get('plan')==plan(b) and len(actions)==3 and
                    all(x.get('ok') is True and x.get('observation',{}).get('verified') is True for x in actions) and
                    actions[-1].get('context_closed') is True and rows[-1].get('learned') is learned and
                    r['hits'].count(b['page'])==1 and r['hits'].count(b['api'])==1)
            tr_ok=[];re_ok=[]
            for row in cases:
                tr=call('train',row['id'],row['train'],'y\n'*5,plan(row['train']))
                re=call('replay',row['id'],row['variant'],'y\n'*4)
                t=verify(tr,row['train'],True);v=verify(re,row['variant'],False)
                tr_ok.append(t);re_ok.append(v)
                with (a.out/'trials.jsonl').open('a',encoding='utf8') as f:print(json.dumps(dict(id=row['id'],training_ok=t,replay_ok=v,training=tr,replay=re)),file=f)
                print('G6_BROWSER_TRIAL '+json.dumps(dict(id=row['id'],training_ok=t,replay_ok=v,training_exit=tr['exit'],replay_exit=re['exit'],training_error=tr['stderr'][-300:] if not t else None,replay_error=re['stderr'][-300:] if not v else None)),flush=True)
            # New automatic induction path: no user-assigned ID or bindings during training.
            first=cases[0];b=first['variant']
            pf.write_text(json.dumps(plan(first['train'])),encoding='utf8')
            auto_cmd=[str(exe),'skill','--trusted-local-browser','train-auto',str(w),str(c),str(pf),origin,sys.executable]
            auto=subprocess.run(auto_cmd,input='y\n'*5,text=True,encoding='utf8',errors='replace',capture_output=True,timeout=50)
            auto_rows=[json.loads(x) for x in auto.stdout.splitlines() if x.strip()]
            catalog=subprocess.run([str(exe),'skill','--trusted-local-browser','catalog',str(w),str(c),origin],input='y\n',text=True,encoding='utf8',errors='replace',capture_output=True,timeout=50)
            cat=json.loads(catalog.stdout) if catalog.returncode==0 else {}
            auto_bindings={'s1_url':b['page'],'s1_title':b['title'],'s2_selector':b['selector'],'s2_expected':b['content'],'s3_url':b['api'],'s3_json':b['expected_json']}
            goal=root/'goal.json'
            goal.write_text(json.dumps({'operations':['navigate','read','api_get'],'slots':sorted(auto_bindings)}),encoding='utf8')
            resolve=subprocess.run([str(exe),'skill','--trusted-local-browser','resolve',str(w),str(c),str(goal),origin],input='y\n',text=True,encoding='utf8',errors='replace',capture_output=True,timeout=50)
            resolved=json.loads(resolve.stdout) if resolve.returncode==0 else {}
            bindings.write_text(json.dumps(auto_bindings),encoding='utf8')
            auto_replay=None
            if resolved.get('status')=='unique':
                auto_replay=subprocess.run([str(exe),'skill','--trusted-local-browser','replay-handle',str(w),str(c),resolved['handle'],str(bindings),origin,sys.executable],input='y\n'*4,text=True,encoding='utf8',errors='replace',capture_output=True,timeout=50)
            auto_ok=(auto.returncode==0 and auto_rows[-1].get('learned') is True and cat.get('total')==2 and resolved.get('status')=='unique' and auto_replay is not None and auto_replay.returncode==0 and json.loads(auto_replay.stdout.splitlines()[0]).get('plan')==plan(b))
            print('G6_BROWSER_DISCOVERY '+json.dumps(dict(ok=auto_ok,catalog_total=cat.get('total'),resolution=resolved.get('status'),train_error=auto.stderr[-300:] if auto.returncode else None)),flush=True)
            deny=call('replay',first['id'],b,'y\nn\n')
            bad=call('replay',first['id'],dict(b,page='//outside'),'y\n'*4)
            bad_selector=call('replay',first['id'],dict(b,selector='css:input'),'y\n'*4)
            wrong=call('replay',first['id'],dict(b,content='incorrect expected content'),'y\n'*4)
            # Use a different allowed loopback origin, no request must occur.
            other_port=1024 if server.server_port!=1024 else 1025
            cross=call('replay',first['id'],b,'y\n'*4,scope=f'http://127.0.0.1:{other_port}')
            controls=dict(automatic_discovery=auto_ok,deny=deny['exit']!=0 and not deny['hits'],
                invalid_url=bad['exit']!=0 and not bad['hits'],
                invalid_selector=bad_selector['exit']!=0 and not bad_selector['hits'],
                wrong_expected=wrong['exit']!=0 and not any(x.get('route')=='browser_task' for x in wrong['rows']),
                cross_origin=cross['exit']!=0 and not cross['hits'])
            records=list(c.glob('*.skill'));data=b''.join(f.read_bytes() for f in records)
            privacy=all(x not in data for x in [b'PRIVATE_FIXTURE_',b'127.0.0.1',b'/page/',b'/api/',b'dom_id:summary_'])
            summary=dict(scope='read-only local synthetic browser transfer',training_n=len(cases),training_pass=sum(tr_ok),
                transfer_n=len(cases),transfer_pass=sum(re_ok),controls=controls,privacy=privacy,records=len(records),payload_bytes=len(data))
            (a.out/'summary.json').write_text(json.dumps(summary,indent=2),encoding='utf8')
            (a.out/'controls.json').write_text(json.dumps(dict(deny=deny,invalid_url=bad,invalid_selector=bad_selector,wrong_expected=wrong,cross=cross),indent=2),encoding='utf8')
            print('G6_BROWSER_TRANSFER '+json.dumps(summary),flush=True)
            if not all(tr_ok+re_ok) or not all(controls.values()) or not privacy:raise SystemExit(1)
    finally:server.shutdown();server.server_close();thread.join(timeout=3)
if __name__=='__main__':main()
