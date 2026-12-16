"""Causal DTLN-AEC adapter for development-only paired replay.

Algorithm follows Westhausen/Meyer, ICASSP 2021, MIT licensed reference
https://github.com/breizhn/DTLN-aec/blob/9d24e128b4f409db18227b8babb343016625921f/run_aec.py
Original authors retain copyright. Uses the published model weights unmodified.
"""
import numpy as np

BLOCK = 512
HOP = 128

class DTLN:
    def __init__(self, prefix):
        from ai_edge_litert.interpreter import Interpreter
        self.models = [Interpreter(model_path=str(prefix)+f"_{n}.tflite",num_threads=1)
                       for n in (1,2)]
        for model in self.models:
            model.allocate_tensors()
        self.inputs = [m.get_input_details() for m in self.models]
        self.outputs = [m.get_output_details() for m in self.models]
        for i, (ins,outs) in enumerate(zip(self.inputs,self.outputs)):
            width = 257 if i==0 else BLOCK
            if len(ins)!=3 or len(outs)!=2:
                raise ValueError("unexpected model signature")
            for tensor in (ins[0],ins[2],outs[0]):
                if tuple(tensor["shape"])!=(1,1,width) or tensor["dtype"]!=np.float32:
                    raise ValueError("unexpected feature tensor")
            if tuple(ins[1]["shape"])!=tuple(outs[1]["shape"]):
                raise ValueError("unexpected recurrent state")

    def stream(self):
        return Stream(self)

    def apply(self, render, mic, timing=None):
        if len(render)!=len(mic) or not len(mic) or len(mic)%HOP:
            raise ValueError("unaligned mono streams")
        if not np.all(np.isfinite(render)) or not np.all(np.isfinite(mic)):
            raise ValueError("nonfinite input")
        stream=self.stream()
        result=np.empty(len(mic),np.float32)
        for offset in range(0,len(mic),HOP):
            if timing is not None: timing.begin()
            result[offset:offset+HOP]=stream.feed(render[offset:offset+HOP],mic[offset:offset+HOP])
            if timing is not None: timing.end()
        if not np.all(np.isfinite(result)):
            raise RuntimeError("invalid model output")
        return result

class Stream:
    """Single-owner recurrent state; do not interleave streams on one interpreter."""
    def __init__(self, model):
        self.model=model
        self.states=[np.zeros(ins[1]["shape"],np.float32) for ins in model.inputs]
        self.capture,self.reference,self.overlap=[np.zeros(BLOCK,np.float32) for _ in range(3)]

    def infer(self,i,a,b):
        m,ins,outs=self.model.models[i],self.model.inputs[i],self.model.outputs[i]
        for slot,data in ((0,a),(1,self.states[i]),(2,b)):
            m.set_tensor(ins[slot]["index"],data)
        m.invoke()
        self.states[i]=m.get_tensor(outs[1]["index"])
        return m.get_tensor(outs[0]["index"])

    def feed(self,render,mic):
        if render.shape!=(HOP,) or mic.shape!=(HOP,) or not np.all(np.isfinite(render)) or not np.all(np.isfinite(mic)):
            raise ValueError("invalid hop")
        def shape(x): return np.asarray(x,dtype=np.float32).reshape(1,1,-1)
        self.capture[:-HOP]=self.capture[HOP:]
        self.reference[:-HOP]=self.reference[HOP:]
        self.capture[-HOP:]=mic
        self.reference[-HOP:]=render
        spec=np.fft.rfft(self.capture).astype(np.complex64)
        ref_spec=np.fft.rfft(self.reference).astype(np.complex64)
        mask=self.infer(0,shape(np.abs(spec)),shape(np.abs(ref_spec)))
        intermediate=np.fft.irfft(spec*mask)
        enhanced=self.infer(1,shape(intermediate),shape(self.reference)).reshape(-1)
        self.overlap[:-HOP]=self.overlap[HOP:]
        self.overlap[-HOP:]=0
        self.overlap+=enhanced
        result=self.overlap[:HOP].copy()
        if not np.all(np.isfinite(result)): raise RuntimeError("invalid model output")
        return result
