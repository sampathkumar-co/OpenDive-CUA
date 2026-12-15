"""Experimental fail-closed speech-onset gate. Synthetic aligned playback only.
A pause request is not a recognized STOP. No automatic resume and no computer actions.
"""
import argparse, json, math, time
from pathlib import Path
import numpy as np
from kws_bench import clip, ROWS, SR
FRAME=320 # 20 ms
HISTORY=SR//5 # 200 ms render reference
class PauseGate:
    def __init__(self):
        self.run=0
        self.latched=False
    def feed(self, frame, ref):
        # Reference holds past render samples plus current frame; only causal delays.
        # Fit one delayed scalar echo path; no future audio or known fixture delay.
        windows=np.lib.stride_tricks.sliding_window_view(ref,FRAME)[::16]
        energy=np.einsum('ij,ij->i',windows,windows)
        corr=windows@frame
        gain=np.clip(corr/np.maximum(energy,1e-7),0,1.5)
        scores=2*gain*corr-gain*gain*energy
        j=int(np.argmax(scores))
        residual=frame-gain[j]*windows[j]
        rms=float(np.sqrt(np.mean(residual*residual)))
        if rms>=.018:self.run+=1
        else:self.run=0
        if self.run>=3:self.latched=True
        return self.latched,rms

class SparsePauseGate(PauseGate):
    """Greedy causal echo fit using only rendered history and current mic block."""
    def __init__(self, sensitive=False):
        super().__init__()
        self.sensitive = sensitive
        self.rooms = {}
        self.peaks = np.zeros((5, 5))
        self.strong = 0
        self.floor = None
        self.window = np.hanning(FRAME)

    def feed(self, frame, ref):
        # Fit over up to 120 ms, score only the newest 20 ms. No lookahead.
        x = np.concatenate((getattr(self, "past", frame[:0]), frame))
        self.past = x[-5*FRAME:]
        ref = np.concatenate((getattr(self, "history", ref[:0]), ref))
        self.history = ref[:-HISTORY][-5*FRAME:]
        size = len(x)
        power = np.cumsum(np.r_[0., ref.astype(np.float64)**2])
        norm = np.sqrt(np.maximum(power[size:] - power[:-size], 1e-7))
        # Retain a good room estimate during ambiguous voiced frames.
        best = frame
        for old_taps, old_gains in self.rooms.items():
            prediction_error = frame - np.column_stack([ref[t+size-FRAME:t+size] for t in old_taps]) @ old_gains
            if prediction_error @ prediction_error < best @ best:
                best = prediction_error
        # Competing raw and differentiated fits help with periodic playback. Stop searching
        # once residual power is below the pause threshold.
        # In stable rooms, reuse a verified low-error estimate.
        for attempt in range(2):
            if self.sensitive and best @ best < FRAME * .009**2:
                break
            if not self.sensitive and attempt and best @ best < FRAME * .018**2:
                break
            if attempt:
                # First difference suppresses long vowel correlations.
                high = np.diff(ref)
                energy = np.cumsum(np.r_[0., high.astype(np.float64)**2])
                weight = np.sqrt(np.maximum(energy[size-1:] - energy[:1-size], 1e-7))
            residual = x
            taps = []
            for _ in range(5):
                if not attempt:
                    correlation = np.correlate(ref, residual, 'valid') / norm
                else:
                    correlation = np.correlate(high, np.diff(residual), 'valid') / weight
                j = int(np.argmax(np.abs(correlation)))
                if j in taps or abs(correlation[j]) < .04:
                    break
                taps.append(j)
                basis = np.column_stack([ref[t:t+size] for t in taps])
                gains = np.linalg.lstsq(basis, x, rcond=1e-4)[0]
                if np.sum(np.abs(gains)) > 2.5:
                    break
                residual = x - basis @ gains
                candidate = residual[-FRAME:]
                if candidate @ candidate < best @ best:
                    best = candidate
                    if best @ best < FRAME * .012**2:
                        key = tuple(taps)
                        self.rooms.pop(key, None)
                        self.rooms[key] = gains
                        if len(self.rooms) > 8:
                            del self.rooms[next(iter(self.rooms))]
        rms = float(np.sqrt(np.mean(best**2)))
        self.run = self.run + 1 if rms >= .018 else 0
        if self.sensitive:
            # Fricatives may be quieter than the broadband threshold. Require
            # three of five frames with a high-frequency peak above both
            # the estimated noise floor and the lower-frequency energy.
            spectrum = np.abs(np.fft.rfft(best * self.window))**2
            bands = spectrum[:160].reshape(8,20).mean(axis=1)
            if self.floor is None:
                self.floor = max(np.median(bands), 1e-8)
            ambient = np.median(bands)
            if ambient < self.floor * 1.5:
                self.floor = .94 * self.floor + .06 * ambient
            # Suppress stationary tones and diffuse broadband noise. Require
            # energy concentrated in a band but not a single narrow line.
            dominant = int(np.argmax(spectrum))
            line = np.sum(spectrum[max(0, dominant-1):dominant+2])
            tonal = line > .78 * np.sum(spectrum)
            flatness = np.exp(np.mean(np.log(spectrum + 1e-12))) / (np.mean(spectrum) + 1e-12)
            diffuse = flatness > .39 or (np.argmax(bands) == 7 and flatness > .28)
            if tonal or (diffuse and (np.mean(bands[:2]) > 1.6 * self.floor or np.mean(bands[6:]) > 1.7 * self.floor)):
                self.run = 0
                self.strong = 0
                self.peaks[:-1] = self.peaks[1:]
                self.peaks[-1] = 0
                return self.latched, rms
            # Two strong low-band frames indicate a possible voiced onset.
            strong = rms >= .018 and bands[:3].mean() > 5.0 * self.floor
            self.strong = self.strong + 1 if strong else 0
            self.latched |= self.strong >= 2
            ratio = bands[3:] / max(self.floor, .65 * np.mean(bands[:3]), 1e-8)
            self.peaks[:-1] = self.peaks[1:]
            self.peaks[-1] = np.minimum(ratio, 5.)
            # Require persistent energy in one band, discount isolated transients.
            evidence = np.maximum(self.peaks - 1.4, 0.)
            self.latched |= bool(np.any((np.sum(self.peaks > 1.9, axis=0) >= 3)
                                         & (evidence.sum(axis=0) > 6.)))
        self.latched |= self.run >= 3
        return self.latched, rms

