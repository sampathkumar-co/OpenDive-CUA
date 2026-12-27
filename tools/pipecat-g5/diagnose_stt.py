"""Identify STT failure location without changing inference or tuning on test phrases.

Generated development evidence only. Captures model-bound samples of synthetic
fixtures, never production microphone audio. No expected text supplied to STT.
"""
import argparse
import asyncio
import hashlib
import json
from pathlib import Path
import subprocess
import time
import wave
import numpy as np
from baseline import pcm
from bridge import normalize

PHRASES=('list files','show files','read file notes dot txt',
         'check if notes dot txt exists','stop now',
         'the weather is pleasant this afternoon')
SR=16000
HOP=320*2
PAD=bytes(SR)

def digest(raw):
    return hashlib.sha256(raw).hexdigest()

def stats(raw):
    samples=np.frombuffer(raw,dtype='<i2').astype(np.float64)
    active=np.flatnonzero(np.abs(samples)>327.68)
    return dict(bytes=len(raw),samples=len(samples),duration_ms=len(samples)*1000/SR,
        sha256=digest(raw),peak=float(np.max(np.abs(samples))) if len(samples) else 0,
        rms=float(np.sqrt(np.mean(samples**2))) if len(samples) else 0,
        first_active=int(active[0]) if len(active) else None,
        last_active=int(active[-1]) if len(active) else None)

def write_wav(path,raw):
    with wave.open(str(path),'wb') as w:
        w.setparams((1,2,SR,0,'NONE','not compressed'))
        w.writeframes(raw)

def decode(model,raw,**kwargs):
    t=time.perf_counter()
    x=np.frombuffer(raw,dtype='<i2').astype(np.float32)/32768.0
    segments,_=model.transcribe(x,**kwargs)
    segments=list(segments)
    return dict(text=' '.join(s.text.strip() for s in segments if s.no_speech_prob<.4),
        raw_text=' '.join(s.text.strip() for s in segments),
        segments=[dict(text=s.text,start=s.start,end=s.end,
                       no_speech_prob=s.no_speech_prob,avg_logprob=s.avg_logprob) for s in segments],
        elapsed_ms=(time.perf_counter()-t)*1000)

class Capture:
    """Delegate to the actual model; record precisely what was passed to it."""
    def __init__(self,model):
        self.model=model
        self.calls=[]
    def __getattr__(self,key):
        return getattr(self.model,key)
    def transcribe(self,audio,*args,**kwargs):
        raw=(np.asarray(audio,dtype=np.float32)*32768).round().astype('<i2').tobytes()
        rec=dict(raw=raw,settings={k:str(v) if v is not None else None for k,v in kwargs.items()})
        self.calls.append(rec)
        t=time.perf_counter()
        segments,info=self.model.transcribe(audio,*args,**kwargs)
        def measured():
            records=[]
            try:
                for s in segments:
                    records.append(dict(text=s.text,start=s.start,end=s.end,
                        no_speech_prob=s.no_speech_prob,avg_logprob=s.avg_logprob))
                    yield s
            finally:
                rec['segments']=records
                rec['elapsed_ms']=(time.perf_counter()-t)*1000
        return measured(),info

async def kokoro_pcm(tts,phrase):
    from pipecat.frames.frames import TTSSpeakFrame,TTSAudioRawFrame
    from pipecat.tests.utils import run_test,SleepFrame
    from pipecat.pipeline.worker import PipelineParams
    down,_=await asyncio.wait_for(run_test(tts,
        frames_to_send=[TTSSpeakFrame(text=phrase),SleepFrame(sleep=3)],
        pipeline_params=PipelineParams(audio_out_sample_rate=24000),start_timeout=20),40)
    chunks=[f for f in down if isinstance(f,TTSAudioRawFrame)]
    if not chunks or len({f.sample_rate for f in chunks})!=1 or any(f.num_channels!=1 for f in chunks):
        raise RuntimeError('independent Kokoro fixture missing or invalid')
    return subprocess.run(['ffmpeg','-v','error','-f','s16le','-ar',str(chunks[0].sample_rate),
        '-ac','1','-i','pipe:0','-f','s16le','-ar',str(SR),'-ac','1','pipe:1'],
        input=b''.join(f.audio for f in chunks),stdout=subprocess.PIPE,check=True).stdout

