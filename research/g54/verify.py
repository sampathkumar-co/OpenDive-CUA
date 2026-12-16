"""Run with python3 research/g54/verify.py or pass G5.4 and G5.3 folders."""
import json, sys
from pathlib import Path
from collections import Counter

def read(path):
    for part in sorted(path.glob("part-*.jsonl")):
        yield from map(json.loads,part.read_text().splitlines())

def key(r):
    if r['route']=='synthetic':
        return ('synthetic',r['voice'],r['kind'],r.get('expected',r.get('phrase')))
    return (r['route'],r['index'],r['kind'],r['onset'])

def check(test,msg):
    if not test:
        raise ValueError(msg)

def verify(path,previous):
    rows=list(read(path))
    ref=list(read(previous))
    check(len(rows)==len(ref)==len(set(map(key,rows)))==792,'incomplete or duplicate')
    old={key(r):r['pcm_sha256'] for r in ref}
    check(set(old)==set(map(key,rows)),'different cases')
    changed={key(r) for r in rows if old[key(r)]!=r['pcm_sha256']}
    check(changed=={k for k in old if k[:2]==('synthetic','en-us+f3')} and len(changed)==20,'unexpected input mismatch')
    summary=[]
    for route in ('near','webrtc','paced','synthetic'):
        for mode in ('native','bounded'):
            for kind in sorted({r['kind'] for r in rows if r['route']==route}):
                c=Counter()
                for r in rows:
                    if (r['route'],r['kind'])!=(route,kind):
                        continue
                    a=r[mode]
                    p,d,t=a['pause'],a['decision'],a['transcript']
                    check(r['native']['pause']==r['bounded']['pause'],'different pause')
                    check((d is None)==(t is None),'missing text')
                    check(all(v is None or (v>0 and v%320==0) for v in (p,d)),'frame')
                    ok=t in ('stop','stop now','stop opendive','cancel','cancel task') and p is not None and p<=d
                    check(a['confirmed']==ok,'confirmation')
                    c.update(n=1,paused=int(p is not None),confirmed=int(ok),no_final=int(d is None))
                    if kind in ('stop','other','positive'):
                        c['exact']+=int(t==r['expected'])
                    if kind!='stop':
                        continue
                    start=r['onset']
                    def timely(event,sample,ms):
                        if sample is None or sample<start:
                            return False
                        clock=a['wall_'+event] if route=='paced' else sample/16
                        return 0<=clock-start/16<=ms
                    early=timely('pause',p,250)
                    c['pause250']+=int(early)
                    for limit in (250,1200):
                        final=ok and t=='stop' and p>=start and timely('decision',d,limit)
                        c['confirm'+str(limit)]+=int(final)
                        if limit==1200:
                            c['joint']+=int(early and final)
                    c['premature']+=int(p is not None and p<start)
                if kind=='stop':
                    print(route,mode,'joint',c.pop('joint'),'premature',c.pop('premature'),dict(c))
                summary.append(dict(route=route,mode=mode,kind=kind,**c))
    check(summary==json.loads((path/'summary.json').read_text()),'summary mismatch')
    print('Verified 772 matched inputs, 20 changed synthetic clips, decisions and all aggregate counts')

if __name__=='__main__':
    here=Path(__file__).resolve().parent
    verify(*(map(Path,sys.argv[1:]) if len(sys.argv)>1 else (here,here.parent/'g53')))
