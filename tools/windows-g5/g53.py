"""Dual-path recorded replay. Emits measurements, never authorizes an action."""
import base64, io, json, re, subprocess, time, wave, zipfile
from concurrent.futures import ProcessPoolExecutor
from multiprocessing import get_context
from pathlib import Path
import numpy as np
from g52 import decode_audio
from g51_diagnostic import context
import g51
import g5_holdout as audit
from kws_bench import config

ROOT=Path(__file__).resolve().parent
OUT=Path('g53-output')
KWS=Path('sherpa-onnx-kws-zipformer-gigaspeech-3.3M-2024-01-01')
COMMANDS={'STOP':{'stop','stop now','stop opendive'},'CANCEL':{'cancel','cancel task'}}


class Interruption:
    """One trial, terminal pause. A second utterance invalidates a pending confirmation."""
    def __init__(self):
        self.started=0
        self.closed=False
        self.keyword=None
        self.bound=False
        self.final=None
        self.confirmed=False

    def start(self):
        self.started+=1

    def candidate(self, word):
        if self.keyword is None and word in COMMANDS:
            self.keyword=word
            self.bound=self.started==1 and not self.closed

    def submit(self):
        self.closed=True

    def finish(self, text):
        if self.closed and self.final is None and self.started==1:
            self.final=text.strip().lower().rstrip('.!?').strip()
            self.confirmed=self.bound and self.final in COMMANDS[self.keyword]

    @property
    def state(self):
        if self.confirmed:
            return 'confirmed'
        return 'paused' if self.keyword else 'listening'


def load_whisper():
    global recognizer
    import sherpa_onnx
    params={k:'sherpa-onnx-whisper-tiny.en/tiny.en-'+k+('.txt' if k=='tokens' else '.int8.onnx')
            for k in ('encoder','decoder','tokens')}
    recognizer=sherpa_onnx.OfflineRecognizer.from_whisper(**params,language='en',task='transcribe',
                                                          num_threads=2,provider='cpu')
    return True


def transcribe(audio):
    data=base64.b64decode(audio.split(',',1)[1],validate=True)
    with wave.open(io.BytesIO(data),'rb') as f:
        if f.getparams()[:3]!=(1,2,16000) or f.getnframes()>96000:
            raise ValueError('unexpected audio')
        return decode_audio(recognizer,f.readframes(f.getnframes()))


def load_keywords():
    import sentencepiece as spm
    processor=spm.SentencePieceProcessor(model_file=str(KWS/'bpe.model'))
    keys=OUT/'keywords.txt'
    keys.write_text(''.join(' '.join(processor.encode(w,out_type=str))+' @'+w+'\n' for w in COMMANDS))
    return config(KWS,keys,1,.25)


def exchange(proc,data):
    proc.stdin.write(data+b'\n')
    proc.stdin.flush()
    return json.loads(proc.stdout.readline())


def replay(pcm, proc, pool, spot, paced=False):
    if len(pcm)%640 or len(pcm)>192000:
        raise ValueError('unaligned input')
    exchange(proc,b'reset')
    state=Interruption()
    stream=spot.create_stream()
    starts,submissions,pending,results=[],[],[],[]
    hit=wall=confirmed=None
    drift=0
    epoch=time.perf_counter()

    def drain(block=False):
        nonlocal confirmed
        while pending and (block or pending[0].done()):
            transcript=pending.pop(0).result(timeout=30)
            results.append(transcript)
            if len(results)==1:
                state.finish(transcript)
                if state.confirmed and paced:
                    confirmed=(time.perf_counter()-epoch)*1000

    for pos in range(0,len(pcm),640):
        block=pcm[pos:pos+640]
        end=pos//2+320
        if paced:
            due=epoch+end/16000
            time.sleep(max(0,due-time.perf_counter()))
            drift=max(drift,(time.perf_counter()-due)*1000)
        drain()
        event=exchange(proc,base64.b64encode(block))
        if event.get('start'):
            starts.append(end)
            state.start()
        if not state.keyword:
            stream.accept_waveform(16000,np.frombuffer(block,dtype='<i2').astype(np.float32)/32768)
            while spot.is_ready(stream):
                spot.decode_stream(stream)
                label=spot.get_result(stream)
                if label:
                    if label not in COMMANDS:
                        raise ValueError('unknown spotter result')
                    state.candidate(label)
                    hit=end
                    if paced:
                        wall=(time.perf_counter()-epoch)*1000
                    break
        if 'audio' in event:
            submissions.append(end)
            state.submit()
            pending.append(pool.submit(transcribe,event['audio']))
    drain(True)
    return dict(keyword=state.keyword,state=state.state,hit=hit,wall_ms=wall,confirm_ms=confirmed,
                drift_ms=drift if paced else None,starts=starts,submissions=submissions,texts=results)


