"""Verify the original evaluation independently of the detector and NumPy."""
import hashlib
import json
from collections import Counter
from pathlib import Path

root = Path(__file__).resolve().parent
def check(ok, reason):
    if not ok:
        raise ValueError(reason)

def read(name, sha):
    data = (root / name).read_bytes().replace(b'\r\n', b'\n')
    check(hashlib.sha256(data).hexdigest() == sha, name)
    return data

manifest = json.loads(read('manifest.json','5de8e80204cd0a28c0bd165cd540731fb701dc6510aa2cad6d55171518361a17'))
summary = json.loads(read('summary.json','2ed63ca26eced42540ae47e5430fcf85279ab9bc4bec3b2091fd5ebd5437d27b'))
rows = [json.loads(s) for s in read('trials.jsonl','bd851301346cf153520fc49ad02453835df82f258a54c7f2698f59105284ba86').splitlines()]
cases = manifest['cases']
check(len(cases)==120 and len(rows)==720 and len(summary)==30, 'incomplete')
def person(name):
    return name.split('/')[-1].split('_nohash_')[0]
people = {person(c[k]) for c in cases for k in ('stop','other')}
playback = {person(c['render']) for c in cases}
check(len(people)==240 and len(playback)==8 and people.isdisjoint(playback), 'speaker overlap')
for name in people | playback:
    bucket = int(hashlib.sha256(('opendive/g5/human-a/v1/'+name).encode()).hexdigest()[:8],16)%10
    check(bucket == 5 if name in playback else bucket < 5, 'reserved speaker')
pairs = {}
for r in rows:
    c = cases[r['index']]
    check(all(r[k]==c[k] for k in ('index','quiet','room')), 'stratum')
    a, b = r['onset'], r['hit']
    if r['kind']=='negative':
        status = 'correct_rejection' if b is None else 'false_pause'
    elif a is None:
        status = 'unscorable'
    elif b is None:
        status = 'miss'
    else:
        status = 'early' if b<a else 'late' if b>a+4000 else 'timely'
    check(status==r['status'], 'wrong label')
    key = (r['index'],r['kind'],r['sensitive'])
    check(key not in pairs, 'duplicate')
    pairs[key] = r
for kind in ('stop','other','negative'):
    outcomes = Counter()
    for i in range(120):
        a,b = [pairs[i,kind,x] for x in (False,True)]
        check(all(a[k]==b[k] for k in ('input_sha256','onset')), 'input mismatch')
        outcomes[tuple(r['status'] in ('timely','correct_rejection') for r in (a,b))] += 1
    print(kind, dict(outcomes))
for s in summary:
    group = [r for r in rows if r['kind']==s['kind'] and r['sensitive']==s['sensitive']
             and s['group'] in ('all',r['room'],'quiet' if r['quiet'] else 'normal')]
    check(len(group)==s['n'] and Counter(r['status'] for r in group)==s['counts'], 'counts')
    lags = sorted((r['hit']-r['onset'])/16 for r in group if r['status'] in ('timely','late'))
    rank = (95*len(group)+99)//100
    check((lags[rank-1] if len(lags)>=rank else None)==s['p95_ms'], 'p95')
print('Verified 720 observations, 360 matched inputs, 30 summaries. No qualification inferred.')
