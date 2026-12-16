"""Fixed CPU comparison, never executes a recognized instruction."""
import argparse, asyncio, gc, hashlib, json, math, os, re, subprocess, tarfile, time
from pathlib import Path
import numpy as np
from baseline import pcm
from bridge import normalize
from diagnose_stt import kokoro_pcm, write_wav, stats, decode
from intent_score import EXPECTED, plan
from prepare_assets import sha

CONFIGS=[('base-int8','base.en','int8'),('base-fp32','base.en','float32'),
         ('small-int8','small.en','int8'),('medium-int8','medium.en','int8')]
NEW=[
 ('could you show me the contents of the documents folder',{'type':'list','path':'documents'}),
 ('please read the file called invoice dot pdf',{'type':'read','path':'invoice.pdf'}),
 ('is there a spreadsheet named budget dot csv',{'type':'exists','path':'budget.csv'}),
 ('show me what is inside the archive folder',{'type':'list','path':'archive'}),
 ('read the project notes spreadsheet',{'type':'read','path':'project notes.csv'}),
 ('check whether the final report dot pdf is present',{'type':'exists','path':'final report.pdf'}),
 ('would you list the contents of reports slash december',{'type':'list','path':'reports/december'}),
 ('can you read the text file named meeting summary dot txt',{'type':'read','path':'meeting summary.txt'}),
]
def words(text):
    return re.findall(r"[a-z0-9]+(?:'[a-z]+)?",text.lower())
def wer_counts(ref,hyp):
    a,b=words(ref),words(hyp)
    prev=list(range(len(b)+1))
    for i,x in enumerate(a,1):
        nxt=[i]
        for j,y in enumerate(b,1):nxt.append(min(nxt[-1]+1,prev[j]+1,prev[j-1]+(x!=y)))
        prev=nxt
    return prev[-1],len(a)
def p95(x):
    return sorted(x)[math.ceil(.95*len(x))-1] if x else None
def save(path,obj):
    path.write_text(json.dumps(obj,indent=2),encoding='utf8')
async def generate(assets,out):
    from voice_pipeline import services
    out.mkdir(exist_ok=False)
    rows=[]
    for suite,cases in [('legacy',list(EXPECTED.items())),('new_paraphrase',NEW)]:
        for phrase,expected in cases:
            sources=[('espeak',145),('espeak',165),('espeak',185),('kokoro',None)] if suite=='legacy' else [('espeak',165),('kokoro',None)]
            for source,rate in sources:
                if source=='espeak': raw=pcm(phrase,rate)
                else:
                    _,tts=services(assets)
                    raw=await kokoro_pcm(tts,phrase)
                key=f'cmd-{len(rows):03d}'
                write_wav(out/(key+'.wav'),raw)
                rows.append(dict(id=key,suite=suite,source=source,rate=rate,reference=phrase,
                    expected=expected,sha256=hashlib.sha256(raw).hexdigest(),seconds=len(raw)/32000))
    save(out/'manifest.json',rows)
    print('G5_FROZEN_COMMANDS '+str(len(rows)),flush=True)
def human(archive,out):
    """Fixed deterministic selection: one 2–10s sample from each of 12 speakers."""
    import wave
    out.mkdir(exist_ok=False)
    with tarfile.open(archive,'r:gz') as tar:
        members={m.name:m for m in tar.getmembers() if m.isfile()}
        speakers={}
        for name,m in sorted(members.items()):
            if not name.endswith('.trans.txt'):continue
            for line in tar.extractfile(m).read().decode('utf8').splitlines():
                key,ref=line.split(' ',1)
                filename=str(Path(name).parent/(key+'.flac'))
                if filename in members:speakers.setdefault(key.split('-')[0],[]).append((key,ref,filename))
        rows=[]
        for speaker in sorted(speakers,key=lambda x:hashlib.sha256(('g5-v1:'+x).encode()).hexdigest()):
            for key,ref,filename in sorted(speakers[speaker],key=lambda x:hashlib.sha256(('g5-v1:'+x[0]).encode()).hexdigest()):
                raw=subprocess.run(['ffmpeg','-v','error','-i','pipe:0','-f','s16le','-ar','16000','-ac','1','pipe:1'],
                    input=tar.extractfile(members[filename]).read(),stdout=subprocess.PIPE,check=True).stdout
                if not 2<=len(raw)/32000<=10:continue
                write_wav(out/(key+'.wav'),raw)
                rows.append(dict(id=key,speaker=speaker,suite='human_read_speech',source='librispeech',
                    reference=ref,sha256=hashlib.sha256(raw).hexdigest(),seconds=len(raw)/32000))
                break
            if len(rows)==12:break
    if len(rows)!=12:raise RuntimeError('human corpus incomplete')
    save(out/'manifest.json',rows)
    print('G5_HUMAN_FIXTURES '+str(len(rows)),flush=True)
