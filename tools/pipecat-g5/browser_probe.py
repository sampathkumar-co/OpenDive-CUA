"""Real Chromium/WebRTC virtual microphone probe, not physical acoustic evidence."""
import argparse
import json
import os
from pathlib import Path
import queue
import subprocess
import sys
import threading
import time
import wave
from baseline import pcm
from intent_score import score
from resource_probe import ResourceSampler

def main():
    p=argparse.ArgumentParser();p.add_argument('assets',type=Path);p.add_argument('output',type=Path);p.add_argument('fixtures',type=Path);a=p.parse_args()
    a.output.mkdir(exist_ok=False)
    wav=(a.output/'virtual-mic.wav').resolve()
    # Fixed generated utterances and silence. Does not inject remote playback
    # acoustically; no claim of echo rejection. Browser captures via its fake mic.
    # Use the recorded diagnostic Kokoro fixtures for a transport smoke test;
    # the old eSpeak recognition failures remain in the command stress suite.
    def fixture(name):
        with wave.open(str(a.fixtures/name),'rb') as f:
            if (f.getnchannels(),f.getsampwidth(),f.getframerate())!=(1,2,16000): raise ValueError('bad fixture format')
            return f.readframes(f.getnframes())
    raw=bytes(16000*2*6)+fixture('00-kokoro-source.wav')+bytes(16000*2*4)+fixture('04-kokoro-source.wav')+bytes(16000*2*6)
    with wave.open(str(wav),'wb') as w:w.setparams((1,2,16000,0,'NONE','not compressed'));w.writeframes(raw)
    env=os.environ.copy();env.update(OPENDIVE_PIPECAT_ASSETS=str(a.assets.resolve()),HF_HUB_OFFLINE='1',TRANSFORMERS_OFFLINE='1')
    proc=subprocess.Popen([sys.executable,'-E','-s',str(Path(__file__).with_name('live.py')),'--live-local-mic'],env=env,
        stdout=subprocess.PIPE,stderr=subprocess.PIPE,text=True,encoding='utf8',errors='replace')
    sampler=ResourceSampler(proc.pid);sampler.launch()
    links=queue.Queue();events=[];diagnostics=[]
    epoch=time.monotonic()
    def err():
        for line in proc.stderr:
            if line.startswith('G5_LOCAL_URL '):links.put(line.strip().split(' ',1)[1])
            else: diagnostics.append(line.strip())
    def out():
        for line in proc.stdout:events.append(dict(event=line.strip(),ms=(time.monotonic()-epoch)*1000))
    threads=[threading.Thread(target=f,daemon=True) for f in (err,out)]
    for t in threads:t.start()
    result=dict(scope='chromium_virtual_mic_local_webrtc_generated_audio',errors=[])
    try:
        from playwright.sync_api import sync_playwright
        url=links.get(timeout=30)
        sampler.set_phase('models_ready')
        with sync_playwright() as p:
            browser=p.chromium.launch(headless=True,args=['--use-fake-device-for-media-stream','--use-fake-ui-for-media-stream',
                '--use-file-for-fake-audio-capture='+str(wav)+'%noloop','--autoplay-policy=no-user-gesture-required'])
            page=browser.new_page()
            page.goto(url,wait_until='domcontentloaded')
            # Confirm access controls reject an unauthenticated offer.
            result['unauthorized_offer_status']=page.evaluate("fetch('/offer',{method:'POST',headers:{'Content-Type':'application/json'},body:'{}'}).then(r=>r.status)")
            sampler.set_phase('active_voice')
            page.click('#start')
            deadline=time.monotonic()+32
            while time.monotonic()<deadline:
                page.wait_for_timeout(100)
                if any(e['event']=='STOP' for e in events) or proc.poll() is not None:break
            result['voice_events_before_ui_stop']=list(events)
            result['browser_probe']=page.evaluate('window.probe')
            if proc.poll() is None and not any(e['event']=='STOP' for e in events):
                try:page.click('#stop',timeout=3000)
                except Exception:pass
            sampler.set_phase('shutdown')
            browser.close()
    except Exception as e:result['errors'].append(type(e).__name__)
    finally:
        try:proc.wait(timeout=10)
        except subprocess.TimeoutExpired:proc.kill();proc.wait()
        for t in threads:t.join(timeout=1)
        result['resources']=sampler.finish(a.output/'resources.json')
        print('G5_RUNTIME_RESOURCES '+json.dumps(result['resources']),flush=True)
        result['all_events']=events
        result['exit_code']=proc.returncode
        result['diagnostics']=diagnostics[-20:]
        request_events=[e['event'] for e in result.get('voice_events_before_ui_stop',[]) if e['event'].startswith('TEXT ')]
        result['command_ok'],result['actual_plan']=score('list files',request_events)
        result['semantic_stop_marker']='G5_SPOKEN_STOP_CONFIRMED' in diagnostics
        result['stop_observed_before_button']=any(e['event']=='STOP' for e in result.get('voice_events_before_ui_stop',[]))
        # STOP may be a fault/disconnect, so never equate this event with
        # confirmed semantic recognition without independent cause evidence.
        (a.output/'browser.json').write_text(json.dumps(result,indent=2))
        print('PIPECAT_BROWSER '+json.dumps({k:v for k,v in result.items() if k!='diagnostics'}),flush=True)
        if result.get('unauthorized_offer_status')!=403: raise RuntimeError('local access control not verified')
        if not result.get('command_ok') or result.get('browser_probe',{}).get('firstRemoteAudio') is None:
            raise RuntimeError('virtual voice command or output did not verify')
        if not result['semantic_stop_marker'] or not result['stop_observed_before_button']:
            raise RuntimeError('semantic spoken STOP not verified before UI fallback')
if __name__=='__main__':main()
