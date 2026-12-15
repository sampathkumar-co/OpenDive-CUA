"""Offline replay of retired audit A. No new speakers, live capture, or worker."""
import argparse
import collections
import ctypes as C
import json
import math
import statistics
import zipfile
from pathlib import Path

import numpy as np
import g5_holdout as audit

ROOT = Path(__file__).resolve().parent
SR = 16000
FRAME = 320


def load_filter(path):
    func = C.CDLL(str(path.resolve())).cancel_echo
    ptr = np.ctypeslib.ndpointer(dtype=np.float32, ndim=1, flags='C_CONTIGUOUS')
    func.argtypes = [ptr, ptr, ptr, C.c_size_t]
    func.restype = C.c_int

    def apply(render, mic):
        if len(render) != len(mic) or not len(mic) or len(mic) % 160:
            raise ValueError('unaligned streams')
        result = np.empty_like(mic)
        code = func(render, mic, result, len(mic))
        if code:
            raise RuntimeError(f'WebRTC error {code}')
        return result
    return apply


def frames(z, case):
    # Rebuild inputs exactly, then check every microphone hash before scoring.
    rng = np.random.default_rng(case['seed'])
    start = int(rng.integers(3200, 8000))
    n = SR * 2
    playback, _ = audit.normalize(audit.read_pcm(z, case['render']), .15)
    render = np.resize(playback, n)
    delay = int(rng.integers(350, 2100))
    impulse = np.zeros(3200)
    impulse[delay] = rng.uniform(.25, .75)
    impulse[delay+315] = impulse[delay] * -.32
    if case['room'] == 'dense':
        tail = np.arange(1050)
        impulse[delay+1:delay+1051] += rng.normal(0, .014, len(tail))*np.exp(-tail/530)
    background = np.convolve(render, impulse)[:n] + rng.normal(0, .006, n)
    for kind in ('negative', 'stop', 'other'):
        mic = background.copy()
        onset = None
        if kind != 'negative':
            speech, offset = audit.normalize(audit.read_pcm(z, case[kind]), .035 if case['quiet'] else .11)
            mic[start:start+len(speech)] += speech
            onset = start + offset if offset is not None else None
        yield kind, render.astype(np.float32), np.clip(mic, -1, 1).astype(np.float32), onset


def pause(audio):
    # Same 3 consecutive 20 ms RMS blocks as the original sparse detector.
    run = 0
    for index, block in enumerate(audio.reshape(-1, FRAME)):
        run = run+1 if np.sqrt(np.mean(block**2)) >= .018 else 0
        if run >= 3:
            return (index+1)*FRAME
    return None


def report(rows):
    for arm in ('sparse', 'sensitive', 'raw', 'webrtc', 'raw_rtc', 'clean_rtc', 'raw_silero', 'clean_silero'):
        for group in ('all','simple','dense','quiet','normal'):
            for kind in ('stop','other','negative'):
                if group in ('quiet','normal') and kind=='negative':
                    continue
                sub = [r for r in rows if r['kind']==kind and group in
                       ('all',r['room'],'quiet' if r['quiet'] else 'normal')]
                if len(sub) != (120 if group=='all' else 60):
                    raise ValueError('invalid denominator')
                counts = collections.Counter(r[arm]['status'] for r in sub)
                lags = sorted((r[arm]['hit']-r['onset'])/16 for r in sub
                              if r[arm]['status'] in ('timely','late'))
                rank = math.ceil(len(sub)*.95)
                out = dict(arm=arm, group=group, kind=kind, counts=dict(counts),
                           p95_ms=lags[rank-1] if len(lags)>=rank else None)
                if kind=='negative' and arm=='webrtc':
                    out['median_background_reduction_db'] = round(statistics.median(
                        r['reduction_db'] for r in sub), 3)
                yield out


def run(archive, library, evidence, output):
    manifest = json.loads((evidence/'manifest.json').read_text())
    if audit.digest(archive.read_bytes()) != manifest['archive']:
        raise ValueError('corpus checksum')
    if audit.digest((ROOT/'g5_holdout.py').read_bytes()) != manifest['script']:
        raise ValueError('replay dependency changed')
    old = {(r['index'],r['kind'],r['sensitive']): r for r in
           map(json.loads, (evidence/'trials.jsonl').read_text().splitlines())}
    if len(old)!=720:
        raise ValueError('missing comparison data')
    apply = load_filter(library)
    output.mkdir(exist_ok=False)
    from g51_vad import Silero, rtc_vad
    silero = Silero()
    (output/'model.sha256').write_text(silero.sha+'  silero_vad.onnx\n')
    print('G51_MODEL', silero.sha)
    rows = []
    with zipfile.ZipFile(archive) as z, (output/'paired.jsonl').open('x') as log:
        for case in manifest['cases']:
            for kind, render, mic, onset in frames(z,case):
                row = dict(index=case['index'],kind=kind,room=case['room'],quiet=case['quiet'],
                           input_sha256=audit.digest(mic.tobytes()),onset=onset)
                for arm, sensitive in [('sparse',False),('sensitive',True)]:
                    ref = old[case['index'],kind,sensitive]
                    if ref['onset']!=onset or ref['input_sha256']!=row['input_sha256']:
                        raise ValueError(f"input mismatch {case['index']} {kind}")
                    row[arm] = dict(hit=ref['hit'],status=ref['status'])
                clean = apply(render,mic)
                for arm, signal in [('raw',mic),('webrtc',clean)]:
                    hit = pause(signal)
                    row[arm] = dict(hit=hit,status=audit.classify(onset,hit,kind=='negative'))
                for prefix, signal in [('raw',mic),('clean',clean)]:
                    for name, detect in [('rtc',rtc_vad),('silero',silero)]:
                        hit = detect(signal)
                        row[prefix+'_'+name] = dict(hit=hit,status=audit.classify(onset,hit,kind=='negative'))
                if kind=='negative':
                    row['reduction_db'] = 10*math.log10((np.mean(mic**2)+1e-15)/(np.mean(clean**2)+1e-15))
                rows.append(row)
                print(json.dumps(row),file=log,flush=True)
    summary = list(report(rows))
    (output/'summary.json').write_text(json.dumps(summary,indent=2))
    for result in summary:
        print('G51_RESULT',json.dumps(result))


if __name__=='__main__':
    parser = argparse.ArgumentParser()
    for name in ('archive','library','evidence','output'):
        parser.add_argument(name,type=Path)
    run(**vars(parser.parse_args()))
