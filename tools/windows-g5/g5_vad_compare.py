"""Paired fixed VAD comparison; no live microphone or pause/STOP authority.
Reuse the previously frozen generated cases exactly; not an unseen holdout.
No detector receives the speech onset, end, room name, or target phrase.
"""
import argparse, collections, hashlib, json, time
from pathlib import Path
import numpy as np
from g5_interrupt_candidate import CASES,ROOMS,build,RenderAware,stats
from g57_dtln import DTLN
from g5_session import SR,HOP
from g51_vad import Silero,rtc_vad

def summarize(rows):
    assert len(rows)==72 and len({(r['voice'],r['room'],r['kind'],r['index']) for r in rows})==72
    result={}
    for arm in ('raw','dtln','hybrid'):
        result[arm]={}
        for name in ('webrtc','silero'):
            result[arm][name]={}
            for group in ('all',)+ROOMS:
                for category in ('stop','other_speech','echo_only'):
                    subset=[r for r in rows if (group=='all' or r['room']==group) and
                            (r['kind']==category or category=='other_speech' and r['kind'] not in ('stop','echo_only'))]
                    expected={'stop':27,'other_speech':36,'echo_only':9}[category]//(1 if group=='all' else 3)
                    assert len(subset)==expected
                    result[arm][name][group+'_'+category]=dict(collections.Counter(r['arms'][arm][name]['status'] for r in subset))
    return {'scope':'generated PCM; speech onset proposals only, no task authority','trials':len(rows),'arms':result}

def main():
    p=argparse.ArgumentParser()
    for key in ('model','fixtures','reference','output'):p.add_argument(key,type=Path)
    a=p.parse_args()
    model=DTLN(a.model);silero=Silero()
    prior={(r['voice'],r['room'],r['kind'],r['phrase']):r for r in map(json.loads,(a.reference/'trials.jsonl').read_text().splitlines())}
    assert len(prior)==72
    old_hashes=json.loads((a.reference/'fixture_hashes.json').read_text())
    assert old_hashes=={p.name:hashlib.sha256(p.read_bytes()).hexdigest() for p in sorted(a.fixtures.glob('v?-p*.wav'))}
    a.output.mkdir(exist_ok=False,parents=True)
    (a.output/'model.sha256').write_text(silero.sha+'\n')
    from kws_bench import PHRASES
    rows=[]
    with (a.output/'trials.jsonl').open('x') as log:
        for voice in range(3):
            for room in ROOMS:
                for kind,index in CASES:
                    render,mic,onset,end=build(a.fixtures,voice,kind,index,room)
                    digest=hashlib.sha256(mic.tobytes()).hexdigest()
                    old=prior[voice,room,kind,None if index is None else PHRASES[index]]
                    assert old['input_sha256']==digest and old['onset']==onset and old['end']==end
                    clean=np.empty_like(mic);hybrid=np.empty_like(mic)
                    stream=model.stream()
                    class Tap:
                        def feed(self,ref,near):
                            self.last=stream.feed(ref,near);return self.last
                    tap=Tap();candidate=RenderAware(tap)
                    for i in range(0,len(mic),HOP):
                        hybrid[i:i+HOP]=candidate.feed(render[i:i+HOP],mic[i:i+HOP])
                        clean[i:i+HOP]=tap.last
                    arms={}
                    for arm,signal in [('raw',mic),('dtln',clean),('hybrid',hybrid)]:
                        arms[arm]={}
                        for name,detector in [('webrtc',rtc_vad),('silero',silero)]:
                            start=time.perf_counter_ns()
                            hit=detector(signal)
                            arms[arm][name]={'hit':hit,'status':stats(hit,onset,kind!='echo_only'),'cpu_ms':(time.perf_counter_ns()-start)/1e6}
                    row={'voice':voice,'room':room,'kind':kind,'index':index,'onset':onset,'input_sha256':digest,'arms':arms}
                    rows.append(row);print(json.dumps(row),file=log,flush=True)
    summary=summarize(rows)
    (a.output/'summary.json').write_text(json.dumps(summary,indent=2))
    print('G5_VAD_COMPARE '+json.dumps(summary),flush=True)
if __name__=='__main__':main()
