"""Offline-only two-stage stop replay. No desktop, live mic, network or action APIs."""
import json
import time
import zipfile
from pathlib import Path

import numpy as np
import g51
import g5_holdout as audit
from g51_diagnostic import context
from g53 import synth

SR = 16000
FRAME = 320
OUT = Path('g54-output')
TERMINAL = frozenset(('stop', 'cancel', 'stop now', 'stop opendive', 'cancel task'))


class Onset:
    """Causal band energy relative to the recent background. No reference labels."""
    def __init__(self):
        self.window = np.hanning(FRAME)
        self.previous = []
        self.votes = 0
        self.quiet = 0
        self.paused = False

    def feed(self, x):
        spec = np.abs(np.fft.rfft(x * self.window))**2
        bands = spec[1:].reshape(8, 20).mean(axis=1)
        # Suppress digital silence. Use a robust trailing noise estimate.
        if self.previous:
            floor = np.maximum(np.median(self.previous,axis=0), .0001)
            # A 6 dB rise across two bands, or a strong isolated onset.
            active = np.count_nonzero(bands >= 4*floor)>=2 or np.max(bands/floor)>=16
        else:
            active = False
        active = bool(active and np.mean(x*x) > .003**2)
        if not active or not self.previous:
            self.previous = self.previous[-24:] + [bands]
        self.votes = ((self.votes << 1) | int(active)) & 7
        self.quiet = 0 if active else self.quiet + 1
        self.paused |= self.votes.bit_count() >= 2


def replay(pcm, rec, paced=False, bounded=False):
    if len(pcm)%640 or not pcm:
        raise ValueError('unaligned stream')
    onset = Onset()
    pause = decision = wall_pause = wall_decision = None
    reason = text = None
    max_drift = 0.
    epoch = time.perf_counter()
    for pos in range(0,len(pcm),640):
        end = pos//2 + FRAME
        if paced:
            due = epoch + end/SR
            time.sleep(max(0,due-time.perf_counter()))
            max_drift = max(max_drift, (time.perf_counter()-due)*1000)
        block = pcm[pos:pos+640]
        onset.feed(np.frombuffer(block,dtype='<i2').astype(np.float32)/32768)
        if pause is None and onset.paused:
            pause = end
            if paced:
                wall_pause = (time.perf_counter()-epoch)*1000
        # Recognizer gets the entire utterance, including any leading negation.
        # First final closes this decision. No partial transcript authorizes anything.
        if decision is None:
            if rec.AcceptWaveform(block):
                result = rec.Result()
                reason = 'native'
            elif bounded and onset.paused and onset.quiet>=16:
                result = rec.FinalResult()
                reason = 'silence'
            else:
                continue
            text = json.loads(result)['text'].lower().strip()
            decision = end
            if paced:
                wall_decision = (time.perf_counter()-epoch)*1000
    # Never force a final because the file ended. No automatic resumption.
    confirmed = bool(text in TERMINAL and pause is not None and pause<=decision)
    return dict(pause=pause,decision=decision,transcript=text,reason=reason,
                confirmed=confirmed,wall_pause=wall_pause,wall_decision=wall_decision,
                max_drift=max_drift if paced else None)


def stats(rows):
    for route in ('near','webrtc','paced','synthetic'):
        for mode in ('native','bounded'):
            for kind in sorted({r['kind'] for r in rows if r['route']==route}):
                sub=[r for r in rows if r['route']==route and r['kind']==kind]
                arms=[r[mode] for r in sub]
                counts=dict(n=len(sub),paused=sum(a['pause'] is not None for a in arms),
                            confirmed=sum(a['confirmed'] for a in arms),
                            no_final=sum(a['decision'] is None for a in arms))
                if kind in ('stop','other','positive'):
                    counts['exact']=sum(a['transcript']==r['expected'] for r,a in zip(sub,arms))
                if kind=='stop':
                    for event,limit,name in [('pause',250,'pause250'),('decision',250,'confirm250'),
                                             ('decision',1200,'confirm1200')]:
                        times=[]
                        for r,a in zip(sub,arms):
                            if a[event] is None or a[event]<r['onset']:
                                continue
                            if event=='decision' and (not a['confirmed'] or a['transcript']!='stop' or a['pause']<r['onset']):
                                continue
                            t=a['wall_'+event] if route=='paced' else a[event]/16
                            times.append(t-r['onset']/16)
                        counts[name]=sum(0<=v<=limit for v in times)
                yield dict(route=route,mode=mode,kind=kind,**counts)


def main():
    import vosk
    vosk.SetLogLevel(-1)
    model=vosk.Model('vosk-model-small-en-us-0.15')
    OUT.mkdir()
    prior={(r['route'],r['index'],r['kind']):r for part in Path('research/g52').glob('part-*.jsonl')
           for r in map(json.loads,part.read_text().splitlines()) if not r['paced']}
    archive=Path('mini.zip')
    manifest=json.loads(Path('research/g5-audit-a/manifest.json').read_text())
    if len(prior)!=720 or audit.digest(archive.read_bytes())!=manifest['archive']:
        raise ValueError('wrong references')
    clean=g51.load_filter(Path('g51.so'))
    rows=[]
    with zipfile.ZipFile(archive) as z,(OUT/'rows.jsonl').open('x') as log:
        def measure(pcm,route,**fields):
            row=dict(route=route,pcm_sha256=audit.digest(pcm),**fields)
            for mode in (('native','bounded') if len(rows)%2==0 else ('bounded','native')):
                row[mode]=replay(pcm,vosk.KaldiRecognizer(model,SR),route=='paced',mode=='bounded')
            if row['native']['pause']!=row['bounded']['pause']:
                raise ValueError('pause mismatch')
            print(json.dumps(row),file=log,flush=True)
            rows.append(row)
        for c in manifest['cases']:
            i=c['index']
            noise,_,_=context(z,c,manifest['cases'][(i+1)%120]['render'])
            for kind,render,mic,start in g51.frames(z,c):
                if kind=='negative':
                    bg=mic
                for name,signal in [('near',noise+(mic-bg)),('webrtc',clean(render,mic))]:
                    pcm=(np.clip(signal,-1,1)*32767).astype('<i2').tobytes()
                    old=prior[name,i,kind]
                    if audit.digest(pcm)!=old['pcm_sha256'] or old['onset']!=start:
                        raise ValueError('recording mismatch')
                    fields=dict(index=i,kind=kind,onset=start,expected=old['expected'],
                                quiet=c['quiet'],room=c['room'])
                    measure(pcm,name,**fields)
                    if i<12 and name=='webrtc' and kind=='stop':
                        measure(pcm,'paced',**fields)
            if i%20==19:
                print('Complete cases',i+1,flush=True)
        for voice,kind,phrase,pcm in synth():
            measure(pcm+bytes(-len(pcm)%640),'synthetic',kind=kind,expected=phrase,voice=voice)
    if len(rows)!=792:
        raise ValueError('incomplete run')
    summary=list(stats(rows))
    (OUT/'summary.json').write_text(json.dumps(summary,indent=2))
    for x in summary:
        print('G54_RESULT',json.dumps(x))

if __name__=='__main__':
    main()
