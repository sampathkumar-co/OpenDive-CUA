"""Check timestamps, classifiers, case membership and aggregate counts with stdlib."""
from pathlib import Path
from collections import Counter
import json
import sys
from statistics import median

def verify(directory, prior):
    def index(path):
        rows = [json.loads(line) for line in path.read_text().splitlines()]
        mapped = {(r['index'],r['kind']):r for r in rows}
        if len(rows)!=360 or len(mapped)!=360:
            raise ValueError('incomplete data')
        return mapped
    reference, rows = index(prior), index(directory/'rows.jsonl')
    for key,row in rows.items():
        old = reference[key]
        for field in ('input_sha256','onset','quiet','room'):
            if row[field]!=old[field]:
                raise ValueError((key,field))
        if row['arms']['webrtc_cold']['hit']!=old['webrtc']['hit']:
            raise ValueError('cold reproduction')
        for arm,item in row['arms'].items():
            hit = item['hit']
            if hit is not None and (hit%320 or not 0<hit<=32000):
                raise ValueError('frame')
            onset = row['onset']
            if row['kind']=='negative':
                status = 'correct_rejection' if hit is None else 'false_pause'
            elif onset is None:
                status = 'unscorable'
            elif hit is None:
                status = 'miss'
            else:
                status = 'early' if hit<onset else 'late' if hit>onset+4000 else 'timely'
            if status!=item['status']:
                raise ValueError((key,arm,status))
    summary = json.loads((directory/'summary.json').read_text())
    if len(summary)!=105 or len({(s['arm'],s['group'],s['kind']) for s in summary})!=105:
        raise ValueError('incomplete summary')
    for s in summary:
        sub = [r['arms'][s['arm']] for r in rows.values() if r['kind']==s['kind']
               and s['group'] in ('all',r['room'],'quiet' if r['quiet'] else 'normal')]
        if Counter(r['status'] for r in sub)!=s['counts']:
            raise ValueError('aggregate')
        if s['kind']!='negative':
            good = [r['lag_ms'] for r in sub if r['similarity']>=.5]
            if len(good)!=s['aligned'] or (median(good) if good else None)!=s['median_lag_ms']:
                raise ValueError('lag')
            if round(median(r['gain_db'] for r in sub),3)!=s['median_gain_db']:
                raise ValueError('gain')
        if 'pre_hits' in s and sum(r['pre_hit'] is not None for r in sub)!=s['pre_hits']:
            raise ValueError('pre-roll')
        if 'any_false' in s and sum(r['pre_hit'] is not None or r['hit'] is not None for r in sub)!=s['any_false']:
            raise ValueError('warm false pauses')
    for arm in ('webrtc_near','webrtc_cold','webrtc_warm'):
        late = [r['arms'][arm]['hit']-r['onset'] for r in rows.values()
                if r['kind']=='stop' and r['arms'][arm]['status']=='late']
        print(arm,'late',len(late),'within 8 ms of cutoff',sum(x<=4128 for x in late))
    print('Verified 360 inputs, 105 count summaries and archived WebRTC timestamps.')

if __name__=='__main__':
    verify(Path(sys.argv[1]),Path(sys.argv[2]))
