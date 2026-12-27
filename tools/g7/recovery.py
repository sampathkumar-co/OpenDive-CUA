"""Actual G7 structured workspace recovery. Synthetic filesystem, not OSWorld.
100 normal and 100 injected failures. Inject by removing a real disposable
target after its action approval prompt, before dispatch. No production fault
hooks or mocked executor. Independent Python filesystem oracle.
"""
import argparse,hashlib,json,os,queue,shutil,subprocess,sys,tempfile,threading,time
from pathlib import Path
sys.path.insert(0,str(Path(__file__).resolve().parents[1]/'g6'))
from transfer import provision_windows_fixture

# This harness answers approvals itself. Plain piped input is refused by default.
os.environ.setdefault("OPENDIVE_SUPERVISED_STDIN", "1")
def h(x):return hashlib.sha256(json.dumps(x,sort_keys=True,separators=(',',':'),ensure_ascii=False).encode()).hexdigest()
def main():
    p=argparse.ArgumentParser();p.add_argument('exe',type=Path);p.add_argument('out',type=Path);a=p.parse_args()
    a.out.mkdir(exist_ok=False,parents=True);exe=a.exe.resolve()
    # Predeclare all cases and both expected branches before execution.
    cases=[]
    for i in range(100):
        ops=['list' if i%2==0 else 'exists','exists' if i%3==0 else 'list']
        names=[f'primary-{i:03d}',f'backup-{i:03d}',f'other-{i:03d}']
        cases.append(dict(i=i,goals=[{'operation':ops[0],'alternatives':names[:2]},
            {'operation':ops[1],'alternatives':names[2:]}],primary=names[0],backup=names[1],other=names[2]))
    (a.out/'cases.json').write_text(json.dumps(cases,indent=2),encoding='utf8')
    with tempfile.TemporaryDirectory(prefix='g7-',dir=os.environ.get('RUNNER_TEMP') if os.name=='nt' else None) as td:
        root=Path(td);w=root/'workspace';c=root/'cache';w.mkdir();c.mkdir();req=root/'req.json';pf=root/'plan.json'
        def setup(case):
            for d in w.iterdir():shutil.rmtree(d)
            for name in [case['primary'],case['backup'],case['other']]:
                d=w/name;d.mkdir();(d/('item-'+name+'.txt')).write_text('synthetic')
            provision_windows_fixture(root,w)
        def run(request,inject=None,deny=False,cloud=False):
            req.write_text(json.dumps(request),encoding='utf8')
            cmd=[str(exe),'adaptive','--trusted-workspace',str(w),str(c),str(req)]+(['--cloud'] if cloud else [])
            start=time.perf_counter()
            proc=subprocess.Popen(cmd,stdin=subprocess.PIPE,stdout=subprocess.PIPE,stderr=subprocess.PIPE,text=True,encoding='utf8',errors='replace',bufsize=1)
            q=queue.Queue();out=[];err=[]
            def reader(stream,buf,notify=False):
                for line in stream:
                    buf.append(line)
                    if notify:q.put(line)
                if notify:q.put(None)
            threads=[threading.Thread(target=reader,args=(proc.stdout,out),daemon=True),threading.Thread(target=reader,args=(proc.stderr,err,True),daemon=True)]
            for t in threads:t.start()
            injected=False
            try:
                deadline=time.monotonic()+45
                while True:
                    line=q.get(timeout=max(.01,deadline-time.monotonic()))
                    if line is None:break
                    if not line.rstrip().endswith('[y/N]'):continue
                    answer='y'
                    if line.startswith('Approve exact adaptive action'):
                        if deny:answer='n'
                        if inject and not injected:
                            shutil.rmtree(w/inject);injected=True
                    if line.startswith('Send this instruction'):answer='n' # never use a paid request in CI
                    proc.stdin.write(answer+'\n');proc.stdin.flush()
                code=proc.wait(timeout=5)
            except BaseException as e:
                proc.kill();proc.wait(timeout=5);err.append(repr(e));code=-1
            finally:
                for t in threads:t.join(timeout=3)
            return dict(exit=code,rows=[json.loads(x) for x in out if x.strip()],stderr=''.join(err),injected=injected,ms=(time.perf_counter()-start)*1000)
        # Train four structures using actual G6 CLI and verified filesystem.
        setup(cases[0]);train=[]
        for op1 in ('list','exists'):
            for op2 in ('list','exists'):
                pf.write_text(json.dumps({'version':1,'steps':[{'type':op1,'path':cases[0]['primary']},{'type':op2,'path':cases[0]['other']}]}),encoding='utf8')
                r=subprocess.run([str(exe),'skill','--trusted-workspace','train-auto',str(w),str(c),str(pf)],input='y\n'*4,text=True,capture_output=True,timeout=40)
                train.append(r.returncode==0)
        def verify(r,case,fault):
            expected=[{'type':g['operation'],'path':case['backup'] if fault and j==0 else g['alternatives'][0]} for j,g in enumerate(case['goals'])]
            steps=[x for x in r['rows'] if x.get('event')=='verified_step']
            complete=[x for x in r['rows'] if x.get('event')=='completed']
            fails=[x for x in r['rows'] if x.get('event')=='attempt_failed']
            recover=[x for x in r['rows'] if x.get('event')=='recovery']
            if r['exit'] or len(complete)!=1 or len(steps)!=2 or len(fails)!=int(fault) or len(recover)!=int(fault):return False
            final=complete[0]
            if final['plan']!={'version':1,'steps':expected} or final['verified'] is not True or final['source']!='typed_skill' or final['model_calls']!=0 or final['dispatches']>32:return False
            if r['injected']!=fault or final['recoveries']!=int(fault):return False
            if fault and (recover[0]['from']!=case['primary'] or recover[0]['to']!=case['backup']):return False
            for row,action in zip(steps,expected):
                path=w/action['path']
                val={'entries':sorted(x.name for x in path.iterdir())} if action['type']=='list' else {'exists':path.exists()}
                if row['action']!=action or row['observation_sha256']!=h(val):return False
            return True
        rows=[]
        for case in cases:
            for fault in (False,True):
                setup(case)
                r=run({'kind':'structured','goals':case['goals'],'use_skills':True},inject=case['primary'] if fault else None)
                ok=verify(r,case,fault)
                row=dict(id=case['i'],fault=fault,verified=ok,result=r);rows.append(row)
                with (a.out/'trials.jsonl').open('a',encoding='utf8') as f:print(json.dumps(row),file=f)
                if not ok:print('G7_FAILURE '+json.dumps(row),flush=True)
        case=cases[0]
        setup(case);denied=run({'kind':'structured','goals':case['goals']},deny=True)
        setup(case);no_alt=run({'kind':'structured','goals':[{'operation':'exists','alternatives':[case['primary']]}]},inject=case['primary'])
        setup(case);unsafe=run({'kind':'structured','goals':[{'operation':'list','alternatives':['../outside']}]})
        setup(case)
        # Existing regular file cannot be listed; must not recover just
        # because the action failed (target is still present).
        shutil.rmtree(w/case['primary']);(w/case['primary']).write_text('not a directory')
        provision_windows_fixture(root,w)
        still_present=run({'kind':'structured','goals':[{'operation':'list','alternatives':[case['primary'],case['backup']]}]})
        def terminal_failure(r):
            return r['exit']!=0 and not any(x.get('event')=='completed' for x in r['rows'])
        controls={'denial_terminal':terminal_failure(denied) and not any(x.get('event')=='verified_step' for x in denied['rows']),
            'no_alternative_terminal':terminal_failure(no_alt) and no_alt['injected'],
            'unsafe_rejected':terminal_failure(unsafe) and not unsafe['rows'],
            'present_error_not_recovered':terminal_failure(still_present) and not any(x.get('event')=='recovery' for x in still_present['rows'])}
        summary=dict(scope='structured synthetic workspace; no actual model inference or visual fallback',
            training_pass=sum(train),training_n=len(train),normal_pass=sum(r['verified'] for r in rows if not r['fault']),normal_n=100,
            injected_pass=sum(r['verified'] for r in rows if r['fault']),injected_n=100,
            false_completion_events=sum(any(x.get('event')=='completed' for x in r['result']['rows']) and not r['verified'] for r in rows),
            controls=controls)
        (a.out/'summary.json').write_text(json.dumps(summary,indent=2),encoding='utf8')
        print('G7_STRUCTURED_RECOVERY '+json.dumps(summary),flush=True)
        if not all(train) or not all(r['verified'] for r in rows) or not all(controls.values()):raise SystemExit(1)
if __name__=='__main__':main()
