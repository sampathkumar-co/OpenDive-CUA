"""Fixed, offline speech detectors. Audio positions include frame completion."""
from importlib.metadata import distribution
from pathlib import Path
import hashlib
import numpy as np
import onnxruntime as ort
import webrtcvad


class Silero:
    def __init__(self):
        model = Path(distribution('silero-vad').locate_file('silero_vad/data/silero_vad.onnx'))
        self.sha = hashlib.sha256(model.read_bytes()).hexdigest()
        opts = ort.SessionOptions()
        opts.inter_op_num_threads = opts.intra_op_num_threads = 1
        self.session = ort.InferenceSession(str(model), opts, providers=['CPUExecutionProvider'])

    def __call__(self, signal):
        if not len(signal):
            raise ValueError('Silero requires nonempty input')
        state = np.zeros((2, 1, 128), dtype=np.float32)
        context = np.zeros(64, dtype=np.float32)
        run = 0
        for i, block in enumerate(signal[:len(signal)//512*512].reshape(-1, 512)):
            x = np.concatenate((context, block))[None, :]
            prob, state = self.session.run(None, dict(input=x, state=state, sr=np.array(16000, dtype=np.int64)))
            score = float(prob.item())
            if not 0 <= score <= 1:
                raise ValueError('bad probability')
            context = block[-64:]
            run = run + 1 if score >= .5 else 0
            if run >= 2:
                return (i+1)*512
        return None


def rtc_vad(signal):
    vad = webrtcvad.Vad(2)
    run = 0
    for i, block in enumerate(signal.reshape(-1, 320)):
        pcm = (np.clip(block, -1, 1)*32767).astype('<i2').tobytes()
        run = run + 1 if vad.is_speech(pcm, 16000) else 0
        if run >= 3:
            return (i+1)*320
    return None
