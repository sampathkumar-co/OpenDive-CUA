"""Cross-check the two retired-corpus replays against archived audit A."""
import json
import sys
from pathlib import Path
from collections import Counter

def load(path):
    rows = list(map(json.loads,Path(path).read_text().splitlines()))
    d = {(r['index'],r['kind']):r for r in rows}
    if len(d)!=360 or len(rows)!=360:
        raise ValueError('incomplete replay')
    return d

def require(ok,reason):
    if not ok:
        raise ValueError(reason)

def validate(audit,first,second):
    base = list(map(json.loads,Path(audit).read_text().splitlines()))
    a,b = load(first),load(second)
    require(len(base)==720,'incomplete original')
    for src in base:
        key = src['index'],src['kind']
        arm = 'sensitive' if src['sensitive'] else 'sparse'
        for field in ['room','quiet','onset','input_sha256']:
            require(src[field] == a[key][field] == b[key][field],(key,field))
        for field in ['hit','status']:
            require(src[field]==a[key][arm][field],(key,arm,field))
        for tag in ['sparse','sensitive','raw','webrtc']:
            require(a[key][tag]==b[key][tag],(tag,key))
    for arm in ['sparse','sensitive','raw','webrtc','raw_rtc','clean_rtc','raw_silero','clean_silero']:
        for kind in ['stop','other','negative']:
            for room in ['simple','dense']:
                sub = [r for r in b.values() if r['kind']==kind and r['room']==room]
                require(len(sub)==60,'denominator')
                for row in sub:
                    pos = row[arm]['hit']
                    start = row['onset']
                    step = 512 if 'silero' in arm else 320
                    require(pos is None or (0<pos<=32000 and pos%step==0),'frame bounds')
                    if kind=='negative':
                        expected = 'correct_rejection' if pos is None else 'false_pause'
                    elif start is None:
                        expected = 'unscorable'
                    elif pos is None:
                        expected = 'miss'
                    else:
                        expected = 'early' if pos<start else 'late' if pos-start>4000 else 'timely'
                    require(row[arm]['status']==expected,(row['index'],arm))
                print(arm,kind,room,dict(Counter(r[arm]['status'] for r in sub)))

if __name__=='__main__':
    validate(*sys.argv[1:])
