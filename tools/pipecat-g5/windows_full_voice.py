"""Actual Windows Rust broker + local voice sidecar + Chromium virtual mic.

Disposable hosted runner only. Generated speech, no physical acoustic claim.
No model API, no real workspace. Approval is exercised through actual CLI stdin.
"""
import argparse,json,os,queue,subprocess,sys,tempfile,threading,time,wave
from pathlib import Path

sys.path.insert(0,str(Path(__file__).resolve().parents[1]/'windows-g5'))
from g5_fixture import Fixture,require_ci
from playwright.sync_api import sync_playwright

def fixture(path):
    with wave.open(str(path),'rb') as f:
        if (f.getnchannels(),f.getsampwidth(),f.getframerate())!=(1,2,16000):
            raise ValueError('bad fixture format')
        return f.readframes(f.getnframes())

def run(exe,assets,fixtures,out,scenario):
    result={'scenario':scenario,'scope':'windows_production_broker_local_webrtc_virtual_mic','errors':[]}
    out.mkdir(exist_ok=False)
    wav=(out/'mic.wav').resolve()
    raw=bytes(192000)+fixture(fixtures/'00-kokoro-source.wav')+bytes(128000)
    if scenario=='spoken_stop':raw+=fixture(fixtures/'04-kokoro-source.wav')
    raw+=bytes(192000)
    with wave.open(str(wav),'wb') as f:
        f.setparams((1,2,16000,0,'NONE','not compressed'));f.writeframes(raw)
    with tempfile.TemporaryDirectory(prefix='g5-duplex-',dir=os.environ['RUNNER_TEMP']) as tmp:
        root=Path(tmp);workspace=root/'workspace';workspace.mkdir()
        (workspace/'notes.txt').write_text('unchanged fixture',encoding='utf8')
        fixture_scope=Fixture(root,workspace,exe)
        proc=None;threads=[];events=[];diagnostics=[];urls=queue.Queue();approval=threading.Event()
        epoch=time.monotonic()
        try:
            # Reuse the same AppContainer fixture as existing broker tests.
            fixture_scope.provision_read()
            env=os.environ.copy()
            env.update(OPENDIVE_PIPECAT_ASSETS=str(assets.resolve()),HF_HUB_OFFLINE='1',TRANSFORMERS_OFFLINE='1')
            env.pop('OPENDIVE_API_KEY',None);env.pop('OPENAI_API_KEY',None)
            proc=subprocess.Popen([str(fixture_scope.exe),str(workspace),'--execute','--isolated',
                '--voice-helper',str(Path(sys.executable).resolve()),'--voice-script',
                str(Path(__file__).with_name('live.py').resolve())],env=env,
                stdin=subprocess.PIPE,stdout=subprocess.PIPE,stderr=subprocess.PIPE,
                text=True,encoding='utf8',errors='replace')
            def stderr():
                for line in proc.stderr:
                    line=line.strip()
                    if line.startswith('G5_LOCAL_URL '):urls.put(line.split(' ',1)[1]);continue
                    diagnostics.append(dict(text=line,ms=(time.monotonic()-epoch)*1000))
                    if 'Approve exact action?' in line:approval.set()
            def stdout():
                for line in proc.stdout:
                    try:row=json.loads(line)
                    except ValueError:row={'malformed_output':True}
                    events.append(dict(row=row,ms=(time.monotonic()-epoch)*1000))
            threads=[threading.Thread(target=f,daemon=True) for f in (stderr,stdout)]
            for t in threads:t.start()
            url=urls.get(timeout=60)
            with sync_playwright() as p:
                browser=p.chromium.launch(headless=True,args=['--use-fake-device-for-media-stream',
                    '--use-fake-ui-for-media-stream','--use-file-for-fake-audio-capture='+str(wav)+'%noloop',
                    '--autoplay-policy=no-user-gesture-required'])
                page=browser.new_page()
                page.goto(url,wait_until='domcontentloaded')
                result['unauthorized_offer']=page.evaluate("fetch('/offer',{method:'POST',headers:{'Content-Type':'application/json'},body:'{}'}).then(r=>r.status)")
                page.click('#start')
                deadline=time.monotonic()+40
                answered=False
                while time.monotonic()<deadline:
                    page.wait_for_timeout(100)
                    if approval.is_set() and scenario!='spoken_stop' and not answered and proc.poll() is None:
                        proc.stdin.write('y\n' if scenario=='approve' else 'n\n');proc.stdin.flush()
                        answered=True
                    if proc.poll() is not None:break
                result['before_ui_stop_exit']=proc.poll()
                result['approval_seen']=approval.is_set()
                result['answered']=answered
                result['browser']=page.evaluate('window.probe')
                if proc.poll() is None:
                    try:page.click('#stop',timeout=3000)
                    except Exception:pass
                browser.close()
        except Exception as e:
            result['errors'].append(type(e).__name__+': '+str(e)[:300])
        finally:
            if proc is not None:
                try:proc.wait(timeout=10)
                except subprocess.TimeoutExpired:proc.kill();proc.wait()
                for t in threads:t.join(timeout=3)
                result['exit']=proc.returncode
            fixture_scope.close()
            result['events']=events
            result['diagnostics']=diagnostics[-30:]
            result['unchanged']=(workspace/'notes.txt').read_text(encoding='utf8')=='unchanged fixture'
            result['spoken_stop']=any(x['text']=='G5_SPOKEN_STOP_CONFIRMED' for x in diagnostics)
            result['plan_ok']=any(x['row'].get('plan')=={'version':1,'steps':[{'type':'list','path':'.'}]} for x in events)
            actions=[x['row'] for x in events if 'step' in x['row']]
            result['action_count']=len(actions)
            result['verified_list']=len(actions)==1 and actions[0].get('ok') is True and actions[0].get('observation',{}).get('entries')==['notes.txt']
            common=(not result['errors'] and result.get('unauthorized_offer')==403 and
                    result.get('approval_seen') and result['plan_ok'] and result['unchanged'] and
                    result.get('before_ui_stop_exit') is not None)
            if scenario=='approve':
                result['passed']=bool(common and result.get('answered') and result['exit']==0 and result['verified_list'])
            elif scenario=='deny':
                result['passed']=bool(common and result.get('answered') and result['exit']!=0 and not actions)
            else:
                result['passed']=bool(common and not result.get('answered') and result['exit']!=0 and not actions
                    and result['spoken_stop'] and result.get('browser',{}).get('firstRemoteAudio') is not None)
            (out/'result.json').write_text(json.dumps(result,indent=2),encoding='utf8')
            print('G5_FULL_VOICE '+json.dumps({k:v for k,v in result.items() if k!='diagnostics'}),flush=True)
    return result['passed']

def main():
    require_ci()
    p=argparse.ArgumentParser()
    for arg in ('exe','assets','fixtures','out'):p.add_argument(arg,type=Path)
    a=p.parse_args();a.out.mkdir(exist_ok=False)
    results=[run(a.exe.resolve(),a.assets,a.fixtures,a.out/scenario,scenario)
        for scenario in ('approve','deny','spoken_stop')]
    if not all(results):raise RuntimeError('complete voice/broker regression failed')
if __name__=='__main__':main()
