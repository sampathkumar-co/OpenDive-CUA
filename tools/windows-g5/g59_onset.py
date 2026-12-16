"""Causal noise-relative energy onset detector, independent of speech labels.
Experimental only; never sends STOP or performs actions.
"""
import numpy as np

FRAME = 160  # 10 ms
# Fixed engineering operating point, selected before any recording replay.
# 6 dB rise for three frames, compared with an adaptive low-energy envelope.
RATIO = 4.0
RUN = 3
# Relative change is undefined at zero; one 16-bit PCM quantization step.
EPS = (1 / 32768) ** 2

class Onset:
    def __init__(self):
        self.floor = None
        self.run = 0
        self.latched = False

    def feed(self, block):
        x = np.asarray(block, dtype=np.float64)
        if x.shape != (FRAME,) or not np.all(np.isfinite(x)):
            raise ValueError('invalid 10 ms frame')
        # Remove DC; score only samples already received.
        power = max(float(np.mean((x-x.mean())**2)), EPS)
        if self.floor is None:
            self.floor = power
            return False
        active = power >= RATIO * self.floor and power > EPS
        self.run = self.run + 1 if active else 0
        # Fast downward tracking, slow upward tracking only when not active.
        # No initial fixed-duration calibration, no knowledge of speech onset.
        if power < self.floor:
            self.floor = power
        elif not active:
            self.floor += (power-self.floor)*.01
        self.latched |= self.run >= RUN
        return self.latched


def detect(signal):
    if len(signal) == 0 or len(signal) % FRAME:
        raise ValueError('unaligned signal')
    detector = Onset()
    for i in range(0,len(signal),FRAME):
        if detector.feed(signal[i:i+FRAME]):
            return i+FRAME
    return None
