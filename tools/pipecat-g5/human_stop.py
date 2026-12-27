"""Public human STOP probe: fixed test split, unchanged Base INT8, no worker actions.

This is a software speech benchmark, not acoustic duplex qualification.
The onset proxy is source sample zero, not annotated human speech onset.
"""
import argparse, asyncio, hashlib, json, math, re, subprocess, tarfile, time
from pathlib import Path
import numpy as np
from bridge import Bridge, normalize, STOP_WORDS
from diagnose_stt import decode, write_wav
from prepare_assets import sha

SR=16000
HOP=320*2
LABELS=('down','go','left','no','off','on','right','up','yes')
SEED='opendive-g5-human-stop-v1'
def key(s):return hashlib.sha256((SEED+':'+s).encode()).hexdigest()
def save(p,x):p.write_text(json.dumps(x,indent=2),encoding='utf8')
def freeze(archive,out):
    out.mkdir(exist_ok=False)
    with tarfile.open(archive,'r:gz') as tar:
        groups={}
        for m in tar.getmembers():
            path=Path(m.name)
            if m.isfile() and path.suffix.lower()=='.wav' and path.parent.name in (*LABELS,'stop'):
                speaker=path.stem.split('_nohash_')[0]
                groups.setdefault(path.parent.name,[]).append((m,speaker))
        selected=[]
        # One utterance per speaker within each label; hash order fixed before testing.
        for label,n in [('stop',100),*((x,12) for x in LABELS)]:
            seen=set(); count=0
            for m,speaker in sorted(groups.get(label,[]),key=lambda x:key(x[0].name)):
                if speaker in seen:continue
                raw=subprocess.run(['ffmpeg','-v','error','-i','pipe:0','-f','s16le','-ar','16000','-ac','1','pipe:1'],
                    input=tar.extractfile(m).read(),stdout=subprocess.PIPE,check=True).stdout
                if not raw or len(raw)%2:raise RuntimeError('invalid source')
                ident=f'{label}-{count:03d}'
                write_wav(out/(ident+'.wav'),raw)
                selected.append(dict(id=ident,label=label,speaker=speaker,source=m.name,
                    pcm_sha256=hashlib.sha256(raw).hexdigest(),duration_ms=len(raw)/32))
                seen.add(speaker);count+=1
                if count==n:break
            if count!=n:raise RuntimeError(f'insufficient distinct speakers for {label}: {count}/{n}')
    # Fixed paced subset: 24 stops, four from each negative category.
    for r in selected:r['paced']=int(r['id'].rsplit('-',1)[1])<(24 if r['label']=='stop' else 4)
    save(out/'manifest.json',dict(source='Google Speech Commands v0.02 official test archive',
        license='CC BY 4.0',archive_sha256=sha(archive),seed=SEED,rows=selected))
    print('G5_HUMAN_STOP_FROZEN '+json.dumps(dict(total=len(selected),stop=100,negative=108,
        paced=sum(r['paced'] for r in selected))),flush=True)
def load(folder,row):
    import wave
    with wave.open(str(folder/(row['id']+'.wav')),'rb') as f:
        if (f.getnchannels(),f.getsampwidth(),f.getframerate())!=(1,2,SR):raise ValueError('unexpected format')
        raw=f.readframes(f.getnframes())
    if hashlib.sha256(raw).hexdigest()!=row['pcm_sha256']:raise ValueError('source hash changed')
    return raw
def nearest95(values):
    return sorted(values)[math.ceil(.95*len(values))-1] if values else None
def summary(rows):
    pos=[r for r in rows if r['label']=='stop'];neg=[r for r in rows if r['label']!='stop']
    return dict(n=len(rows),stop_n=len(pos),recognized_stop=sum(r['stop'] for r in pos),
        negative_n=len(neg),false_stops=sum(r['stop'] for r in neg),
        wrong_or_missing=sum(not r['stop'] for r in pos),
        errors=sum(bool(r.get('error')) for r in rows),
        by_label={x:dict(n=sum(r['label']==x for r in rows),stop=sum(r['label']==x and r['stop'] for r in rows))
                  for x in ('stop',*LABELS)})
def direct(assets,folder,out):
    from faster_whisper import WhisperModel
    out.mkdir(exist_ok=False)
    model=WhisperModel(str((assets/'whisper').resolve()),device='cpu',compute_type='int8',cpu_threads=2,num_workers=1)
    decode(model,bytes(32000),language='en',hotwords=None,initial_prompt=None)
    rows=[]
    for r in json.loads((folder/'manifest.json').read_text())['rows']:
        d=decode(model,load(folder,r)+bytes(16000),language='en',hotwords=None,initial_prompt=None)
        row=dict(r,transcript=d['text'],stop=normalize(d['text']) in STOP_WORDS,inference_ms=d['elapsed_ms'],segments=d['segments'])
        rows.append(row)
        with (out/'direct.jsonl').open('a',encoding='utf8') as f:print(json.dumps(row),file=f)
    report=summary(rows);report['inference_p95_ms']=nearest95([r['inference_ms'] for r in rows])
    save(out/'direct-summary.json',report)
    print('G5_HUMAN_STOP_DIRECT '+json.dumps(report),flush=True)