def main():
    p=argparse.ArgumentParser();p.add_argument('--fixtures',required=True,type=Path);p.add_argument('--stress',action='store_true');p.add_argument('--sparse',action='store_true')
    p.add_argument('--random-room',action='store_true')
    p.add_argument('--room-seed',type=int,default=998142)
    p.add_argument('--paced',action='store_true')
    p.add_argument('--sensitive',action='store_true')
    p.add_argument('--speech-gain',type=float,default=.7)
    p.add_argument('--noise-seed',type=int,default=55151215)
    a=p.parse_args()
    if a.sensitive and not a.sparse:p.error('--sensitive requires --sparse')
    if not 0 < a.speech_gain <= 1:p.error('invalid speech gain')
    if a.random_room and a.stress:p.error('choose one room')
    rng=np.random.default_rng(a.noise_seed)
    rooms=np.random.default_rng(a.room_seed)
    results=[]
    for k in range(3):
        for j,(first,stop) in enumerate(ROWS):
            voice=clip(a.fixtures/f'v{k}-p{stop}.wav')
            ordinary=clip(a.fixtures/f'v{k}-p8.wav')
            reply=clip(a.fixtures/f'v{k}-p9.wav')
            delay=(40,100,160)[(j+k)%3]*16+(7 if a.stress else 0)
            gain=(.25,.5,.8)[(j+2*k)%3]
            onset=SR//2
            if a.random_room:
                delay=int(rooms.integers(320,1850))
                gain=float(rooms.uniform(.2,.85))
                onset=int(rooms.integers(3500,12500))
                paths=[(delay+int(rooms.integers(43,1250)),gain*float(rooms.uniform(-.55,.55))) for _ in range(2)]
            for mode in ('stop','echo_only','ordinary'):
                speech=voice if mode=='stop' else ordinary if mode=='ordinary' else np.zeros(len(voice),np.float32)
                n=max(len(reply)+delay,onset+len(speech))+SR//2
                n=math.ceil(n/FRAME)*FRAME
                render=np.zeros(n,np.float32);render[:len(reply)]=reply
                mic=rng.normal(0,.008 if a.stress or a.random_room else .002,n).astype(np.float32)
                mic[delay:delay+len(reply)]+=reply*gain
                if a.stress:
                    echo2=delay+387
                    size=min(len(reply),n-echo2)
                    mic[echo2:echo2+size]+=reply[:size]*gain*.6
                if a.random_room:
                    for offset,level in paths:
                        mic[offset:offset+len(reply)]+=reply*level
                mic[onset:onset+len(speech)]+=speech*a.speech_gain
                ref=np.pad(render,(HISTORY,0))
                gate=SparsePauseGate(a.sensitive) if a.sparse else PauseGate();det=None;cpu=[];max_rms=0
                # Arm from the beginning of output; do not ignore echo before onset.
                epoch=time.perf_counter()
                missed=0
                for i in range(0,n,FRAME):
                    due=epoch+(i+FRAME)/SR
                    if a.paced:
                        time.sleep(max(0,due-time.perf_counter()))
                    t=time.perf_counter()
                    hit,rms=gate.feed(mic[i:i+FRAME],ref[i:i+HISTORY+FRAME])
                    cpu.append((time.perf_counter()-t)*1000);max_rms=max(max_rms,rms)
                    now=time.perf_counter()
                    if a.paced and now > due+FRAME/SR:missed+=1
                    if hit:
                        det=((now-epoch) if a.paced else (i+FRAME)/SR)*1000
                        break
                active=np.flatnonzero(np.abs(speech)>.018/a.speech_gain)
                actual_onset=(onset+int(active[0]))/SR*1000 if len(active) else None
                lag=det-actual_onset if det is not None and actual_onset is not None else None
                correct=(det is None) if mode=='echo_only' else (lag is not None and 0<=lag<=250 and (i+FRAME)*1000/SR >= actual_onset)
                row={'kind':'trial','gain':a.speech_gain,'noise_seed':a.noise_seed,'sensitive':a.sensitive,'paced':a.paced,'missed_frames':missed if a.paced else None,'sparse':a.sparse,'room_seed':a.room_seed,'random_room':a.random_room,'voice':k,'case':j,'mode':mode,'delay_ms':delay/16,'echo_gain':gain,'pause_ms':det,'speech_onset_ms':actual_onset,'onset_to_pause_ms':round(lag,3) if lag is not None else None,'correct':correct,'max_cpu_ms':round(max(cpu),3)}
                results.append(row);print(json.dumps(row),flush=True)
    for mode in ('stop','echo_only','ordinary'):
        r=[x for x in results if x['mode']==mode];lags=sorted(x['onset_to_pause_ms'] for x in r if x['correct'] and x['onset_to_pause_ms'] is not None)
        print(json.dumps({'kind':'summary','gain':a.speech_gain,'noise_seed':a.noise_seed,'sensitive':a.sensitive,'paced':a.paced,'sparse':a.sparse,'room_seed':a.room_seed,'random_room':a.random_room,'mode':mode,'n':len(r),'correct':sum(x['correct'] for x in r),'p95_correct_only_ms':lags[math.ceil(.95*len(lags))-1] if lags else None,'p95_onset_to_pause_ms':lags[math.ceil(.95*len(lags))-1] if lags and len(lags)==len(r) else None,'scope':'multipath_synthetic_echo_simulation_no_worker_integration' if a.stress or a.random_room else 'single_path_synthetic_echo_simulation_no_worker_integration'}),flush=True)
if __name__=='__main__':main()

