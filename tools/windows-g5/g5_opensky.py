"""Paired OpenSky Speech.start replay. No recognizer, OS action, or live microphone."""
import base64
import json
import subprocess
import zipfile
from collections import Counter
from pathlib import Path
import numpy as np
import g51
import g5_holdout as audit
from g51_diagnostic import context

def probe(proc, signal):
    pcm = (np.clip(signal,-1,1)*32767).astype('<i2')
    proc.stdin.write(base64.b64encode(pcm.tobytes()) + b'\n')
    proc.stdin.flush()
    return json.loads(proc.stdout.readline())

def run():
    root = Path(__file__).resolve().parent/'opensky'
    manifest = json.loads(Path('research/g5-audit-a/manifest.json').read_text())
    archive = Path('mini.zip')
    if audit.digest(archive.read_bytes())!=manifest['archive']:
        raise ValueError('corpus changed')
    if audit.digest((root/'speech.js').read_bytes())!='67c511e30270d4443a57f1e700ee28b5e477769dac04111da3ae8db46da0e004':
        raise ValueError('upstream module changed')
    prior = {(x['index'],x['kind']):x for x in map(json.loads,Path('research/g51/second51/paired.jsonl').read_text().splitlines())}
    apply = g51.load_filter(Path('g51.so'))
    output = Path('opensky-results')
    output.mkdir()
    rows = []
    with subprocess.Popen(['node',str(root/'replay.js')],stdin=subprocess.PIPE,stdout=subprocess.PIPE) as proc, zipfile.ZipFile(archive) as z, (output/'paired.jsonl').open('x') as log:
        for case in manifest['cases']:
            i = case['index']
            noise,_,_ = context(z,case,manifest['cases'][(i+1)%120]['render'])
            for kind,render,mic,onset in g51.frames(z,case):
                ref = prior[i,kind]
                if ref['input_sha256']!=audit.digest(mic.tobytes()) or onset!=ref['onset']:
                    raise ValueError('input mismatch')
                if kind=='negative':
                    bg = mic
                row = {k:ref[k] for k in ('index','room','kind','quiet','onset','input_sha256','sparse')}
                for name,signal in [('near',noise+(mic-bg)),('raw',mic),('webrtc',apply(render,mic))]:
                    result = probe(proc,signal)
                    hit = result['starts'][0] if result['starts'] else None
                    result['status'] = audit.classify(onset,hit,kind=='negative')
                    row[name] = result
                rows.append(row)
                print(json.dumps(row),file=log,flush=True)
        proc.stdin.close()
        if proc.wait(timeout=10)!=0:
            raise RuntimeError('node failed')
    if len(rows)!=360 or len({(r['index'],r['kind']) for r in rows})!=360:
        raise ValueError('incomplete trial set')
    for name in ('near','raw','webrtc','sparse'):
        for group in ('all','simple','dense'):
            for kind in ('stop','other','negative'):
                sub = [r for r in rows if r['kind']==kind and group in ('all',r['room'])]
                print('OPENSKY',name,group,kind,dict(Counter(r[name]['status'] for r in sub)))
if __name__=='__main__':
    run()
