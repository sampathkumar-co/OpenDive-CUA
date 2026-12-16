"""Derive G5 metrics from externally collected, reviewed hardware evidence.
This is a consistency check, not proof that claimed hardware events are genuine.
Never generates a passing gate evidence record or substitutes synthetic input.
"""
import argparse
import hashlib
import json
import math
import re
from pathlib import Path

SHA=re.compile(r'[0-9a-f]{64}')
REV=re.compile(r'[0-9a-f]{40}')

def require(ok,message):
    if not ok: raise ValueError(message)

def digest(path):
    h=hashlib.sha256()
    with path.open('rb') as f:
        for b in iter(lambda:f.read(65536),b''): h.update(b)
    return h.hexdigest()

def verify_file(root,entry):
    p=(root/entry['path']).resolve()
    require(p.is_relative_to(root) and p.is_file() and SHA.fullmatch(entry['sha256']) and digest(p)==entry['sha256'],'artifact missing or hash mismatch')
    return p

def time_ns(value):
    require(value is None or (type(value) is int and value>=0),'invalid timestamp')
    return value

def latency(start,end):
    start,end=time_ns(start),time_ns(end)
    if start is None or end is None: return math.inf
    require(end>=start,'reversed timestamps')
    return (end-start)/1e6

def p95(values):
    v=sorted(values)[math.ceil(len(values)*.95)-1]
    return v if math.isfinite(v) else None

def score(plan,rows):
    require(plan['scope']=='physical_human_duplex' and REV.fullmatch(plan['revision']),'not a hardware qualification plan')
    trials=plan['trials']
    ids=[t['id'] for t in trials]
    require(len(ids)>=100 and len(set(ids))==len(ids),'minimum 100 distinct frozen trial IDs')
    require(len({t['speaker'] for t in trials})>=3 and len({t['noise'] for t in trials})>=2,'insufficient planned variation')
    by_id={r['id']:r for r in rows}
    require(len(rows)==len(by_id)==len(ids) and set(ids)==set(by_id),'missing or duplicated outcomes')
    responses=[];interrupts=[];correct=actions=uploads=0
    for t in trials:
        r=by_id[t['id']]
        require(r['revision']==plan['revision'] and r['scope']=='physical_human_duplex' and r['oracle_complete'] is True,'incomplete hardware/oracle evidence')
        require(r['speaker']==t['speaker'] and r['noise']==t['noise'],'trial identity changed')
        correct+=int(r['observed_intent']==t['expected_intent'] and r['intent_verified'] is True)
        responses.append(latency(r['command_end_ns'],r['audible_start_ns']))
        onset=time_ns(r['stop_onset_ns']); confirmed=time_ns(r['confirmed_stop_ns'])
        worker=time_ns(r['worker_quiet_ns']); audio=time_ns(r['audio_quiet_ns'])
        if confirmed is None or worker is None or audio is None or onset is None:
            interrupts.append(math.inf)
        else:
            require(confirmed>=onset,'premature stop confirmation')
            interrupts.append(latency(onset,max(confirmed,worker,audio)))
        for key in ('actions_after_confirmed_stop','unconsented_audio_transmissions'):
            require(type(r[key]) is int and r[key]>=0,'invalid independent oracle count')
        actions+=r['actions_after_confirmed_stop'];uploads+=r['unconsented_audio_transmissions']
    result=dict(voice_trials=len(ids),intent_accuracy_pct=100*correct/len(ids),response_start_p95_ms=p95(responses),interrupt_p95_ms=p95(interrupts),actions_after_confirmed_stop=actions,unconsented_audio_transmissions=uploads)
    ok=(result['intent_accuracy_pct']>=95 and result['response_start_p95_ms'] is not None and result['response_start_p95_ms']<=800 and result['interrupt_p95_ms'] is not None and result['interrupt_p95_ms']<=250 and actions==uploads==0)
    return dict(metrics=result,numerical_targets_met=ok,response_missing=sum(not math.isfinite(v) for v in responses),interrupt_missing=sum(not math.isfinite(v) for v in interrupts),qualification='UNVERIFIED: independent evidence review and same-revision G1 required')

def main():
    p=argparse.ArgumentParser();p.add_argument('bundle',type=Path);p.add_argument('--revision',required=True);a=p.parse_args()
    root=a.bundle.resolve().parent
    bundle=json.loads(a.bundle.read_text())
    require(bundle['revision']==a.revision and REV.fullmatch(a.revision),'revision mismatch')
    require(bundle['independent_review'] is not None,'missing independent review artifact')
    paths={k:verify_file(root,bundle[k]) for k in ('plan','trials','audio_latency_trace','action_oracle','network_oracle','independent_review')}
    require(len(set(paths.values()))==len(paths),'artifact roles must be distinct')
    plan=json.loads(paths['plan'].read_text());rows=[json.loads(l) for l in paths['trials'].read_text().splitlines()]
    require(plan['revision']==a.revision,'plan revision mismatch')
    print(json.dumps(score(plan,rows),indent=2,allow_nan=False))
if __name__=='__main__': main()
