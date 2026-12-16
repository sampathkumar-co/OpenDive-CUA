"""Paced generated speech through actual DTLN/Vosk session; no physical endpoints.
Fixed development probes, not a replacement for the 100 human trials.
"""
import argparse
import hashlib
import json
import math
import os
import tempfile
import wave
from pathlib import Path
import subprocess
import time
import numpy as np
from g57_dtln import DTLN
from g5_session import Session,SR,HOP

CASES=(('list files','list files'),('show files','show files'),
       ('read file notes dot txt','read file notes dot txt'),
       ('check if notes dot txt exists','check if notes dot txt exists'))

def utterance(phrase,rate,backend='espeak'):
    # Entire waveform retained; onset and end indices used only by the scorer.
    if backend=='windows_sapi':
        if os.name!='nt': raise ValueError('Windows SAPI only on Windows')
        with tempfile.TemporaryDirectory(prefix='g5-generated-speech-') as td:
            path=Path(td)/'synthetic.wav'
            env=os.environ.copy();env.update(G5_GENERATED_TEXT=phrase,G5_GENERATED_WAV=str(path),G5_GENERATED_RATE=str({145:-2,165:0,185:2}[rate]))
            script=r"""$ErrorActionPreference='Stop'; Add-Type -AssemblyName System.Speech; $s=New-Object System.Speech.Synthesis.SpeechSynthesizer; try {
$s.Rate=[int]$env:G5_GENERATED_RATE; $fmt=New-Object System.Speech.AudioFormat.SpeechAudioFormatInfo(16000,[System.Speech.AudioFormat.AudioBitsPerSample]::Sixteen,[System.Speech.AudioFormat.AudioChannel]::Mono);
$s.SetOutputToWaveFile($env:G5_GENERATED_WAV,$fmt); $s.Speak($env:G5_GENERATED_TEXT); $s.SetOutputToNull()
} finally {$s.Dispose()}"""
            subprocess.run(['powershell.exe','-NoProfile','-NonInteractive','-Command',script],env=env,check=True,capture_output=True,timeout=30)
            with wave.open(str(path),'rb') as w:
                if (w.getnchannels(),w.getsampwidth(),w.getframerate())!=(1,2,SR):raise ValueError('unexpected generated speech format')
                x=np.frombuffer(w.readframes(w.getnframes()),dtype='<i2').astype(np.float32)/32768
    else:
        wav=subprocess.run(['espeak-ng','-v','en-us','-s',str(rate),'--stdout',phrase],
                           check=True,stdout=subprocess.PIPE,stderr=subprocess.PIPE).stdout
        pcm=subprocess.run(['ffmpeg','-v','error','-i','pipe:0','-f','f32le','-ac','1','-ar',str(SR),'pipe:1'],
                           input=wav,check=True,stdout=subprocess.PIPE,stderr=subprocess.PIPE).stdout
        x=np.frombuffer(pcm,dtype='<f4').copy()
    audible=np.flatnonzero(np.abs(x)>.01)
    if not len(audible): raise ValueError('empty synthetic speech')
    return x,int(audible[0]),int(audible[-1])+1

