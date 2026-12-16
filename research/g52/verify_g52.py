"""Recheck saved outputs with the standard library alone. No audio or model required."""
import collections
import json
import re
import statistics
import sys
from pathlib import Path

def check(condition, reason):
    if not condition:
        raise ValueError(reason)

def word(s):
    return re.sub('[^a-z0-9]+',' ',s.lower()).strip()

def verify(root, reference, manifest):
    cases=json.loads(manifest.read_text())['cases']
    original={(r['index'],r['kind']):r for r in map(json.loads,reference.read_text().splitlines())}
    trials=[json.loads(line) for part in sorted(root.glob('part-*.jsonl')) for line in part.read_text().splitlines()]
    keyed={(r['route'],r['index'],r['kind'],r['paced']):r for r in trials}
    expected={(a,i,k,False) for a in ('near','webrtc') for i in range(120) for k in ('stop','other','negative')}
    expected.update(('webrtc',i,'stop',True) for i in range(12))
    check(len(trials)==732 and set(keyed)==expected,'case coverage')
    for (a,i,k,paced),r in keyed.items():
        source=original[i,k]
        check(r['onset']==source['onset'],'onset')
        check(r['expected']==(None if k=='negative' else cases[i][k].split('/')[1]),'label')
        if paced:
            check(r['pcm_sha256']==keyed[a,i,k,False]['pcm_sha256'],'changed timing input')
        for mode in ('early','final'):
            arm=r[mode]
            for attr in ('starts','submissions'):
                check(arm[attr]==source[a][attr],'segmentation')
            check(len(arm['results'])==len(arm['submissions']),'missing result')
            if mode=='final':
                check([c['end'] for c in arm['calls']]==arm['submissions'],'unexpected work')
            else:
                check([c['end'] for c in arm['calls'] if c['end'] not in arm['submissions']]==source[a]['prepares'],'prefetch')
            for result,end in zip(arm['results'],arm['submissions']):
                check(result['wait']>=0 and (not paced or result['ready']>=end/16),'invalid clock')
    def labels(row,mode):
        return [word(val['text']) for val in row[mode]['results']]
    for a in ['near','webrtc']:
        for k in ['stop','other','negative']:
            sub=[keyed[a,i,k,False] for i in range(120)]
            for mode in ['full','final','early']:
                exact=sum(labels(r,mode)==[r['expected']] for r in sub)
                stops=sum('stop' in labels(r,mode) for r in sub)
                calls=sum(len(r[mode]['calls']) for r in sub)
                print(a,k,mode,exact,stops,calls)
            outcome=collections.Counter(tuple(labels(r,m)==[r['expected']] for m in ['final','early']) for r in sub)
            print('transitions',dict(outcome))
    timed=[keyed['webrtc',i,'stop',True] for i in range(12)]
    for mode in ['final','early']:
        waits=[r[mode]['results'][0]['wait'] for r in timed if r[mode]['results']]
        lags=[r[mode]['results'][0]['ready']-r['onset']/16 for r in timed if labels(r,mode)==['stop']]
        print(mode,'submitted',len(waits),'median wait',statistics.median(waits) if waits else None,
              'exact',len(lags),'timely',sum(0<=x<=250 for x in lags))
    delta=[r['final']['results'][0]['wait']-r['early']['results'][0]['wait'] for r in timed if r['final']['results']]
    print('median paired wait saved',statistics.median(delta) if delta else None)
if __name__=='__main__':
    verify(*map(Path,sys.argv[1:]))