def synth():
    # Distinct contexts, fixed in advance. Do not crop away qualifiers or suffixes.
    groups={'positive':['stop','stop now','cancel','cancel task','stop opendive'],
            'negated':['do not stop','please do not cancel','never stop now'],
            'quoted':['the word is stop','she said cancel task','repeat stop now'],
            'similar':['stopwatch','bus stop','stopping','cancellation','shop now'],
            'control':['continue working','list files','read notes']}
    for voice in ('en-us','en-gb','en-us+f3'):
        for group,phrases in groups.items():
            for phrase in phrases:
                audio=subprocess.check_output(['espeak-ng','-v',voice,'--stdout',phrase])
                pcm=subprocess.check_output(['ffmpeg','-loglevel','error','-i','pipe:0','-ar','16000',
                                             '-ac','1','-f','s16le','pipe:1'],input=audio)
                if phrase=='stop':
                    # A truncated prefix is a negative, never a complete command.
                    power=np.frombuffer(pcm,dtype='<i2').astype(float)
                    active=np.flatnonzero(abs(power)>600)
                    cut=int((active[0]+active[-1])//2)
                    yield voice,'partial','first half of stop',bytes(6400)+pcm[:cut*2]+bytes(32000)
                yield voice,group,phrase,bytes(6400)+pcm+bytes(32000)


def score(rows):
    for route in ('near','webrtc','synthetic','paced'):
        for kind in sorted({r['kind'] for r in rows if r['route']==route}):
            sub=[r for r in rows if r['kind']==kind and r['route']==route]
            result=dict(route=route,kind=kind,n=len(sub),pauses=sum(r['hit'] is not None for r in sub),
                        confirmed=sum(r['state']=='confirmed' for r in sub))
            if kind=='stop':
                hits=[r for r in sub if r['keyword']=='STOP']
                result['stop_hits']=len(hits)
                result['correct_confirmations']=sum(r['state']=='confirmed' for r in hits)
                result['timely']=sum(0<=(r['wall_ms'] if route=='paced' else r['hit']/16)-r['onset']/16<=250 and
                                     r['hit']>=r['onset'] for r in hits)
                if route=='paced':
                    result['confirmed_250']=sum(r['state']=='confirmed' and
                        0<=r['confirm_ms']-r['onset']/16<=250 for r in hits)
            if kind=='positive':
                result['right_word']=sum(r['keyword']==r['phrase'].split()[0].upper() for r in sub)
            yield result


def main():
    OUT.mkdir()
    archive=Path('mini.zip')
    manifest=json.loads(Path('research/g5-audit-a/manifest.json').read_text())
    if audit.digest(archive.read_bytes())!=manifest['archive']:
        raise ValueError('dataset changed')
    hashes=json.loads(Path('research/g52/model.json').read_text())
    previous=json.loads(Path('research/g5-20261215/kws-blanks1.log').read_text().splitlines()[0])
    hashes.update({str(KWS/k):v for k,v in previous['model_hashes'].items()})
    for path,digest in hashes.items():
        if audit.digest(Path(path).read_bytes())!=digest:
            raise ValueError('model changed '+path)
    old={(r['route'],r['index'],r['kind']):r for part in Path('research/g52').glob('part-*.jsonl')
         for r in map(json.loads,part.read_text().splitlines()) if not r['paced']}
    if len(old)!=720:
        raise ValueError('incomplete reference')
    spot=load_keywords()
    apply=g51.load_filter(Path('g51.so'))
    rows=[]
    with ProcessPoolExecutor(1,mp_context=get_context('spawn')) as pool, zipfile.ZipFile(archive) as z, \
         subprocess.Popen(['node',str(ROOT/'g53.js')],stdin=subprocess.PIPE,stdout=subprocess.PIPE) as proc, \
         (OUT/'rows.jsonl').open('x') as log:
        pool.submit(load_whisper).result(timeout=90)
        def save(row):
            rows.append(row)
            print(json.dumps(row),file=log,flush=True)
        for case in manifest['cases']:
            i=case['index']
            noise,_,_=context(z,case,manifest['cases'][(i+1)%120]['render'])
            for kind,render,mic,onset in g51.frames(z,case):
                if kind=='negative':
                    bg=mic
                for route,signal in [('near',noise+(mic-bg)),('webrtc',apply(render,mic))]:
                    pcm=(np.clip(signal,-1,1)*32767).astype('<i2').tobytes()
                    ref=old[route,i,kind]
                    if audit.digest(pcm)!=ref['pcm_sha256'] or ref['onset']!=onset:
                        raise ValueError('input changed')
                    for paced in ([False,True] if route=='webrtc' and i<12 and kind=='stop' else [False]):
                        r=replay(pcm,proc,pool,spot,paced)
                        if any(r[k]!=ref['final'][k] for k in ('starts','submissions')):
                            raise ValueError('endpoint changed')
                        save(dict(index=i,kind=kind,route='paced' if paced else route,
                                  pcm_sha256=ref['pcm_sha256'],onset=onset,**r))
            if i%20==19:
                print('Complete cases',i+1,flush=True)
        for voice,group,phrase,pcm in synth():
            pcm+=bytes(-len(pcm)%640)
            save(dict(route='synthetic',voice=voice,kind=group,phrase=phrase,
                      pcm_sha256=audit.digest(pcm),**replay(pcm,proc,pool,spot)))
        proc.stdin.close()
        if proc.wait(timeout=10)!=0 or len(rows)!=792:
            raise ValueError('incomplete run')
    stats=list(score(rows))
    (OUT/'summary.json').write_text(json.dumps(stats,indent=2))
    for item in stats:
        print('G53_RESULT',json.dumps(item))

if __name__=='__main__':
    main()