async def pipeline_trial(assets,raw,mode,out,stem):
    from pipecat.frames.frames import InputAudioRawFrame,VADUserStartedSpeakingFrame,VADUserStoppedSpeakingFrame,TranscriptionFrame
    from pipecat.tests.utils import run_test,SleepFrame
    from pipecat.pipeline.worker import PipelineParams
    from pipecat.pipeline.pipeline import Pipeline
    from pipecat.services.whisper.stt import WhisperSTTService
    from pipecat.transcriptions.language import Language
    from pipecat.audio.vad.silero import SileroVADAnalyzer
    from pipecat.processors.audio.vad_processor import VADProcessor
    stt=WhisperSTTService(device='cpu',compute_type='int8',
        settings=WhisperSTTService.Settings(model=str((assets/'whisper').resolve()),language=Language.EN))
    tap=Capture(stt._model)
    stt._model=tap
    def audio_frame(chunk):
        return InputAudioRawFrame(audio=chunk,sample_rate=SR,num_channels=1)
    def paced(data):
        frames=[]
        for i in range(0,len(data),HOP):
            frames.extend((audio_frame(data[i:i+HOP]),SleepFrame(sleep=.02)))
        return frames
    if mode=='original':
        proc=stt
        frames=[VADUserStartedSpeakingFrame(),SleepFrame(sleep=.1),audio_frame(raw),
                SleepFrame(sleep=.1),VADUserStoppedSpeakingFrame(),SleepFrame(sleep=2)]
    elif mode=='paced_explicit':
        proc=stt
        frames=[VADUserStartedSpeakingFrame(),SleepFrame(sleep=.1),*paced(raw),
                VADUserStoppedSpeakingFrame(),SleepFrame(sleep=2)]
    elif mode=='silero_paced':
        proc=Pipeline([VADProcessor(vad_analyzer=SileroVADAnalyzer()),stt])
        frames=[*paced(bytes(SR*2)+raw+bytes(SR*3)),SleepFrame(sleep=2)]
    else:
        raise ValueError(mode)
    error=None
    down=[]
    try:
        down,_=await asyncio.wait_for(run_test(proc,frames_to_send=frames,
            pipeline_params=PipelineParams(audio_in_sample_rate=SR),start_timeout=20),45)
    except Exception as e:
        error=type(e).__name__+': '+str(e)
    transcripts=[dict(text=f.text,finalized=f.finalized) for f in down if isinstance(f,TranscriptionFrame)]
    calls=[]
    source=stats(raw)
    for i,rec in enumerate(tap.calls):
        received=rec.pop('raw')
        # Check exact original signal, including its active portion. No assumption
        # that VAD retains source's trailing/leading silence.
        a,b=source['first_active'],source['last_active']
        active=raw[2*a:2*(b+1)] if a is not None else b''
        rec.update(stats=stats(received),exact_source_plus_padding=received==raw+PAD,
            contains_source=raw in received,contains_active_source=bool(active) and active in received)
        write_wav(out/f'{stem}-{mode}-model-{i}.wav',received)
        calls.append(rec)
    return dict(mode=mode,transcripts=transcripts,model_calls=calls,error=error)

async def run(assets,out):
    from faster_whisper import WhisperModel
    from voice_pipeline import services
    out.mkdir(exist_ok=False)
    assets=assets.resolve()
    model=WhisperModel(str(assets/'whisper'),device='cpu',compute_type='int8')
    results=[]
    for index,phrase in enumerate(PHRASES):
        for source in ('espeak','kokoro'):
            stem=f'{index:02d}-{source}'
            if source=='espeak':
                raw=pcm(phrase)
            else:
                # Separate synthesis engine; still synthetic and not human evidence.
                _,tts=services(assets)
                raw=await kokoro_pcm(tts,phrase)
            write_wav(out/f'{stem}-source.wav',raw)
            row=dict(phrase=phrase,source=source,input=stats(raw),
                direct=decode(model,raw,language='en',hotwords=None,initial_prompt=None),
                direct_padded=decode(model,raw+PAD,language='en',hotwords=None,initial_prompt=None),
                pipeline=[])
            for mode in ('original','paced_explicit','silero_paced'):
                p=await pipeline_trial(assets,raw,mode,out,stem)
                p['correct']=any(t['finalized'] and normalize(t['text'])==phrase for t in p['transcripts'])
                row['pipeline'].append(p)
            row['direct_correct']=normalize(row['direct']['text'])==phrase
            row['direct_padded_correct']=normalize(row['direct_padded']['text'])==phrase
            with (out/'trials.jsonl').open('a',encoding='utf8') as f: print(json.dumps(row),file=f)
            results.append(row)
            print('G5_STT_DIAG_ROW '+json.dumps(dict(phrase=phrase,source=source,
                direct=row['direct']['text'],direct_padded=row['direct_padded']['text'],
                pipeline=[dict(mode=p['mode'],text=p['transcripts'],correct=p['correct'],
                    exact=[c['exact_source_plus_padding'] for c in p['model_calls']],
                    full_active=[c['contains_active_source'] for c in p['model_calls']],
                    model_samples=[c['stats']['samples'] for c in p['model_calls']],error=p['error'])
                    for p in row['pipeline']])),flush=True)
    summary=dict(scope='synthetic_diagnostic_same_model_no_tuning',trials=len(results),
        direct_correct=sum(r['direct_correct'] for r in results),
        direct_padded_correct=sum(r['direct_padded_correct'] for r in results),
        modes={m:dict(correct=sum(p['correct'] for r in results for p in r['pipeline'] if p['mode']==m),
            complete_active_signal=sum(any(c['contains_active_source'] for c in p['model_calls']) for r in results for p in r['pipeline'] if p['mode']==m),
            calls=sum(len(p['model_calls']) for r in results for p in r['pipeline'] if p['mode']==m))
            for m in ('original','paced_explicit','silero_paced')})
    (out/'summary.json').write_text(json.dumps(summary,indent=2))
    print('G5_STT_DIAG '+json.dumps(summary),flush=True)
    if len(results)!=len(PHRASES)*2 or any(p['error'] for r in results for p in r['pipeline']):
        raise RuntimeError('diagnostic incomplete')
def main():
    p=argparse.ArgumentParser();p.add_argument('assets',type=Path);p.add_argument('output',type=Path);a=p.parse_args()
    asyncio.run(run(a.assets,a.output))
if __name__=='__main__':main()
