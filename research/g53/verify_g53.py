"""Check paired evidence and score first detections without importing the detector."""
from pathlib import Path
import re, json, sys, statistics, collections, math

def check(ok, description):
    if not ok:
        raise ValueError(description)

def read(parts):
    return [json.loads(line) for p in parts for line in p.read_text().splitlines()]

def verify(root, reference):
    rows=read(sorted(root.glob('part-*.jsonl')))
    old={(r['route'],r['index'],r['kind']):r for r in read(sorted(reference.glob('part-*.jsonl'))) if not r['paced']}
    measured=[r for r in rows if r['route']!='synthetic']
    expected=set(old)|{('paced',i,'stop') for i in range(12)}
    check(len(rows)==792 and len(measured)==732 and len(old)==720,'denominators')
    check({(r['route'],r['index'],r['kind']) for r in measured}==expected,'trial ids')
    synth=[r for r in rows if r['route']=='synthetic']
    for v in ('en-us','en-gb','en-us+f3'):
        group=[r for r in synth if r['voice']==v]
        check(len({r['phrase'] for r in group})==20,'synthetic coverage')
        check(collections.Counter(r['kind'] for r in group)==dict(positive=5,negated=3,quoted=3,
              similar=5,partial=1,control=3),'synthetic groups')
    changed=0
    for r in measured:
        route='webrtc' if r['route']=='paced' else r['route']
        ref=old[route,r['index'],r['kind']]
        check(r['pcm_sha256']==ref['pcm_sha256'] and r['onset']==ref['onset'],'input')
        for k in ['starts','submissions']:
            check(r[k]==ref['final'][k],'segmentation')
        if r['texts']!=[x['text'] for x in ref['final']['results']]:
            changed+=1
    print('Changed final-only transcript sequences vs G5.2',changed)
    for r in rows:
        check(len(r['texts'])==len(r['submissions']),'lost transcript')
        check((r['hit'] is None)==(r['keyword'] is None)==(r['state']=='listening'),'latch')
        if r['hit'] is not None:
            check(r['hit']>0 and r['hit']%320==0,'clock')
        if r['state']=='confirmed':
            check(r['starts'][0]<=r['hit']<=r['submissions'][0],'binding')
            word=r['texts'][0].strip().lower().rstrip('.!?').strip()
            check(word in ('stop','cancel','stop now','cancel task','stop opendive')
                  and word.split()[0].upper()==r['keyword'],'confirmation')
        if r['route']=='paced':
            check((r['confirm_ms'] is not None)==(r['state']=='confirmed'),'confirmation time')
            if r['hit'] is not None:
                check(r['wall_ms']>=r['hit']/16,'premature time')
    for route in ['near','webrtc','paced']:
        pos=[r for r in rows if r['route']==route and r['kind']=='stop']
        negative=[r for r in rows if r['route']==route and r['kind']!='stop']
        hits=[r for r in pos if r['keyword']=='STOP']
        lags=[(r['wall_ms'] if route=='paced' else r['hit']/16)-r['onset']/16 for r in hits]
        sent=[r for r in hits if r['submissions']]
        print(route, 'after first submission',sum(r['hit']>r['submissions'][0] for r in sent),
              'hit positions ms',sorted(set(r['hit']/16 for r in hits)))
        if route=='paced':
            print('paced processing beyond packet ms',[round(r['wall_ms']-r['hit']/16,3) for r in hits])
        print(route, 'correct hits',len(hits),'early',sum(x<0 for x in lags),
              'timely',sum(0<=x<=250 for x in lags),'median detected ms',statistics.median(lags) if lags else None,
              'confirmed stop',sum(r['state']=='confirmed' for r in hits),
              'negative pauses',sum(r['hit'] is not None for r in negative),
              'false confirmations',sum(r['state']=='confirmed' for r in negative))
    counts=collections.Counter((r['kind'],r['state']) for r in synth)
    print('Synthetic',dict(counts))

if __name__=='__main__':
    verify(Path(sys.argv[1]),Path(sys.argv[2]))
