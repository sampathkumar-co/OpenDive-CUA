"""Synthetic non-speech stress probes. No device input or action execution."""
import json
import numpy as np
from barge_in_bench import SparsePauseGate, SR, FRAME, HISTORY

def run():
    for kind in ("background", "impulse", "tone", "noise_step", "band_noise"):
        for seed in range(10):
            rng = np.random.default_rng(1900 + seed)
            frame_count = 80
            mic = rng.normal(0, .008, FRAME * frame_count).astype(np.float32)
            start = 25 * FRAME
            tail = mic[start:]
            if kind == "impulse":
                tail[0] += .5
            elif kind == "tone":
                tail[:8*FRAME] += .04 * np.sin(2*np.pi*(450+100*seed)*np.arange(8*FRAME)/SR)
            elif kind == "noise_step":
                tail *= 2.5
            elif kind == "band_noise":
                noise = rng.normal(0, .006, len(tail)+1)
                tail += np.diff(noise)
            gate = SparsePauseGate(sensitive=True)
            ref = np.zeros(HISTORY + FRAME, dtype=np.float32)
            hit = None
            for i, frame in enumerate(mic.reshape(-1, FRAME)):
                if gate.feed(frame, ref)[0]:
                    hit = i
                    break
            print(json.dumps(dict(kind=kind, seed=seed, pause_frame=hit)))
if __name__ == "__main__":
    run()