def fetch_models(root,base):
    from huggingface_hub import snapshot_download
    root.mkdir(exist_ok=False)
    manifest={}
    for name in ('base.en','small.en','medium.en'):
        if name=='base.en': path=base.resolve()
        else:
            path=Path(snapshot_download(repo_id='Systran/faster-whisper-'+name,
                allow_patterns=['model.bin','config.json','tokenizer.json','vocabulary.*','preprocessor_config.json'])).resolve()
        manifest[name]=dict(path=str(path),snapshot=path.name,files={f.name:sha(f) for f in sorted(path.iterdir()) if f.is_file()})
    save(root/'models.json',manifest)
def benchmark(models,commands,human_dir,out):
    from faster_whisper import WhisperModel
    import wave, resource
    out.mkdir(exist_ok=False)
    manifest=json.loads(models.read_text())
    fixtures=[]
    for folder in (commands,human_dir):
        for row in json.loads((folder/'manifest.json').read_text()):
            with wave.open(str(folder/(row['id']+'.wav')),'rb') as f:raw=f.readframes(f.getnframes())
            if hashlib.sha256(raw).hexdigest()!=row['sha256']:raise RuntimeError('audio hash mismatch')
            fixtures.append((row,raw))
    results=[]
    for label,name,precision in CONFIGS:
        start=time.perf_counter()
        model=WhisperModel(manifest[name]['path'],device='cpu',compute_type=precision,cpu_threads=2,num_workers=1)
        load_ms=(time.perf_counter()-start)*1000
        # warm with fixed silence (not a test item)
        decode(model,bytes(32000),language='en',hotwords=None,initial_prompt=None)
        rows=[]
        for fixture,raw in fixtures:
            r=decode(model,raw+bytes(16000),language='en',hotwords=None,initial_prompt=None)
            errors,nwords=wer_counts(fixture['reference'],r['text'])
            text=normalize(r['text'])
            actual=plan(text) if text and 'expected' in fixture else None
            row=dict(fixture,model=label,transcript=r['text'],segments=r['segments'],
                inference_ms=r['elapsed_ms'],word_errors=errors,reference_words=nwords,
                actual_plan=actual,correct=(actual=={'version':1,'steps':[fixture['expected']]}) if 'expected' in fixture else None)
            rows.append(row)
            with (out/'trials.jsonl').open('a',encoding='utf8') as f:print(json.dumps(row),file=f)
        groups={}
        for suite in ('legacy','new_paraphrase','human_read_speech'):
            for source in sorted({r['source'] for r in rows if r['suite']==suite}):
                subset=[r for r in rows if r['suite']==suite and r['source']==source]
                groups[suite+'/'+source]=dict(n=len(subset),
                    wer=sum(r['word_errors'] for r in subset)/max(1,sum(r['reference_words'] for r in subset)),
                    correct=sum(r['correct'] is True for r in subset) if suite!='human_read_speech' else None,
                    inference_p95_ms=p95([r['inference_ms'] for r in subset]))
        summary=dict(model=label,load_ms=load_ms,process_peak_rss_kib=resource.getrusage(resource.RUSAGE_SELF).ru_maxrss,
            groups=groups)
        print('G5_WHISPER_COMPARE '+json.dumps(summary),flush=True)
        results.append(summary)
        del model;gc.collect()
    save(out/'summary.json',results)
def main():
    p=argparse.ArgumentParser();sub=p.add_subparsers(dest='cmd',required=True)
    for name,args in [('generate',['assets','out']),('human',['archive','out']),('fetch',['root','base']),('benchmark',['models','commands','human','out'])]:
        x=sub.add_parser(name)
        for a in args:x.add_argument(a,type=Path)
    a=p.parse_args()
    if a.cmd=='generate':asyncio.run(generate(a.assets,a.out))
    elif a.cmd=='human':human(a.archive,a.out)
    elif a.cmd=='fetch':fetch_models(a.root,a.base)
    else:benchmark(a.models,a.commands,a.human,a.out)
if __name__=='__main__':main()