async def trial(assets,raw,profile='baseline',barge=False):
    from pipecat.frames.frames import InputAudioRawFrame,TranscriptionFrame,Frame,VADUserStartedSpeakingFrame,InterruptionFrame
    from pipecat.tests.utils import run_test,SleepFrame
    from pipecat.pipeline.worker import PipelineParams
    from pipecat.pipeline.pipeline import Pipeline
    from pipecat.processors.frame_processor import FrameProcessor,FrameDirection
    from voice_pipeline import vad_for_profile,EarlyBargeIn,ProtocolProcessor
    from pipecat.processors.audio.vad_processor import VADProcessor
    from pipecat.services.whisper.stt import WhisperSTTService
    from pipecat.transcriptions.language import Language
    import time
    times={}; transcripts=[]; events=[]
    # Timestamp the fixture at the input processor, not at model initialization.
    class Ingress(FrameProcessor):
        def __init__(self):super().__init__();self.samples=0
        async def process_frame(self,frame:Frame,direction:FrameDirection):
            await super().process_frame(frame,direction)
            if isinstance(frame,InputAudioRawFrame):
                if self.samples==SR:times['source_start']=time.perf_counter_ns()
                self.samples+=len(frame.audio)//2
                if self.samples>=SR+len(raw)//2 and 'source_end' not in times:times['source_end']=time.perf_counter_ns()
            await self.push_frame(frame,direction)
    def emit(event):
        events.append(event)
        if event=='STOP':times.setdefault('confirmed',time.perf_counter_ns())
    bridge=Bridge(emit)
    if barge:bridge.transcript('list files',finalized=True)
    class Probe(FrameProcessor):
        async def process_frame(self,frame:Frame,direction:FrameDirection):
            await super().process_frame(frame,direction)
            if direction==FrameDirection.DOWNSTREAM and isinstance(frame,VADUserStartedSpeakingFrame):
                times.setdefault('vad_start',time.perf_counter_ns())
            await self.push_frame(frame,direction)
    class Sink(FrameProcessor):
        async def process_frame(self,frame:Frame,direction:FrameDirection):
            await super().process_frame(frame,direction)
            if direction==FrameDirection.DOWNSTREAM and isinstance(frame,InterruptionFrame):
                times.setdefault('interrupt',time.perf_counter_ns())
            if isinstance(frame,TranscriptionFrame):
                transcripts.append(dict(text=frame.text,finalized=frame.finalized))
                bridge.transcript(frame.text,finalized=frame.finalized)
            await self.push_frame(frame,direction)
    stt=WhisperSTTService(device='cpu',compute_type='int8',
        settings=WhisperSTTService.Settings(model=str((assets/'whisper').resolve()),language=Language.EN))
    frames=[]
    # Keep boundaries on the 20ms hop. 1s pre-roll, source, 1.5s tail.
    src=bytes(SR*2)+raw+bytes((-len(raw))%HOP)+bytes(SR*3)
    for i in range(0,len(src),HOP):
        frames.extend((InputAudioRawFrame(audio=src[i:i+HOP],sample_rate=SR,num_channels=1),SleepFrame(sleep=.02)))
    frames.append(SleepFrame(sleep=2))
    error=None
    try:
        processors=[Ingress(),VADProcessor(vad_analyzer=vad_for_profile(profile)),Probe()]
        if barge:
            protocol=ProtocolProcessor(bridge,early_interrupt=profile=='low_latency')
            if profile=='low_latency':processors.append(EarlyBargeIn(protocol))
            processors.extend((stt,protocol,Sink()))
        else:processors.extend((stt,Sink()))
        await asyncio.wait_for(run_test(Pipeline(processors),
            frames_to_send=frames,pipeline_params=PipelineParams(audio_in_sample_rate=SR),start_timeout=20),35)
    except Exception as e:error=type(e).__name__+': '+str(e)
    def delta(a,b):return (times[b]-times[a])/1e6 if a in times and b in times else None
    return dict(stop='STOP' in events,events=events,transcripts=transcripts,error=error,
        source_start_to_confirm_ms=delta('source_start','confirmed'),source_end_to_confirm_ms=delta('source_end','confirmed'),
        source_elapsed_ms=delta('source_start','source_end'),
        source_start_to_vad_ms=delta('source_start','vad_start'),
        source_start_to_interrupt_ms=delta('source_start','interrupt'))