def run(model,asr,phrase,expected,rate,mode,backend='espeak'):
    import vosk
    request,_,request_end=utterance(phrase,rate,backend)
    stop,stop_begin,_=utterance('stop now',rate,backend)
    reply,_,_=utterance('Your request was received. Review the exact action in the console before proceeding. The task is awaiting your approval.',145,backend)
    reply=reply[:5*SR]
    rec=vosk.KaldiRecognizer(asr,SR)
    events=[]; positions=[]; first_audio=None; scheduled_stop=None; stop_at=None
    epoch=time.perf_counter()
    def emit(event):
        events.append(dict(event=event,ms=(time.perf_counter()-epoch)*1000))
    session=Session(model.stream(),rec,reply,emit)
    # Simulate causal 32-ms echo path and 16-ms ADC/DAC clock offset.
    past=[np.zeros(HOP,np.float32) for _ in range(6)]
    start_request=SR//2
    max_seconds=12
    rng=np.random.default_rng(713)
    output_quiet=None
    max_lag=0
    for pos in range(0,max_seconds*SR,HOP):
        due=epoch+(pos+HOP)/SR
        time.sleep(max(0,due-time.perf_counter()))
        max_lag=max(max_lag,(time.perf_counter()-due)*1000)
        output=session.render()
        if first_audio is None and np.max(np.abs(output))>.01:
            first_audio=pos+int(np.flatnonzero(np.abs(output)>.01)[0])
            if mode=='interrupt':
                scheduled_stop=math.ceil((pos+SR//5)/HOP)*HOP
                stop_at=scheduled_stop+stop_begin
        mic=rng.normal(0,.001,HOP).astype(np.float32)+past.pop(0)*.35
        past.append(output.copy())
        for data,start in ((request,start_request),(stop,scheduled_stop)):
            if start is None: continue
            a=max(pos,start);b=min(pos+HOP,start+len(data))
            if b>a: mic[a-pos:b-pos]+=data[a-start:b-start]*.6
        if session.stopped.is_set():
            output_quiet=pos
            break
        t=10+pos/SR
        session.feed(t-.016,t,np.clip(mic,-1,1),output)
    # Do not call stop() to turn a timeout into recognized speech.
    texts=[e for e in events if e['event'].startswith('TEXT ')]
    stops=[e for e in events if e['event']=='STOP']
    command_ok=len(texts)==1 and texts[0]['event']=='TEXT '+expected
    response=None if first_audio is None else (first_audio-start_request-request_end)/16
    interruption=None if stop_at is None or not stops else stops[0]['ms']-stop_at/16
    quiet=None if output_quiet is None or stop_at is None else (output_quiet-stop_at)/16
    return dict(phrase=phrase,rate=rate,mode=mode,scope='paced_generated_pcm_no_hardware',speech_backend=backend,
                expected=expected,events=events,command_ok=command_ok,response_sample_ms=response,
                stop_event_wall_ms=interruption,software_output_quiet_ms=quiet,
                false_stop=bool(stops) and (stop_at is None or interruption<0),
                max_feed_lag_ms=max_lag,request_sha256=hashlib.sha256(request.tobytes()).hexdigest(),
                stop_sha256=hashlib.sha256(stop.tobytes()).hexdigest(),
                reply_sha256=hashlib.sha256(reply.tobytes()).hexdigest())

def main():
    p=argparse.ArgumentParser();p.add_argument('model',type=Path);p.add_argument('vosk',type=Path);p.add_argument('output',type=Path);p.add_argument('--windows-sapi',action='store_true')
    a=p.parse_args()
    import vosk
    vosk.SetLogLevel(-1)
    model=DTLN(a.model);asr=vosk.Model(str(a.vosk))
    a.output.mkdir(exist_ok=False)
    rows=[]
    with (a.output/'paced.jsonl').open('x') as f:
        for phrase,expected in CASES:
            for rate,mode in ((145,'interrupt'),(185,'interrupt'),(165,'echo_only')):
                row=run(model,asr,phrase,expected,rate,mode,'windows_sapi' if a.windows_sapi else 'espeak')
                rows.append(row)
                print(json.dumps(row),file=f,flush=True)
    positive=[r for r in rows if r['mode']=='interrupt']
    summary=dict(scope='development_only_generated_audio',speech_backend='windows_sapi' if a.windows_sapi else 'espeak',trials=len(rows),
                 command_correct=sum(r['command_ok'] for r in rows),
                 timely_responses=sum(r['response_sample_ms'] is not None and 0<=r['response_sample_ms']<=800 for r in rows),
                 stops_confirmed=sum(r['stop_event_wall_ms'] is not None and r['stop_event_wall_ms']>=0 for r in positive),
                 timely_stop_and_quiet=sum(r['stop_event_wall_ms'] is not None and 0<=r['stop_event_wall_ms']<=250 and r['software_output_quiet_ms'] is not None and 0<=r['software_output_quiet_ms']<=250 for r in positive),
                 stop_trials=len(positive),false_stops=sum(r['false_stop'] for r in rows))
    (a.output/'summary.json').write_text(json.dumps(summary,indent=2))
    print('G5_PACED_RUNTIME '+json.dumps(summary),flush=True)
if __name__=='__main__':main()
