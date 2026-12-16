"""Matched diagnostics on retired audit A. No device access, delay correction or tuning."""
import ctypes as C
import json
import statistics
import zipfile
from collections import Counter
from pathlib import Path
import numpy as np
import g51 as base
import g5_holdout as audit

SR = 16000
N = 2 * SR
SOURCE = Path('research/g5-audit-a')
ARCHIVE = Path('mini.zip')
PRIOR = Path('research/g51/second51/paired.jsonl')
OUT = Path('diagnostics')


def speex_filter():
    lib = C.CDLL('libspeexdsp.so.1')
    ptr = np.ctypeslib.ndpointer(dtype=np.int16, ndim=1, flags='C_CONTIGUOUS')
    lib.speex_echo_state_init.argtypes = [C.c_int, C.c_int]
    lib.speex_echo_state_init.restype = C.c_void_p
    lib.speex_echo_state_destroy.argtypes = [C.c_void_p]
    lib.speex_echo_state_destroy.restype = None
    lib.speex_echo_ctl.argtypes = [C.c_void_p, C.c_int, C.c_void_p]
    lib.speex_echo_ctl.restype = C.c_int
    lib.speex_echo_cancellation.argtypes = [C.c_void_p, ptr, ptr, ptr]
    lib.speex_echo_cancellation.restype = None

    def apply(reference, mic):
        if len(reference) != len(mic) or len(mic) % 160:
            raise ValueError('frame alignment')
        r, x = [np.rint(np.clip(track,-1,1)*32767).astype(np.int16) for track in (reference,mic)]
        y = np.empty_like(x)
        state = lib.speex_echo_state_init(160, SR//4)
        if not state:
            raise MemoryError('echo state')
        try:
            rate = C.c_int(SR)
            if lib.speex_echo_ctl(state, 24, C.byref(rate)):  # SPEEX_ECHO_SET_SAMPLING_RATE
                raise RuntimeError('sample rate')
            for i in range(0,len(x),160):
                lib.speex_echo_cancellation(state,x[i:i+160],r[i:i+160],y[i:i+160])
        finally:
            lib.speex_echo_state_destroy(state)
        return y.astype(np.float32)/32767
    return apply


def context(z, case, alternate):
    # Reconstruct only the noise and impulse for controls. Reuse base.frames for scored input.
    rng = np.random.default_rng(case['seed'])
    rng.integers(3200,8000)
    delay = int(rng.integers(350,2100))
    h = np.zeros(3200)
    h[delay] = rng.uniform(.25,.75)
    h[delay+315] = h[delay]*-.32
    if case['room']=='dense':
        h[delay+1:delay+1051] += rng.normal(0,.014,1050)*np.exp(-np.arange(1050)/530)
    noise = rng.normal(0,.006,N)
    # Prior playback is a different render recording. Leave the final 200 ms silent
    # on the render channel so there is no missing echo tail at the boundary.
    x = np.resize(audit.normalize(audit.read_pcm(z,alternate),.15)[0],N)
    x[-3200:] = 0
    y = np.convolve(x,h)[:N] + rng.normal(0,.006,N)
    return noise.astype(np.float32), x.astype(np.float32), np.clip(y,-1,1).astype(np.float32)


def transfer(voice, delta):
    # Difference of paired outputs with/without speech is a response proxy for a nonlinear filter.
    # Lag is descriptive only. The scored clock uses actual frame completion with no offset.
    x = voice.astype(float)
    y = delta.astype(float)
    power = x@x
    if power <= 0:
        raise ValueError('missing voice')
    corr = np.fft.irfft(np.fft.rfft(y,65536)*np.conj(np.fft.rfft(x,65536)),65536)[:3201]
    lag = int(np.argmax(np.abs(corr)))
    similarity = abs(corr[lag])/np.sqrt(max(power*(y@y),1e-24))
    gain = 20*np.log10(max(abs(corr[lag])/power,1e-9))
    return dict(lag_ms=lag/16, similarity=round(float(similarity),5), gain_db=round(float(gain),3))


def run_case(z, case, alternate, prior, filters):
    noise, pre_r, pre_m = context(z,case,alternate)
    outputs = {}
    for kind, render, mic, onset in base.frames(z,case):
        old = prior[case['index'],kind]
        if audit.digest(mic.tobytes())!=old['input_sha256'] or onset!=old['onset']:
            raise ValueError('changed recording')
        if kind=='negative':
            background = mic
        voice = mic - background
        result = {k:old[k] for k in ('index','room','quiet','kind','onset','input_sha256')}
        arms = {}
        for name, fn in filters.items():
            for condition in ('near','cold','warm'):
                if name=='raw' and condition!='near':
                    continue
                if condition=='near':
                    processed = fn(np.zeros_like(render),noise+voice)
                elif condition=='cold':
                    processed = fn(render,mic)
                else:
                    processed = fn(np.r_[pre_r,render],np.r_[pre_m,mic])
                if not np.all(np.isfinite(processed)):
                    raise ValueError('invalid filter output')
                scored = processed[-N:]
                hit = base.pause(scored)
                item = dict(hit=hit,status=audit.classify(onset,hit,kind=='negative'))
                if name=='webrtc' and condition=='cold' and hit!=old['webrtc']['hit']:
                    raise ValueError('cold control failed to reproduce')
                if condition=='warm':
                    item['pre_hit'] = base.pause(processed[:N])
                key = name+'_'+condition
                if kind=='negative':
                    outputs[key] = scored.copy()
                else:
                    item.update(transfer(voice,scored-outputs[key]))
                arms[key] = item
        result['arms'] = arms
        yield result


def summary(rows):
    if len(rows)!=360 or len({(r['index'],r['kind']) for r in rows})!=360:
        raise ValueError('incomplete data')
    for key in rows[0]['arms']:
        for group in ('all','simple','dense','quiet','normal'):
            for kind in ('stop','other','negative'):
                sub = [r['arms'][key] for r in rows if r['kind']==kind and group in
                       ('all',r['room'],'quiet' if r['quiet'] else 'normal')]
                if len(sub)!=(120 if group=='all' else 60):
                    raise ValueError('denominator')
                s = dict(arm=key,group=group,kind=kind,counts=dict(Counter(x['status'] for x in sub)))
                if kind!='negative':
                    reliable = [x for x in sub if x['similarity']>=.5]
                    s['aligned'] = len(reliable)
                    s['median_lag_ms'] = statistics.median(x['lag_ms'] for x in reliable) if reliable else None
                    s['median_gain_db'] = round(statistics.median(x['gain_db'] for x in sub),3)
                elif key.endswith('warm'):
                    s['pre_hits'] = sum(x['pre_hit'] is not None for x in sub)
                    s['any_false'] = sum(x['pre_hit'] is not None or x['hit'] is not None for x in sub)
                yield s


def main():
    manifest = json.loads((SOURCE/'manifest.json').read_text())
    if audit.digest(ARCHIVE.read_bytes()) != manifest['archive']:
        raise ValueError('archive checksum')
    cases = manifest['cases']
    prior = {(x['index'],x['kind']):x for x in map(json.loads,PRIOR.read_text().splitlines())}
    filters = dict(raw=lambda r,m:m, webrtc=base.load_filter(Path('g51.so')), speex=speex_filter())
    rows = []
    OUT.mkdir()
    with zipfile.ZipFile(ARCHIVE) as z, (OUT/'rows.jsonl').open('x') as log:
        for i,c in enumerate(cases):
            alternate = cases[(i+1)%len(cases)]['render']
            if alternate == c['render']:
                raise ValueError('duplicate preamble')
            for row in run_case(z,c,alternate,prior,filters):
                rows.append(row)
                print(json.dumps(row),file=log,flush=True)
    stats = list(summary(rows))
    (OUT/'summary.json').write_text(json.dumps(stats,indent=2))
    for row in stats:
        if row['group']=='all':
            print('DIAG',json.dumps(row))

if __name__=='__main__':
    main()