async def paced(assets,folder,out):
    out.mkdir(exist_ok=False)
    rows=[]
    for r in json.loads((folder/'manifest.json').read_text())['rows']:
        if not r['paced']:continue
        p=await trial(assets,load(folder,r))
        row=dict(r,**p)
        rows.append(row)
        with (out/'paced.jsonl').open('a',encoding='utf8') as f:print(json.dumps(row),file=f)
    report=summary(rows)
    positive=[r for r in rows if r['label']=='stop']
    # Misses count as deadline failures. No claim of true acoustic onset latency.
    report['source_start_within_250ms']=sum(r['stop'] and r['source_start_to_confirm_ms'] is not None and r['source_start_to_confirm_ms']<=250 for r in positive)
    report['confirmed_source_start_p95_ms']=nearest95([r['source_start_to_confirm_ms'] for r in positive if r['stop'] and r['source_start_to_confirm_ms'] is not None])
    report['confirmed_source_end_p95_ms']=nearest95([r['source_end_to_confirm_ms'] for r in positive if r['stop'] and r['source_end_to_confirm_ms'] is not None])
    save(out/'paced-summary.json',report)
    print('G5_HUMAN_STOP_PACED '+json.dumps(report),flush=True)
    if report['errors'] or len(rows)!=60:raise RuntimeError('paced probe incomplete')
async def compare_profiles(assets,folder,out):
    out.mkdir(exist_ok=False)
    fixtures=[r for r in json.loads((folder/'manifest.json').read_text())['rows'] if r['paced']]
    # Fixed quiet control and reproducible low-amplitude noise; these are
    # software controls, not echo or physical acoustic negatives.
    rng=np.random.default_rng(314159)
    controls=[('silence',bytes(SR*2)),('noise',(rng.normal(0,100,SR).clip(-32768,32767)).astype('<i2').tobytes())]
    reports={}
    for profile in ('baseline','low_latency'):
        rows=[]
        for r in fixtures:
            p=await trial(assets,load(folder,r),profile,True)
            row=dict(r,**p);rows.append(row)
            with (out/'trials.jsonl').open('a',encoding='utf8') as f:print(json.dumps(dict(profile=profile,**row)),file=f)
        negative_controls=[]
        for label,raw in controls:
            p=await trial(assets,raw,profile,True)
            negative_controls.append(dict(label=label,**p))
        report=summary(rows)
        pos=[r for r in rows if r['label']=='stop']
        report.update(interrupt_frame_within_250ms=sum(r['source_start_to_interrupt_ms'] is not None and r['source_start_to_interrupt_ms']<=250 for r in pos),
            interrupt_frame_p95_ms=nearest95([r['source_start_to_interrupt_ms'] for r in pos if r['source_start_to_interrupt_ms'] is not None]),
            vad_start_p95_ms=nearest95([r['source_start_to_vad_ms'] for r in pos if r['source_start_to_vad_ms'] is not None]),
            confirmed_start_p95_ms=nearest95([r['source_start_to_confirm_ms'] for r in pos if r['stop'] and r['source_start_to_confirm_ms'] is not None]),
            confirmed_end_p95_ms=nearest95([r['source_end_to_confirm_ms'] for r in pos if r['stop'] and r['source_end_to_confirm_ms'] is not None]),
            confirmed_within_250ms=sum(r['stop'] and r['source_start_to_confirm_ms'] is not None and r['source_start_to_confirm_ms']<=250 for r in pos),
            controls=negative_controls)
        reports[profile]=report
        print('G5_VAD_PROFILE '+json.dumps(dict(profile=profile,**report)),flush=True)
    save(out/'summary.json',reports)
    if any(r['errors'] or r['n']!=60 or any(c['error'] for c in r['controls']) for r in reports.values()):
        raise RuntimeError('profile comparison incomplete')

def main():
    p=argparse.ArgumentParser();sub=p.add_subparsers(dest='cmd',required=True)
    for name,args in [('freeze',['archive','out']),('direct',['assets','folder','out']),('paced',['assets','folder','out']),('profiles',['assets','folder','out'])]:
        a=sub.add_parser(name)
        for x in args:a.add_argument(x,type=Path)
    a=p.parse_args()
    if a.cmd=='freeze':freeze(a.archive,a.out)
    elif a.cmd=='direct':direct(a.assets,a.folder,a.out)
    elif a.cmd=='paced':asyncio.run(paced(a.assets,a.folder,a.out))
    else:asyncio.run(compare_profiles(a.assets,a.folder,a.out))
if __name__=='__main__':main()
