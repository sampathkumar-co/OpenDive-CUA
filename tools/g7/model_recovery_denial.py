"""Credential-free production G7 model-recovery consent test.
Caller-supplied initial plan; actual rename and worker failure; deny network.
No mock model, provider invocation, or claim of model recovery accuracy.
"""
import argparse,json,os,queue,subprocess,sys,tempfile,threading,time
from pathlib import Path
sys.path.insert(0,str(Path(__file__).resolve().parents[1]/'g6'))
from transfer import provision_windows_fixture

def main():
    p=argparse.ArgumentParser();p.add_argument('exe',type=Path);p.add_argument('out',type=Path);a=p.parse_args()
    a.out.mkdir(exist_ok=False,parents=True);exe=a.exe.resolve()
    with tempfile.TemporaryDirectory(prefix='g7-model-recovery-',dir=os.environ.get('RUNNER_TEMP') if os.name=='nt' else None) as td:
        root=Path(td);w=root/'workspace';c=root/'cache';w.mkdir();c.mkdir()
        old=w/'reports-old';new=w/'reports-current';old.mkdir();(old/'fixture.txt').write_text('synthetic')
        provision_windows_fixture(root,w)
        f=root/'request.json';f.write_text(json.dumps({'kind':'natural','intent':'List my current reports directory',
            'initial_plan':{'version':1,'steps':[{'type':'list','path':old.name}]},'model_recovery':True,'learn':True}))
        env=os.environ.copy();env.pop('OPENDIVE_API_KEY',None);env.pop('OPENDIVE_MODEL',None)
        cmd=[str(exe),'adaptive','--trusted-workspace',str(w),str(c),str(f),'--cloud']
        proc=subprocess.Popen(cmd,stdin=subprocess.PIPE,stdout=subprocess.PIPE,stderr=subprocess.PIPE,text=True,encoding='utf8',errors='replace',env=env,bufsize=1)
        q=queue.Queue();out=[];err=[]
        def reader(stream,buf,notify=False):
            for line in stream:
                buf.append(line)
                if notify:q.put(line)
            if notify:q.put(None)
        threads=[threading.Thread(target=reader,args=(proc.stdout,out),daemon=True),threading.Thread(target=reader,args=(proc.stderr,err,True),daemon=True)]
        for t in threads:t.start()
        renamed=False;prompt=False
        try:
            deadline=time.monotonic()+45
            while True:
                line=q.get(timeout=max(.01,deadline-time.monotonic()))
                if line is None:break
                if not line.rstrip().endswith('[y/N]'):continue
                answer='y'
                if line.startswith('Approve exact adaptive action') and not renamed:
                    # Windows may briefly retain a worker's sharing lock after
                    # initial observation. Retry only fixture rename, before
                    # approving dispatch; no runtime retry or ACL change.
                    until=time.monotonic()+2
                    while True:
                        try:
                            old.rename(new);renamed=True;break
                        except PermissionError as e:
                            if os.name!='nt' or getattr(e,'winerror',None) not in (32,33) or time.monotonic()>=until:raise
                            time.sleep(.025)
                if line.startswith('Send exact recovery request'):
                    prompt=old.name in line and new.name in line
                    answer='n'
                if line.startswith('Send this instruction'):answer='n'
                proc.stdin.write(answer+'\n');proc.stdin.flush()
            code=proc.wait(timeout=5)
        except BaseException as e:
            proc.kill();proc.wait(timeout=5);err.append(repr(e));code=-1
        finally:
            for t in threads:t.join(timeout=3)
        rows=[json.loads(x) for x in out if x.strip()]
        summary=dict(scope='actual broker recovery network denial; no provider request',
            renamed=renamed,exact_recovery_consent=prompt,terminal_denial=code!=0 and 'recovery model consent denied' in ''.join(err),
            no_model_attempt=not any(r.get('event')=='model_call_attempt' for r in rows),
            no_false_completion=not any(r.get('event') in ('completed','verified_step','recovery') for r in rows),
            failed_attempt=sum(r.get('event')=='attempt_failed' for r in rows)==1,no_learned_record=not list(c.glob('*.skill')))
        (a.out/'summary.json').write_text(json.dumps(summary,indent=2))
        (a.out/'events.json').write_text(json.dumps(dict(rows=rows,stderr=''.join(err),exit=code),indent=2))
        print('G7_MODEL_RECOVERY_DENIAL '+json.dumps(summary),flush=True)
        if not all(v for k,v in summary.items() if k!='scope'):raise SystemExit(1)
if __name__=='__main__':main()
