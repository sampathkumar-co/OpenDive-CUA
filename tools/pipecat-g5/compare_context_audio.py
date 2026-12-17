"""Compare fixed old text suite + independent synthetic audio with full inventory
hints. No cloud, no physical audio, no expected labels supplied to decoder.
The contextual ASR arm is research only, not automatically enabled in live use.
"""
import argparse, asyncio, hashlib, json, math, os, subprocess, time, wave
from pathlib import Path
from evaluate_cloud import fixtures
from intent_score import plan as old_plan
from bridge import normalize
from baseline import pcm
from diagnose_stt import decode, kokoro_pcm, write_wav
from compare_recognition import wer_counts
from voice_pipeline import services

def grounded(text,names):
    result=subprocess.run([os.environ['OPENDIVE_G5_GROUNDING_ORACLE']],
        input=json.dumps(dict(transcript=text,root_names=names))+'\n',text=True,
        capture_output=True,check=True,timeout=10)
    return json.loads(result.stdout)
def old(text):
    text=normalize(text)
    return old_plan(text) if text else None
def p95(xs):return sorted(xs)[math.ceil(.95*len(xs))-1] if xs else None
def save(path,x):path.write_text(json.dumps(x,indent=2))
def report(rows):
    return dict(n=len(rows),correct=sum(r['correct'] for r in rows),
        wrong_proposals=sum(r['wrong_proposal'] for r in rows),
        abstentions=sum(r['actual'] is None for r in rows),
        p95_ms=p95([r['ms'] for r in rows]))
def assess(row,text,mode):
    t=time.perf_counter()
    actual=old(text) if mode=='literal' else grounded(text,row['root_names'])
    return dict(id=row['id'],suite=row['suite'],mode=mode,transcript=text,
        expected=row['expected'],actual=actual,correct=actual==row['expected'],
        wrong_proposal=actual is not None and actual!=row['expected'],ms=(time.perf_counter()-t)*1000)
def gold(out):
    rows=fixtures()
    results=[assess(r,r['transcript'],m) for r in rows for m in ('literal','grounded')]
    save(out/'frozen-gold.json',rows);save(out/'gold-results.json',results)
    summary={m:report([r for r in results if r['mode']==m]) for m in ('literal','grounded')}
    print('G5_GOLD_GROUNDING '+json.dumps(summary),flush=True)
    return summary
def audio_cases():
    # New names and tasks, separate from the earlier 44 gold cases.
    data=[
        (['Equipment Log.txt','Equipment Logs.txt','calibration','sensor.csv'],
         'read equipment log dot txt','read','Equipment Log.txt',
         'list files in calibration','list','calibration'),
        (['Garden Inventory.csv','Garden Inventory Old.csv','seedlings','weather.txt'],
         'check if garden inventory dot csv exists','exists','Garden Inventory.csv',
         'show the contents of seedlings','list','seedlings'),
        (['Lecture Outline.md','Lecture Outlines.md','recordings','attendance.csv'],
         'please read lecture outline dot md','read','Lecture Outline.md',
         'is attendance dot csv present','exists','attendance.csv'),
        (['Transit Schedule.txt','Transit Schedules.txt','routes','map.png'],
         'read the transit schedule dot txt','read','Transit Schedule.txt',
         'could you list the files in routes','list','routes'),
        (['Factory Status.csv','Factory Status Backup.csv','machines','manual.txt'],
         'read the file factory status dot csv','read','Factory Status.csv',
         'show files in machines','list','machines'),
        (['Recipe Card.txt','Recipe Cards.txt','ingredients','timer.log'],
         'check file recipe card dot txt','exists','Recipe Card.txt',
         'read timer dot log please','read','timer.log'),
    ]
    rows=[]
    for names,t,k,p,t2,k2,p2 in data:
        for phrase,kind,path in [(t,k,p),(t2,k2,p2),('read the missing document xyz dot txt',None,None),('the weather is pleasant today',None,None)]:
            for source in ('espeak','kokoro'):
                rows.append(dict(id=f'audio-{len(rows):03d}',suite='positive' if kind else 'negative',
                    root_names=names,reference=phrase,source=source,
                    expected={'version':1,'steps':[{'type':kind,'path':path}]} if kind else None))
    return rows
async def freeze(assets,out):
    rows=audio_cases()
    out.mkdir(exist_ok=False)
    for row in rows:
        if row['source']=='espeak':raw=pcm(row['reference'],165)
        else:
            _,tts=services(assets)
            raw=await kokoro_pcm(tts,row['reference'])
        write_wav(out/(row['id']+'.wav'),raw)
        row['sha256']=hashlib.sha256(raw).hexdigest()
    save(out/'manifest.json',rows)
    print('G5_CONTEXT_AUDIO_FROZEN '+str(len(rows)),flush=True)
def benchmark(assets,folder,out):
    from faster_whisper import WhisperModel
    model=WhisperModel(str((assets/'whisper').resolve()),device='cpu',compute_type='int8',cpu_threads=2,num_workers=1)
    decode(model,bytes(32000),language='en',hotwords=None,initial_prompt=None)
    rows=json.loads((folder/'manifest.json').read_text())
    results=[]
    for idx,r in enumerate(rows):
        with wave.open(str(folder/(r['id']+'.wav')),'rb') as f:raw=f.readframes(f.getnframes())
        if hashlib.sha256(raw).hexdigest()!=r['sha256']:raise ValueError('fixture hash mismatch')
        # All names including distractors, exact spelling and spoken separators.
        # No selected target, expected verb, or reference sentence supplied.
        hints=', '.join(sorted(r['root_names']))
        hints+=', '+', '.join(n.replace('.',' dot ').replace('/',' slash ') for n in sorted(r['root_names']))
        arms=[('unhinted',None),('inventory_hints',hints)]
        if idx%2:arms.reverse()
        for arm,hotwords in arms:
            d=decode(model,raw+bytes(16000),language='en',hotwords=hotwords,initial_prompt=None)
            errors,words=wer_counts(r['reference'],d['text'])
            for mode in ('literal','grounded'):
                a=assess(r,d['text'],mode)
                row=dict(a,arm=arm,source=r['source'],inference_ms=d['elapsed_ms'],
                    word_errors=errors,reference_words=words,segments=d['segments'])
                results.append(row)
                with (out/'audio-results.jsonl').open('a') as f:print(json.dumps(row),file=f)
    summary={}
    for arm in ('unhinted','inventory_hints'):
        for mode in ('literal','grounded'):
            for suite in ('positive','negative'):
                group=[r for r in results if r['arm']==arm and r['mode']==mode and r['suite']==suite]
                summary[arm+'/'+mode+'/'+suite]=dict(report(group),
                    wer=sum(r['word_errors'] for r in group)/max(1,sum(r['reference_words'] for r in group)),
                    inference_p95_ms=p95([r['inference_ms'] for r in group]))
    print('G5_CONTEXT_AUDIO '+json.dumps(summary),flush=True)
    return summary
def main():
    p=argparse.ArgumentParser();p.add_argument('assets',type=Path);p.add_argument('out',type=Path);a=p.parse_args()
    a.out.mkdir(exist_ok=False)
    g=gold(a.out)
    asyncio.run(freeze(a.assets,a.out/'fixtures'))
    b=benchmark(a.assets,a.out/'fixtures',a.out)
    save(a.out/'summary.json',dict(gold=g,audio=b))
if __name__=='__main__':main()
