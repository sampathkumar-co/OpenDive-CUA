"""Recorded command replay using a persistent CPU recognizer, no device or executor."""
import base64, io, json, math, re, subprocess, wave, zipfile
from pathlib import Path
import numpy as np
import g51
import g5_holdout as audit
from g51_diagnostic import context

ROOT=Path(__file__).resolve().parent
OUT=Path('g52-output')


def decode_audio(rec, pcm):
    stream=rec.create_stream()
    stream.accept_waveform(16000,np.frombuffer(pcm,dtype='<i2').astype(np.float32)/32768)
    rec.decode_stream(stream)
    return stream.result.text.strip()


def replay(proc, rec, pcm, early, paced):
    def send(data):
        proc.stdin.write(json.dumps(data)+'\n')
        proc.stdin.flush()
    send(dict(pcm=base64.b64encode(pcm).decode(),early=early,paced=paced))
    while True:
        msg=json.loads(proc.stdout.readline())
        if 'result' in msg:
            return msg['result']
        raw=base64.b64decode(msg['audio'].split(',',1)[1],validate=True)
        with wave.open(io.BytesIO(raw),'rb') as wav:
            if wav.getparams()[:3]!=(1,2,16000) or wav.getnframes()>32000:
                raise ValueError('invalid PCM')
            text=decode_audio(rec,wav.readframes(wav.getnframes()))
        send(dict(id=msg['id'],text=text))


def words(text):
    return re.sub(r'[^a-z0-9]+',' ',text.lower()).strip()


def report(rows):
    out=[]
    for route in ['near','webrtc']:
        for mode in ['full','final','early']:
            for kind in ['stop','other','negative']:
                group=[r for r in rows if r['route']==route and r['kind']==kind and not r['paced']]
                if len(group)!=120 or len({r['index'] for r in group})!=120:
                    raise ValueError('missing or duplicate trial')
                texts=[[words(x['text']) for x in r[mode]['results']] for r in group]
                flags=[('stop' in t) for t in texts]
                out.append(dict(route=route,mode=mode,kind=kind,n=len(group),
                    exact=sum(t==[r['expected']] for t,r in zip(texts,group)) if kind!='negative' else None,
                    stop_events=sum(flags),no_submission=sum(not t for t in texts),
                    calls=sum(len(r[mode]['calls']) for r in group)))
    pairs=[r for r in rows if r['paced']]
    if len(pairs)!=12 or {r['index'] for r in pairs}!=set(range(12)):
        raise ValueError('missing paced trials')
    for mode in ('final','early'):
        waits=[r[mode]['results'][0]['wait'] for r in pairs if r[mode]['results']]
        matched=[r[mode]['results'][0]['ready']-r['onset']/16 for r in pairs
                 if [words(v['text']) for v in r[mode]['results']]==['stop']]
        out.append(dict(route='paced_webrtc',mode=mode,n=len(pairs),submitted=len(waits),
                        median_wait_ms=float(np.median(waits)) if waits else None,
                        exact=len(matched),within_250=sum(0<=x<=250 for x in matched),
                        max_drift_ms=max(r[mode]['maxDrift'] for r in pairs)))
    return out


def main():
    import sherpa_onnx
    manifest=json.loads(Path('research/g5-audit-a/manifest.json').read_text())
    archive=Path('mini.zip')
    if audit.digest(archive.read_bytes())!=manifest['archive']:
        raise ValueError('wrong dataset')
    if audit.digest((ROOT/'opensky/speech.js').read_bytes())!='67c511e30270d4443a57f1e700ee28b5e477769dac04111da3ae8db46da0e004':
        raise ValueError('module changed')
    prior={(x['index'],x['kind']):x for x in map(json.loads,Path('research/g5-opensky/paired.jsonl').read_text().splitlines())}
    model=Path('sherpa-onnx-whisper-tiny.en')
    paths={k:str(model/('tiny.en-'+k+('.txt' if k=='tokens' else '.int8.onnx'))) for k in ('tokens','encoder','decoder')}
    rec=sherpa_onnx.OfflineRecognizer.from_whisper(**paths,num_threads=2,language='en',task='transcribe',provider='cpu')
    OUT.mkdir()
    (OUT/'model.json').write_text(json.dumps({p:audit.digest(Path(p).read_bytes()) for p in paths.values()}))
    apply=g51.load_filter(Path('g51.so'))
    rows=[]
    with zipfile.ZipFile(archive) as z, (OUT/'rows.jsonl').open('x') as log, subprocess.Popen(
            ['node',str(ROOT/'g52.js')],stdin=subprocess.PIPE,stdout=subprocess.PIPE,text=True) as proc:
        for case in manifest['cases']:
            i=case['index']
            noise,_,_=context(z,case,manifest['cases'][(i+1)%120]['render'])
            for kind,render,mic,onset in g51.frames(z,case):
                old=prior[i,kind]
                if audit.digest(mic.tobytes())!=old['input_sha256'] or onset!=old['onset']:
                    raise ValueError('input mismatch')
                if kind=='negative':
                    bg=mic
                expected=None if kind=='negative' else case[kind].split('/')[1]
                for route,signal in [('near',noise+(mic-bg)),('webrtc',apply(render,mic))]:
                    pcm=(np.clip(signal,-1,1)*32767).astype('<i2').tobytes()
                    for paced in ([False,True] if route=='webrtc' and kind=='stop' and i<12 else [False]):
                        row=dict(index=i,route=route,kind=kind,expected=expected,quiet=case['quiet'],
                                 room=case['room'],onset=onset,pcm_sha256=audit.digest(pcm),paced=paced)
                        if not paced:
                            row['full']=dict(results=[dict(text=decode_audio(rec,pcm))],calls=[{}])
                        for mode in (('early','final') if i%2 else ('final','early')):
                            result=replay(proc,rec,pcm,mode=='early',paced)
                            for key in ('starts','submissions'):
                                if result[key]!=old[route][key]:
                                    raise ValueError(f'changed {key} in {i} {route} {kind}')
                            row[mode]=result
                        rows.append(row)
                        print(json.dumps(row),file=log,flush=True)
            if i%10==9:
                print('complete cases',i+1,flush=True)
        proc.stdin.close()
        if proc.wait(timeout=10)!=0:
            raise RuntimeError('adapter exit')
    stats=report(rows)
    (OUT/'summary.json').write_text(json.dumps(stats,indent=2))
    for item in stats:
        print('G52_RESULT',json.dumps(item))

if __name__=='__main__':
    main()
