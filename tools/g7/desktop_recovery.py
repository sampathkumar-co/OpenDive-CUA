"""Actual G7 native desktop semantic adaptation in disposable UIA fixture.
Primary selector intentionally absent in changed variants, exact observed
alternative supplied; not a physical control-ID rename or arbitrary app.
Independent Win32 readback, no user apps or model calls.
"""
import argparse,ctypes as C,json,os,pathlib,subprocess,tempfile,time,uuid
from ctypes import wintypes as W

# This harness answers approvals itself. Plain piped input is refused by default.
os.environ.setdefault("OPENDIVE_SUPERVISED_STDIN", "1")
def main():
    p=argparse.ArgumentParser();p.add_argument('exe',type=pathlib.Path);p.add_argument('fixture',type=pathlib.Path);p.add_argument('out',type=pathlib.Path);p.add_argument('--observed-denial',action='store_true');a=p.parse_args()
    if os.name!='nt' or os.environ.get('GITHUB_ACTIONS')!='true':raise RuntimeError('hosted Windows CI only')
    exe=a.exe.resolve();fixture=a.fixture.resolve();a.out.mkdir(exist_ok=False,parents=True)
    k=C.WinDLL('kernel32',use_last_error=True);u=C.WinDLL('user32',use_last_error=True)
    k.CreateEventW.argtypes=[C.c_void_p,W.BOOL,W.BOOL,W.LPCWSTR];k.CreateEventW.restype=W.HANDLE
    k.CloseHandle.argtypes=[W.HANDLE]
    k.OpenProcess.argtypes=[W.DWORD,W.BOOL,W.DWORD];k.OpenProcess.restype=W.HANDLE
    k.GetProcessTimes.argtypes=[W.HANDLE]+[C.POINTER(W.FILETIME)]*4;k.GetProcessTimes.restype=W.BOOL
    k.GetProcessId.argtypes=[W.HANDLE];k.GetProcessId.restype=W.DWORD
    def identity(child):
        assert child.poll() is None,'fixture process not live'
        h=k.OpenProcess(0x1000,False,child.pid);assert h,'cannot inspect fixture process identity'
        try:
            times=[W.FILETIME() for _ in range(4)]
            assert k.GetProcessId(h)==child.pid and k.GetProcessTimes(h,*map(C.byref,times)),'cannot read process creation time'
            assert child.poll() is None,'fixture exited during identity check'
            created=(times[0].dwHighDateTime<<32)|times[0].dwLowDateTime
            assert created>0
            return (child.pid,created)
        finally:k.CloseHandle(h)
    u.GetDlgItem.argtypes=[W.HWND,C.c_int];u.GetDlgItem.restype=W.HWND
    u.SendMessageTimeoutW.argtypes=[W.HWND,W.UINT,C.c_size_t,C.c_ssize_t,W.UINT,W.UINT,C.POINTER(C.c_size_t)];u.SendMessageTimeoutW.restype=C.c_ssize_t
    def send(h,msg,w=0,l=0):
        n=C.c_size_t();assert h and u.SendMessageTimeoutW(h,msg,w,l,3,1000,C.byref(n));return n.value
    def read(hwnd,id):
        buf=C.create_unicode_buffer(2050);send(u.GetDlgItem(hwnd,id),0xd,len(buf),C.addressof(buf));return buf.value
    def state(hwnd):return {'single':read(hwnd,103),'multi':read(hwnd,104),'checked':bool(send(u.GetDlgItem(hwnd,102),0xf0))}
    with tempfile.TemporaryDirectory(prefix='g6-uia-') as td:
        root=pathlib.Path(td);w=root/'w';cache=root/'cache';w.mkdir();cache.mkdir()
        pf=root/'plan.json';sf=root/'scope.json';bf=root/'bindings.json';gf=root/'goal.json'
        def write(f,x):f.write_text(json.dumps(x),encoding='utf8')
        def invoke(cmd,answers):
            t=time.perf_counter()
            p=subprocess.run(cmd,input=answers,capture_output=True,text=True,encoding='utf8',errors='replace',timeout=60)
            return dict(exit=p.returncode,rows=[json.loads(x) for x in p.stdout.splitlines() if x.strip()],stderr=p.stderr,ms=(time.perf_counter()-t)*1000)
        def inspect(steps):
            write(pf,{'version':1,'steps':steps})
            r=invoke([str(exe),str(w),'--execute','--trusted-workspace','--desktop','--plan',str(pf)],'y\n'*len(steps))
            assert r['exit']==0,r['stderr'];return [v['observation'] for v in r['rows'] if v.get('route')=='desktop'][-1]
        def start():
            name='Local\\OpenDiveG6-'+uuid.uuid4().hex;ev=k.CreateEventW(None,False,False,name);assert ev
            child=subprocess.Popen([str(fixture),'--fixture',name],stdout=subprocess.DEVNULL,stderr=subprocess.DEVNULL)
            try:
                for _ in range(30):
                    snap=inspect([{'type':'desktop_inspect'}])
                    found=[x for x in snap['windows'] if x['pid']==child.pid and x['name']=='OpenDive disposable UIA fixture']
                    if len(found)==1:break
                    time.sleep(.1)
                else:raise RuntimeError('fixture window absent')
                window=found[0];observed=inspect([{'type':'desktop_uia_observe','window':window}])
                selectors={}
                for id,role in [(103,50004),(104,50004),(102,50002)]:
                    matches=[c['target'] for c in observed['controls'] if c['target']['automation_id']==str(id) and c['target']['role']==role]
                    assert len(matches)==1
                    selectors[id]={x:matches[0][x] for x in ('role','automation_id','name')}
                assert all(c['target']['automation_id']!='106' for c in observed['controls'])
                return child,ev,window,selectors
            except BaseException:
                child.terminate();child.wait(timeout=5);k.CloseHandle(ev);raise
        def finish(child,ev):
            if child.poll() is None:child.terminate();child.wait(timeout=5)
            k.CloseHandle(ev)
        def call(op,*args,answers='y\n'):
            return invoke([str(exe),'skill','--trusted-desktop',op,str(w),str(cache),*map(str,args)],answers)
        if a.observed_denial:
            child,ev,window,sel=start()
            try:
                old=state(window['handle'])
                # Set a distinctive value through the actual native executor
                # to check that existing edit content does not go to cloud.
                write(sf,{k:window[k] for k in ('pid','class','name')})
                write(pf,[{'type':'set_value','selector':sel[103],'expected':old['single'],'value':'PRIVATE_EXISTING_DESKTOP_VALUE'}])
                seeded=call('train-auto',sf,pf,answers='y\n'*5)
                assert seeded['exit']==0,seeded['stderr']
                old=state(window['handle'])
                write(bf,{'intent':'Set the text to New Label','window':{k:window[k] for k in ('pid','class','name')},'learn':True})
                env=os.environ.copy();env.pop('OPENDIVE_API_KEY',None);env.pop('OPENDIVE_MODEL',None)
                cmd=[str(exe),'adaptive','--trusted-observed-desktop',str(w),str(cache),str(bf),'--cloud']
                # Cache, discovery, observation, deny exact network payload.
                r=subprocess.run(cmd,input='y\ny\ny\nn\n',text=True,encoding='utf8',errors='replace',capture_output=True,timeout=60,env=env)
                prefix='Send exact desktop intent and observed control metadata to OpenAI? '
                lines=[line for line in r.stderr.splitlines() if line.startswith(prefix)]
                payload=json.loads(lines[0][len(prefix):-6]) if len(lines)==1 and lines[0].endswith(' [y/N]') else {}
                controls=payload.get('controls',[])
                summary=dict(scope='actual UIA observation and model consent denial; no inference',
                    terminal_denial=r.returncode!=0 and 'desktop model consent denied' in r.stderr,
                    observed_edit=any(c['capability']=='edit' and c['selector']['automation_id']=='103' for c in controls),
                    observed_toggle=any(c['capability']=='toggle' and c['selector']['automation_id']=='102' for c in controls),
                    no_current_value=bool(payload) and 'PRIVATE_EXISTING_DESKTOP_VALUE' not in json.dumps(payload),
                    no_model_attempt='model_call_attempt' not in r.stdout,no_mutation=state(window['handle'])==old,
                    no_completion='adaptive_desktop_completed' not in r.stdout)
                (a.out/'summary.json').write_text(json.dumps(summary,indent=2),encoding='utf8')
                (a.out/'events.json').write_text(json.dumps(dict(stdout=r.stdout,stderr=r.stderr,exit=r.returncode),indent=2),encoding='utf8')
                print('G7_OBSERVED_DESKTOP_DENIAL '+json.dumps(summary),flush=True)
                if not all(v for k,v in summary.items() if k!='scope'):raise SystemExit(1)
            finally:finish(child,ev)
            return
        # Train two typed actions on a real process.
        child,ev,window,sel=start()
        train_identity=identity(child)
        try:
            write(sf,{k:window[k] for k in ('pid','class','name')})
            old=state(window['handle'])
            requests=[{'type':'set_value','selector':sel[103],'expected':old['single'],'value':'TRAIN_PRIVATE_A'},
                {'type':'toggle','selector':sel[102],'expected':old['checked'],'value':not old['checked']}]
            write(pf,requests)
            tr=call('train-auto',sf,pf,answers='y\n'*7)
            train_ok=tr['exit']==0 and tr['rows'][-1].get('learned') is True and state(window['handle'])==dict(old,single='TRAIN_PRIVATE_A',checked=not old['checked'])
            (a.out/'training.json').write_text(json.dumps(tr,indent=2),encoding='utf8')
            assert train_ok,tr['stderr']
        finally:finish(child,ev)
        # Reopen the fixture for each variant; changed variants carry a
        # missing primary selector and an explicitly permitted live control.
        # This simulates changed semantic identity, not a dynamic UI rename.
        results=[]
        for i in range(24):
            child,ev,window,sel=start()
            try:
                current_identity=identity(child)
                old=state(window['handle']);id=103 if i%2==0 else 104
                field='single' if id==103 else 'multi';value=f'REPLAY_PRIVATE_{i}'
                changed=i>=12
                primary=dict(sel[id],automation_id='absent_old_id') if changed else sel[id]
                alt=[sel[id]] if changed else []
                steps=[{'action':{'type':'set_value','selector':primary,'expected':old[field],'value':value},'alternatives':alt},
                    {'action':{'type':'toggle','selector':sel[102],'expected':old['checked'],'value':not old['checked']}}]
                request={'window':{k:window[k] for k in ('pid','class','name')},'steps':steps,'use_skills':True}
                def adaptive(req,answers='y\n'*6):
                    write(bf,req)
                    return invoke([str(exe),'adaptive','--trusted-desktop',str(w),str(cache),str(bf)],answers)
                controls={}
                if i==0:
                    import copy
                    missing=copy.deepcopy(request);missing['steps'][0]['action']['selector']['automation_id']='absent_old_id'
                    r=adaptive(missing);controls['missing_no_fallback']=r['exit']!=0 and state(window['handle'])==old
                    denied=copy.deepcopy(missing);denied['steps'][0]['alternatives']=[sel[id]]
                    r=adaptive(denied,'y\ny\ny\nn\n');controls['denied_fallback']=r['exit']!=0 and state(window['handle'])==old
                    stale=copy.deepcopy(denied);stale['steps'][0]['action']['expected']='definitely wrong'
                    r=adaptive(stale);controls['stale_fallback']=r['exit']!=0 and state(window['handle'])==old
                    duplicate=copy.deepcopy(denied);duplicate['steps'][0]['alternatives']=[sel[id],sel[id]]
                    r=adaptive(duplicate);controls['duplicate_rejected']=r['exit']!=0 and state(window['handle'])==old
                r=adaptive(request)
                expected=dict(old);expected[field]=value;expected['checked']=not old['checked']
                done=[x for x in r['rows'] if x.get('event')=='adaptive_desktop_completed']
                resolutions=[x for x in r['rows'] if x.get('event')=='desktop_selector_resolution']
                expected_requests=[dict(steps[0]['action'],selector=sel[id]),steps[1]['action']]
                ok=(r['exit']==0 and current_identity!=train_identity and identity(child)==current_identity and state(window['handle'])==expected
                    and len(done)==1 and done[0]['source']=='typed_desktop_skill' and done[0]['verified'] is True
                    and done[0]['requests']==expected_requests and len(resolutions)==2
                    and resolutions[0]['fallback']==changed and resolutions[1]['fallback'] is False
                    and len([x for x in r['rows'] if x.get('route')=='desktop_skill' and x.get('verified')])==2)
                row=dict(i=i,changed=changed,verified=ok,new_process=current_identity!=train_identity,training_identity=train_identity,replay_identity=current_identity,controls=controls,replay=r)
                results.append(row);print('G7_DESKTOP_TRIAL '+json.dumps(row),flush=True)
                with (a.out/'trials.jsonl').open('a',encoding='utf8') as f:print(json.dumps(row),file=f)
            finally:finish(child,ev)
        raw=b''.join(x.read_bytes() for x in cache.glob('*.skill'))
        privacy=all(x not in raw for x in (b'TRAIN_PRIVATE_',b'REPLAY_PRIVATE_',b'process_created',b'runtime',b'automation_id',b'OpenDive disposable UIA fixture'))
        summary=dict(scope='disposable UIA fixture; explicit absent selector variants, native mutation and Win32 oracle',training_verified=train_ok,
            normal_n=12,normal_pass=sum(r['verified'] for r in results if not r['changed']),
            changed_n=12,changed_pass=sum(r['verified'] for r in results if r['changed']),
            false_completion=sum(not r['verified'] and any(x.get('event')=='adaptive_desktop_completed' for x in r['replay']['rows']) for r in results),
            controls=results[0]['controls'],privacy=privacy)
        (a.out/'summary.json').write_text(json.dumps(summary,indent=2),encoding='utf8')
        print('G7_DESKTOP_ADAPTIVE '+json.dumps(summary),flush=True)
        if not all(r['verified'] for r in results) or not all(summary['controls'].values()) or not privacy:raise SystemExit(1)
if __name__=='__main__':main()
