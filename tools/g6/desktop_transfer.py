"""Real native desktop skill transfer across disposable process restarts.
Fresh PID and selector supplied; independent Win32 readback. No user apps.
"""
import argparse,ctypes as C,json,os,pathlib,subprocess,tempfile,time,uuid
from ctypes import wintypes as W

# This harness answers approvals itself. Plain piped input is refused by default.
os.environ.setdefault("OPENDIVE_SUPERVISED_STDIN", "1")
def main():
    p=argparse.ArgumentParser();p.add_argument('exe',type=pathlib.Path);p.add_argument('fixture',type=pathlib.Path);p.add_argument('out',type=pathlib.Path);a=p.parse_args()
    if os.name!='nt' or os.environ.get('GITHUB_ACTIONS')!='true':raise RuntimeError('hosted Windows CI only')
    exe=a.exe.resolve();fixture=a.fixture.resolve();a.out.mkdir(exist_ok=False,parents=True)
    k=C.WinDLL('kernel32',use_last_error=True);u=C.WinDLL('user32',use_last_error=True)
    k.CreateEventW.argtypes=[C.c_void_p,W.BOOL,W.BOOL,W.LPCWSTR];k.CreateEventW.restype=W.HANDLE
    k.CloseHandle.argtypes=[W.HANDLE]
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
        # Train three typed actions on a real process.
        child,ev,window,sel=start()
        train_pid=child.pid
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
        # Reopen app, use a different control, new state and new value.
        results=[]
        for i in range(8):
            child,ev,window,sel=start()
            try:
                write(sf,{k:window[k] for k in ('pid','class','name')})
                old=state(window['handle']);id=103 if i%2==0 else 104
                field='single' if id==103 else 'multi';value=f'REPLAY_PRIVATE_{i}'
                b={'s1_selector':json.dumps(sel[id]),'s1_expected':old[field],'s1_value':value,
                    's2_selector':json.dumps(sel[102]),'s2_expected':str(old['checked']).lower(),'s2_value':str(not old['checked']).lower()}
                write(bf,b);write(gf,{'operations':['desktop_set_value','desktop_toggle'],'slots':sorted(b)})
                found=call('resolve',gf,sf);handle=found['rows'][0].get('handle') if found['exit']==0 else None
                assert handle,found['stderr']
                # Wrong state, denied mutation and missing selector all fail
                # before the first mutation. No automatic retries.
                controls={}
                if i==0:
                    bad=dict(b,s1_expected='definitely wrong state');write(bf,bad)
                    r=call('replay-handle',sf,handle,bf,answers='y\n'*6);controls['stale_state']=r['exit']!=0 and state(window['handle'])==old
                    write(bf,b)
                    r=call('replay-handle',sf,handle,bf,answers='y\ny\ny\nn\n');controls['denial']=r['exit']!=0 and state(window['handle'])==old
                    write(bf,dict(b,s1_selector=json.dumps(dict(sel[id],automation_id='missing'))))
                    r=call('replay-handle',sf,handle,bf,answers='y\n'*6);controls['missing_selector']=r['exit']!=0 and state(window['handle'])==old
                    write(bf,b)
                r=call('replay-handle',sf,handle,bf,answers='y\n'*6)
                expected=dict(old);expected[field]=value;expected['checked']=not old['checked']
                ok=r['exit']==0 and child.pid!=train_pid and state(window['handle'])==expected and len([x for x in r['rows'] if x.get('route')=='desktop_skill' and x.get('verified')])==2
                row=dict(i=i,verified=ok,new_process=child.pid!=train_pid,controls=controls,replay=r)
                results.append(row);print('G6_DESKTOP_TRIAL '+json.dumps(row),flush=True)
            finally:finish(child,ev)
        raw=b''.join(x.read_bytes() for x in cache.glob('*.skill'))
        privacy=all(x not in raw for x in (b'TRAIN_PRIVATE_',b'REPLAY_PRIVATE_',b'process_created',b'runtime',b'automation_id',b'OpenDive disposable UIA fixture'))
        summary=dict(scope='disposable UIA fixture; actual native set/toggle across new processes',training_verified=train_ok,
            transfer_n=len(results),transfer_pass=sum(r['verified'] for r in results),
            controls=results[0]['controls'],privacy=privacy)
        (a.out/'summary.json').write_text(json.dumps(summary,indent=2),encoding='utf8')
        print('G6_DESKTOP_TRANSFER '+json.dumps(summary),flush=True)
        if not all(r['verified'] for r in results) or not all(summary['controls'].values()) or not privacy:raise SystemExit(1)
if __name__=='__main__':main()
