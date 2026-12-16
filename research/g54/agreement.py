"""Exploratory pause only. Run against the paired.jsonl from g5_opensky.py."""
from pathlib import Path
import sys,json
from collections import Counter

class Agreement:
    def __init__(self):
        self.last={}
        self.pause=None
        self.clock=0

    def feed(self,source,end):
        if source not in ('sparse','webrtc') or end<self.clock:
            raise ValueError('invalid source or time')
        self.clock=end
        self.last[source]=end
        if self.pause is None and len(self.last)==2 and end-min(self.last.values())<=4000:
            self.pause=end
        return self.pause

def replay(sparse,starts):
    events=[(v,'webrtc') for v in starts]
    if sparse is not None:
        events.append((sparse,'sparse'))
    detector=Agreement()
    for t,name in sorted(events):
        detector.feed(name,t)
    return detector.pause

if __name__=='__main__':
    assert replay(640,[4640])==4640 and replay(4640,[640])==4640
    assert replay(640,[4641]) is None and replay(None,[320,640]) is None
    assert replay(8000,[640,8320,8640])==8320
    here=Path(__file__).parent
    events=Path(sys.argv[1]) if len(sys.argv)>1 else here/'events.jsonl'
    rows=list(map(json.loads,events.read_text().splitlines()))
    if len(rows)!=360 or {(r['index'],r['kind']) for r in rows}!={(i,k) for i in range(120) for k in ('negative','stop','other')}:
        raise ValueError('incomplete paired replay')
    counts=Counter()
    for r in rows:
        t=replay(r['sparse']['hit'],r['webrtc']['starts'])
        s=r['onset']
        status=('reject' if s is None else 'miss') if t is None else (
            'false' if s is None else 'early' if t<s else 'timely' if t-s<=4000 else 'late')
        counts[r['kind'],status]+=1
    print(counts)
