"""Windows PCM endpoints owned by a voice worker. Buffers are kept alive through reset."""
from array import array
import ctypes as C
from ctypes import wintypes as W
import math

from voice_live import INPUT_RATE, OUTPUT_RATE, VoiceError

DONE = 1
HEADER_PREPARED = 2
POINTER = C.c_size_t
FRAME_BYTES = INPUT_RATE * 2 // 50


class WaveFormat(C.Structure):
    _pack_ = 1
    _fields_ = [("format", W.WORD), ("channels", W.WORD), ("rate", W.DWORD),
                ("bytes_per_sec", W.DWORD), ("alignment", W.WORD),
                ("bits", W.WORD), ("extra_bytes", W.WORD)]


class WaveHeader(C.Structure):
    _fields_ = [("data", C.c_void_p), ("size", W.DWORD), ("recorded", W.DWORD),
                ("user", POINTER), ("flags", W.DWORD), ("loops", W.DWORD),
                ("next", C.c_void_p), ("reserved", POINTER)]


class PcmDevice:
    def __init__(self, capture):
        self.dll = C.WinDLL("winmm")
        self.capture = capture
        self.prefix = "waveIn" if capture else "waveOut"
        rate = INPUT_RATE if capture else OUTPUT_RATE
        fmt = WaveFormat(1, 1, rate, rate * 2, 2, 16, 0)
        self.handle = W.HANDLE()
        self.buffers = []
        self.queued_bytes = 0
        self.call("Open", (C.POINTER(W.HANDLE), W.UINT, C.POINTER(WaveFormat),
                           POINTER, POINTER, W.DWORD),
                  C.byref(self.handle), 0xFFFFFFFF, C.byref(fmt), 0, 0, 0)
        try:
            if capture:
                for _ in range(8):
                    self.queue(C.create_string_buffer(FRAME_BYTES))
                self.control("Start")
        except Exception:
            self.close()
            raise

    def call(self, suffix, types, *args):
        fn = getattr(self.dll, self.prefix + suffix)
        fn.argtypes = types
        fn.restype = W.UINT
        code = fn(*args)
        if code:
            raise VoiceError(f"Windows audio {self.prefix + suffix} failed ({code})")

    def control(self, method):
        self.call(method, (W.HANDLE,), self.handle)

    def header(self, method, header):
        self.call(method, (W.HANDLE, C.POINTER(WaveHeader), W.UINT),
                  self.handle, C.byref(header), C.sizeof(header))

    def queue(self, buffer):
        header = WaveHeader(data=C.addressof(buffer), size=C.sizeof(buffer))
        self.header("PrepareHeader", header)
        self.buffers.append((buffer, header))
        self.queued_bytes += header.size
        self.header("AddBuffer" if self.capture else "Write", header)

    def read(self):
        frames = []
        # Headers are queued and completed in FIFO order. Stop at the first pending header.
        while self.buffers and self.buffers[0][1].flags & DONE:
            buffer, header = self.buffers.pop(0)
            size = min(header.recorded, header.size)
            if size:
                frames.append(buffer.raw[:size - size % 2])
            header.recorded = 0
            self.header("AddBuffer", header)
            self.buffers.append((buffer, header))
        return frames

    def reap(self):
        while self.buffers and self.buffers[0][1].flags & DONE:
            _, header = self.buffers[0]
            self.header("UnprepareHeader", header)
            self.queued_bytes -= header.size
            self.buffers.pop(0)

    def write(self, pcm):
        self.reap()
        if self.queued_bytes + len(pcm) > OUTPUT_RATE * 2 * 8:
            raise VoiceError("Voice playback backlog exceeded eight seconds")
        self.queue(C.create_string_buffer(pcm, len(pcm)))

    def clear(self):
        if not self.handle:
            return
        self.control("Reset")
        while self.buffers:
            _, header = self.buffers[0]
            if header.flags & HEADER_PREPARED:
                self.header("UnprepareHeader", header)
            self.buffers.pop(0)
        self.queued_bytes = 0

    def close(self):
        if self.handle:
            self.clear()
            self.control("Close")
            self.handle = None


def energy(pcm):
    samples = array("h", pcm)
    return math.sqrt(sum(sample * sample for sample in samples) / len(samples)) if samples else 0


class Activity:
    """Conservative fixed-threshold VAD with 180 ms preroll and 500 ms hangover."""
    def __init__(self, threshold=425):
        self.threshold = threshold
        self.reset()

    def reset(self):
        self.preroll = []
        self.voiced = 0
        self.quiet = 0
        self.frames = 0
        self.active = False

    def feed(self, pcm):
        voiced = energy(pcm) >= self.threshold
        if not self.active:
            self.preroll = (self.preroll + [pcm])[-9:]
            self.voiced = self.voiced + 1 if voiced else 0
            if self.voiced >= 3:
                self.active = True
                return True, self.preroll, False
            return False, (), False
        self.frames += 1
        self.quiet = 0 if voiced else self.quiet + 1
        end = self.quiet >= 25 or self.frames >= 750
        if end:
            self.reset()
        return False, (pcm,), end
