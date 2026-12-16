"""Local real-model smoke and fixed command probes (no broker, no microphone)."""
import argparse
import asyncio
import hashlib
import json
from pathlib import Path
import subprocess
import time
import numpy as np
from bridge import normalize, Bridge

CASES=('list files','show files','read file notes dot txt','check if notes dot txt exists')
def pcm(phrase,rate=165):
    wave=subprocess.run(['espeak-ng','-v','en-us','-s',str(rate),'--stdout',phrase],
        stdout=subprocess.PIPE,stderr=subprocess.PIPE,check=True).stdout
    return subprocess.run(['ffmpeg','-v','error','-i','pipe:0','-f','s16le','-ac','1','-ar','16000','pipe:1'],
        input=wave,stdout=subprocess.PIPE,stderr=subprocess.PIPE,check=True).stdout
async def run(assets,out):
    from pipecat.frames.frames import InputAudioRawFrame, VADUserStartedSpeakingFrame, VADUserStoppedSpeakingFrame, TranscriptionFrame, TTSSpeakFrame, TTSAudioRawFrame
    from pipecat.tests.utils import run_test,SleepFrame
    from pipecat.pipeline.worker import PipelineParams
    from pipecat.pipeline.pipeline import Pipeline
    from voice_pipeline import services,ProtocolProcessor
    out.mkdir(exist_ok=False)
    # Run actual upstream STT and TTS services independently of our adapter.
    stt,tts=services(assets)
    # Known diagnostic fixture, not independent accuracy evidence.
    from diagnose_stt import kokoro_pcm
    from intent_score import score, EXPECTED
    _,input_tts=services(assets)
    audio=await kokoro_pcm(input_tts,'list files')
    params=PipelineParams(audio_in_sample_rate=16000,audio_out_sample_rate=24000)
    def frames(raw):
        return [VADUserStartedSpeakingFrame(),SleepFrame(sleep=.1),InputAudioRawFrame(audio=raw,sample_rate=16000,num_channels=1),
            SleepFrame(sleep=.1),VADUserStoppedSpeakingFrame(),SleepFrame(sleep=2)]
    start=time.perf_counter()
    down,_=await asyncio.wait_for(run_test(stt,frames_to_send=frames(audio),pipeline_params=params,start_timeout=20),40)
    texts=[dict(text=f.text,finalized=f.finalized) for f in down if isinstance(f,TranscriptionFrame)]
    stt_elapsed=(time.perf_counter()-start)*1000
    start=time.perf_counter()
    down,_=await asyncio.wait_for(run_test(tts,frames_to_send=[TTSSpeakFrame(text='Request received.'),SleepFrame(sleep=3)],pipeline_params=params,start_timeout=20),40)
    chunks=[f for f in down if isinstance(f,TTSAudioRawFrame)]
    tts_elapsed=(time.perf_counter()-start)*1000
    samples=sum(len(f.audio)//2 for f in chunks)
    peak=max((int(np.abs(np.frombuffer(f.audio,dtype='<i2').astype(np.int32)).max()) for f in chunks if f.audio),default=0)
    result=dict(scope='independent_local_service_smoke',texts=texts,stt_test_wall_ms=stt_elapsed,tts_test_wall_ms=tts_elapsed,
        tts_samples=samples,tts_peak=peak,pcm_sha256=hashlib.sha256(audio).hexdigest(),
        stt_ok=any(t['finalized'] and score('list files',['TEXT '+(normalize(t['text']) or '')])[0] for t in texts),tts_ok=samples>0 and peak>0)
    (out/'baseline.json').write_text(json.dumps(result,indent=2))
    print('PIPECAT_BASELINE '+json.dumps(result),flush=True)
    if not result['stt_ok'] or not result['tts_ok']:
        raise RuntimeError('local service baseline failed; do not proceed to integration')
    # Only after the independent baseline succeeds, exercise the adapter.
    rows=[]
    # Four old commands, four additional commands fixed before this run.
    # Retain both synthetic sources, including the known difficult eSpeak cases.
    for phrase in EXPECTED:
        for source,rate in (('espeak',145),('espeak',165),('espeak',185),('kokoro',None)):
            stt,tts=services(assets)
            events=[]
            adapter=ProtocolProcessor(Bridge(events.append))
            if source=='espeak': raw=pcm(phrase,rate)
            else:
                _,input_tts=services(assets)
                raw=await kokoro_pcm(input_tts,phrase)
            t0=time.perf_counter()
            try:
                down,_=await asyncio.wait_for(run_test(Pipeline([stt,adapter,tts]),
                    frames_to_send=frames(raw),pipeline_params=params,start_timeout=20),40)
                n=sum(len(f.audio)//2 for f in down if isinstance(f,TTSAudioRawFrame))
                correct,actual=score(phrase,events)
                row=dict(phrase=phrase,source=source,rate=rate,events=events,command_correct=correct,actual_plan=actual,audio_samples=n,
                    elapsed_test_wall_ms=(time.perf_counter()-t0)*1000,pcm_sha256=hashlib.sha256(raw).hexdigest())
            except Exception as e:
                row=dict(phrase=phrase,source=source,rate=rate,events=events,command_correct=False,audio_samples=0,error=type(e).__name__,
                    pcm_sha256=hashlib.sha256(raw).hexdigest())
            rows.append(row)
            with (out/'commands.jsonl').open('a') as f: print(json.dumps(row),file=f)
    summary=dict(scope='generated_audio_explicit_segment_boundaries_no_hardware',trials=len(rows),
        command_correct=sum(r['command_correct'] for r in rows),audio_nonempty=sum(r['audio_samples']>0 for r in rows),
        by_source={s:dict(trials=sum(r['source']==s for r in rows),correct=sum(r['source']==s and r['command_correct'] for r in rows)) for s in ('espeak','kokoro')})
    (out/'commands-summary.json').write_text(json.dumps(summary,indent=2))
    print('PIPECAT_COMMANDS '+json.dumps(summary),flush=True)
    if len(rows)!=len(EXPECTED)*4 or any('error' in r for r in rows):
        raise RuntimeError('command integration incomplete')
    # The full score is reported, not used as a substitute for G5 qualification.
def main():
    p=argparse.ArgumentParser();p.add_argument('assets',type=Path);p.add_argument('output',type=Path);a=p.parse_args()
    asyncio.run(run(a.assets,a.output))
if __name__=='__main__':main()
