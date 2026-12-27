"""Actual G7 semantic-first visual locate on the reused G4 native fixture.
Independent native geometry, click-count and vision consent oracles.
"""
import argparse,ctypes as C,hashlib,json,os,subprocess,tempfile,time,traceback
from ctypes import wintypes as W
from pathlib import Path

# This harness answers approvals itself. Plain piped input is refused by default.
os.environ.setdefault("OPENDIVE_SUPERVISED_STDIN", "1")
def main():
    p=argparse.ArgumentParser();p.add_argument('exe',type=Path);p.add_argument('fixture',type=Path);p.add_argument('out',type=Path);p.add_argument('--physical-validation',action='store_true');a=p.parse_args()
    if os.name!='nt' or (os.environ.get('GITHUB_ACTIONS')!='true' and not a.physical_validation):raise RuntimeError('requires hosted Windows or explicit physical-validation opt-in')
    exe=a.exe.resolve();fixture=a.fixture.resolve();a.out.mkdir(exist_ok=False,parents=True)
    u=C.WinDLL('user32',use_last_error=True)
    u.GetForegroundWindow.restype=W.HWND
    u.SetForegroundWindow.argtypes=[W.HWND];u.SetForegroundWindow.restype=W.BOOL
    u.GetDpiForWindow.argtypes=[W.HWND];u.GetDpiForWindow.restype=W.UINT
    u.ClientToScreen.argtypes=[W.HWND,C.POINTER(W.POINT)];u.ClientToScreen.restype=W.BOOL
    u.SetThreadDpiAwarenessContext.argtypes=[W.HANDLE];u.SetThreadDpiAwarenessContext.restype=W.HANDLE
    u.SendMessageTimeoutW.argtypes=[W.HWND,W.UINT,C.c_size_t,C.c_ssize_t,W.UINT,W.UINT,C.POINTER(C.c_size_t)];u.SendMessageTimeoutW.restype=C.c_ssize_t
    def send(hwnd,msg):
        n=C.c_size_t();assert u.SendMessageTimeoutW(hwnd,msg,0,0,3,1000,C.byref(n));return n.value
    def call(cmd,answers):
        r=subprocess.run(cmd,input=answers,text=True,encoding='utf8',errors='replace',capture_output=True,timeout=60)
        return dict(exit=r.returncode,stderr=r.stderr,rows=[json.loads(x) for x in r.stdout.splitlines() if x.strip()])
    previous=u.SetThreadDpiAwarenessContext(C.c_void_p(-4));assert previous
    rows=[]
    try:
        with tempfile.TemporaryDirectory(prefix='g7-visual-') as td:
            root=Path(td);w=root/'workspace';w.mkdir();pf=root/'plan.json';rf=root/'request.json'
            pf.write_text(json.dumps({'version':1,'steps':[{'type':'desktop_inspect'}]}),encoding='utf8')
            for seed,case in enumerate(('unique','duplicate','missing','protected','semantic','disabled','denied','invoke','wrong_hit','denied_invoke','wrong_postcondition','vision_capture_denied','vision_send_denied','vision_semantic_skip','vision_ocr_skip','model_bind_invoke','model_bind_stale','model_bind_unactionable','model_bind_wrong_target','surface_invoke','surface_stale','surface_native_reject','surface_wrong_postcondition','surface_wrong_witness','auto_region_capture_denied','auto_region_send_denied','auto_witness_selected','auto_witness_missing','auto_region_conflict'),1701):
                mode=case if case in ('unique','duplicate','missing','protected') else 'witness invoke' if case.startswith('auto_witness_') else 'invoke surface' if case.startswith('surface_') else 'invoke' if case in ('invoke','wrong_hit','denied_invoke','wrong_postcondition') or case.startswith('model_bind_') else 'unique'
                child=subprocess.Popen([str(fixture),str(seed),'grounding',mode],stdout=subprocess.DEVNULL,stderr=subprocess.DEVNULL)
                row=dict(case=case,verified=False)
                try:
                    pf.write_text(json.dumps({'version':1,'steps':[{'type':'desktop_inspect'}]}),encoding='utf8')
                    time.sleep(.5)
                    for _ in range(10):
                        inv=call([str(exe),str(w),'--execute','--trusted-workspace','--desktop','--plan',str(pf)],'y\n')
                        assert inv['exit']==0,inv['stderr']
                        windows=[x for v in inv['rows'] if v.get('route')=='desktop' for x in v['observation']['windows'] if x['pid']==child.pid]
                        if len(windows)==1:break
                        time.sleep(.1)
                    else:raise RuntimeError('fixture window missing')
                    win=windows[0];hwnd=win['handle']
                    if u.GetForegroundWindow()!=hwnd:u.SetForegroundWindow(hwnd);time.sleep(.2)
                    assert u.GetForegroundWindow()==hwnd,'fixture is not foreground'
                    row['window_dpi']=u.GetDpiForWindow(hwnd);assert row['window_dpi']>0
                    assert send(hwnd,0x8000+83)==1
                    x=send(hwnd,0x8000+84)-1;assert x==80+(seed%5)*37
                    if mode.startswith('invoke'):
                        pf.write_text(json.dumps({'version':1,'steps':[{'type':'desktop_uia_observe','window':win}]}),encoding='utf8')
                        observed=call([str(exe),str(w),'--execute','--trusted-workspace','--desktop','--plan',str(pf)],'y\n')
                        assert observed['exit']==0,observed
                        controls=[c for v in observed['rows'] if v.get('route')=='desktop' for c in v['observation']['controls']]
                        def target(name):
                            choices=[c['target'] for c in controls if c['target']['name']==name]
                            assert len(choices)==1,choices
                            return choices[0]
                        if case.startswith('surface_'):
                            sx=send(hwnd,0x8000+88)-1;assert sx==620+(seed%5)*23
                            crop={'x':sx,'y':100,'width':80,'height':80}
                            if case=='surface_native_reject':crop={'x':100,'y':240,'width':100,'height':60}
                            capture={'window':win,'process_created':target('Apply')['process_created'],'region':crop}
                            def internal(kind,**fields):
                                result=call([str(exe),'--internal-action-worker'],json.dumps(dict(kind=kind,**fields)))
                                assert result['exit']==0 and len(result['rows'])==1,result
                                return result['rows'][0]
                            local=internal('visual_capture',capture=capture)['value']
                            evidence={'capture':capture,'source':local['source'],'image_sha256':hashlib.sha256(local['image']['png_base64'].encode()).hexdigest(),'proposal':{'status':'target','box':[250,250,750,750]}}
                            if case=='surface_stale':evidence['image_sha256']='0'*64
                            request={'evidence':evidence,'witness':target('Ready'),'expected':'Wrong' if case=='surface_wrong_witness' else 'Ready','value':'Never' if case=='surface_wrong_postcondition' else 'Done'}
                            executed=internal('surface_invoke',request=request)
                            row['worker_reply']=executed;row['click_count']=send(hwnd,0x8000+83)-1
                            if case=='surface_invoke':
                                assert executed.get('kind')=='value',executed
                                assert executed['value']['verified'] and executed['value']['root_hit_verified'] and executed['value']['witness_verified'] and not executed['value']['global_input_dispatched'],executed
                            else:assert executed.get('kind')=='error',executed
                            assert row['click_count']==(1 if case in ('surface_invoke','surface_wrong_postcondition') else 0),executed
                            row['verified']=True;row['synthetic_model_proposal']=True;row['actual_native_worker']=True
                        elif case.startswith('model_bind_'):
                            # Synthetic proposal from independent fixture geometry; no provider/model call.
                            # Exercise the actual native worker protocol, not the user consent broker.
                            crop={'x':70,'y':220,'width':240,'height':100}
                            if case=='model_bind_unactionable':crop={'x':10,'y':10,'width':40,'height':40}
                            capture={'window':win,'process_created':target('Apply')['process_created'],'region':crop}
                            def internal(kind,**fields):
                                result=call([str(exe),'--internal-action-worker'],json.dumps(dict(kind=kind,**fields)))
                                assert result['exit']==0 and len(result['rows'])==1,result
                                return result['rows'][0]
                            local=internal('visual_capture',capture=capture)['value']
                            evidence={'capture':capture,'source':local['source'],'image_sha256':hashlib.sha256(local['image']['png_base64'].encode()).hexdigest(),'proposal':{'status':'target','box':[250,250,750,750]}}
                            if case=='model_bind_stale':evidence['image_sha256']='0'*64
                            bound=internal('vision_bind',evidence=evidence);row['binding_reply']=bound
                            if case in ('model_bind_stale','model_bind_unactionable'):
                                assert bound.get('kind')=='error',bound
                                assert send(hwnd,0x8000+83)==1
                            else:
                                assert bound.get('kind')=='value',bound
                                assert bound['value']['target']==target('Apply'),bound
                                request={'evidence':evidence,'target':target('Cancel') if case=='model_bind_wrong_target' else bound['value']['target'],'witness':target('Ready'),'expected':'Ready','value':'Done'}
                                executed=internal('vision_invoke',request=request)
                                if case=='model_bind_wrong_target':assert executed.get('kind')=='error',executed
                                else:assert executed['value']['verified'] and executed['value']['witness_verified'] and not executed['value']['coordinate_input_dispatched'],executed
                                assert send(hwnd,0x8000+83)==(2 if case=='model_bind_invoke' else 1)
                            row['verified']=True
                            row['synthetic_model_proposal']=True
                            row['actual_native_worker']=True
                        else:
                            action={'type':'desktop_visual_invoke','request':{'target':target('Cancel' if case=='wrong_hit' else 'Apply'),'witness':target('Ready'),'query':'Apply','expected':'Ready','value':'Never' if case=='wrong_postcondition' else 'Done'}}
                            pf.write_text(json.dumps({'version':1,'steps':[action]}),encoding='utf8')
                            result=call([str(exe),str(w),'--execute','--trusted-workspace','--desktop','--plan',str(pf)],'n\n' if case=='denied_invoke' else 'y\n')
                            row['result']=result
                            events=[v for v in result['rows'] if v.get('route')=='desktop' and v.get('ok')]
                            if case=='invoke':
                                assert result['exit']==0 and len(events)==1,result
                                obs=events[0]['observation']
                                assert obs['verified'] and obs['native_hit_verified'] and obs['witness_verified'] and obs['input_dispatched'] and not obs['coordinate_input_dispatched'],obs
                            else:
                                assert result['exit']!=0 and not events,result
                            assert send(hwnd,0x8000+83)==(2 if case in ('invoke','wrong_postcondition') else 1),result
                            row['verified']=True
                    else:
                        req={'window':{k:win[k] for k in ('pid','class','name')},'query':'Absent' if case.startswith('auto_') or case in ('missing','vision_capture_denied','vision_send_denied') else 'Apply' if case in ('semantic','vision_semantic_skip') else 'Export',
                             'visual_fallback':case!='disabled'}
                        is_vision=case.startswith(('vision_','auto_'))
                        if case.startswith('auto_'):req['auto_region']=True
                        if case.startswith('vision_') or case=='auto_region_conflict':req['vision_region']={'x':20,'y':20,'width':200,'height':180}
                        if case.startswith('auto_witness_'):req['vision_invoke']={'expected':'Ready' if case=='auto_witness_selected' else 'Not present','value':'Done'}
                        rf.write_text(json.dumps(req),encoding='utf8')
                        args=[str(exe),'adaptive','--visual-locate',str(rf)]+(['--cloud'] if is_vision else [])
                        os.environ['OPENDIVE_VISION_MODEL']='fixture-model'
                        answers={'denied':'y\ny\nn\n','vision_capture_denied':'y\ny\ny\nn\n','vision_send_denied':'y\ny\ny\ny\nn\n','auto_region_capture_denied':'y\ny\ny\nn\n','auto_region_send_denied':'y\ny\ny\ny\nn\n','auto_witness_selected':'y\ny\ny\nn\n'}.get(case,'y\n'*3)
                        result=call(args,answers)
                        row['result']=result
                        located=[v for v in result['rows'] if v.get('event')=='locate_observation']
                        assert all(v.get('input_dispatched') is False and v.get('executable_target') is False and v.get('task_completed') is False for v in located)
                        if case.startswith('auto_'):
                            msg={'auto_region_capture_denied':'vision capture denied','auto_region_send_denied':'vision transmission denied','auto_witness_selected':'vision capture denied','auto_witness_missing':'independent native witness absent or ambiguous','auto_region_conflict':'exactly one region mode'}[case]
                            assert result['exit']!=0 and not located and msg in result['stderr'],result
                            if case in ('auto_region_capture_denied','auto_region_send_denied','auto_witness_selected'):assert 'entire selected window' in result['stderr'],result
                            if case=='auto_region_send_denied':assert 'whole selected window' in result['stderr'],result
                            selected=[v for v in result['rows'] if v.get('event')=='vision_witness_selected']
                            if case=='auto_witness_selected':assert len(selected)==1 and selected[0]['mode']=='unique_precondition' and selected[0]['target']['name']=='Ready',result
                            else:assert not selected,result
                        elif case in ('protected','disabled','denied','vision_capture_denied','vision_send_denied'):
                            msg={'protected':'protected or unverified capture policy','disabled':'visual fallback not enabled','denied':'visual observation denied','vision_capture_denied':'vision capture denied','vision_send_denied':'vision transmission denied'}[case]
                            assert result['exit']!=0 and not located and msg in result['stderr'],result
                        elif case in ('semantic','vision_semantic_skip'):
                            assert result['exit']==0 and len(located)==1 and located[0]['route']=='semantic' and located[0]['status']=='unique_proposal_requires_review',result
                        else:
                            assert result['exit']==0 and len(located)==1 and located[0]['route']=='visual_ocr',result
                            assert any(v.get('event')=='semantic_miss' for v in result['rows'])
                            obs=located[0]['observation'];n={'unique':1,'duplicate':2,'missing':0,'vision_ocr_skip':1}[case]
                            assert len(obs['candidates'])==n and obs['authorization']=='proposal_only' and not obs['input_dispatched'] and not obs['executable_target'] and not obs['transcript_returned'],obs
                            assert not any(k in obs for k in ('pixels','words','image'))
                            origin=W.POINT(0,0);assert u.ClientToScreen(hwnd,C.byref(origin))
                            centers=sorted([(obs['source']['x']+b['x']+b['width']//2,obs['source']['y']+b['y']+b['height']//2) for b in obs['candidates']],key=lambda p:p[1])
                            for (cx,cy),y in zip(centers,[60,120]):
                                assert origin.x+x<=cx<=origin.x+x+180 and origin.y+y<=cy<=origin.y+y+50,(centers,x,origin.x,origin.y)
                            row.update(candidates=n,capture_us=obs['capture_us'],perception_us=obs['perception_us'])
                        assert not any(v.get('event')=='model_call_attempt' for v in result['rows'])
                        assert 'png_base64' not in json.dumps(result)
                        assert send(hwnd,0x8000+83)==1
                        row['verified']=True
                except Exception as ex:row['error']=repr(ex)[:2000];row['traceback']=traceback.format_exc(limit=3)[-2000:]
                finally:
                    if child.poll() is None:child.terminate();child.wait(timeout=5)
                rows.append(row);print('G7_VISUAL_LOCATE_TRIAL '+json.dumps(row),flush=True)
    finally:u.SetThreadDpiAwarenessContext(previous)
    summary=dict(environment='physical_windows' if a.physical_validation else 'hosted_windows',scope='reused G4 native fixture, observation and visual-backed typed native invoke',planned=len(rows),verified=sum(x['verified'] for x in rows),qualification=False)
    (a.out/'trials.json').write_text(json.dumps(rows,indent=2),encoding='utf8')
    (a.out/'summary.json').write_text(json.dumps(summary,indent=2),encoding='utf8')
    print('G7_VISUAL_LOCATE '+json.dumps(summary),flush=True)
    if not all(x['verified'] for x in rows):raise SystemExit(1)
if __name__=='__main__':main()
