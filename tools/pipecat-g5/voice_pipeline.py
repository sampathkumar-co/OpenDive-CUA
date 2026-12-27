"""Pipecat v1.18.0 services and OpenDive's bounded protocol adapter."""
from pathlib import Path
import sys
from pipecat.audio.vad.silero import SileroVADAnalyzer
from pipecat.audio.vad.vad_analyzer import VADParams
from pipecat.frames.frames import (
    Frame, InterruptionFrame, TranscriptionFrame, TTSSpeakFrame,
    VADUserStartedSpeakingFrame, ErrorFrame, InputAudioRawFrame,
)
from pipecat.pipeline.pipeline import Pipeline
from pipecat.processors.audio.vad_processor import VADProcessor
from pipecat.processors.frame_processor import FrameDirection, FrameProcessor
from pipecat.services.whisper.stt import WhisperSTTService
from pipecat.services.kokoro.tts import KokoroTTSService
from pipecat.transcriptions.language import Language

ACK = 'Request received. Review the console before proceeding.'

def services(assets):
    assets = Path(assets).resolve()
    model, voices, whisper = assets/'kokoro-v1.0.onnx', assets/'voices-v1.0.bin', assets/'whisper'
    # No live auto-download fallback; assets must have been prepared explicitly.
    for file in (model, voices, whisper/'model.bin', whisper/'config.json', whisper/'tokenizer.json'):
        if not file.is_file(): raise FileNotFoundError('Required local voice assets missing')
    stt = WhisperSTTService(device='cpu', compute_type='int8',
        settings=WhisperSTTService.Settings(model=str(whisper), language=Language.EN))
    tts = KokoroTTSService(model_path=str(model), voices_path=str(voices),
        settings=KokoroTTSService.Settings(voice='af_heart', language=Language.EN))
    return stt, tts

def vad_for_profile(profile='baseline'):
    if profile=='baseline':return SileroVADAnalyzer()
    if profile=='low_latency':
        # Fixed experimental profile: three/four 32ms Silero windows.
        return SileroVADAnalyzer(params=VADParams(start_secs=.096,stop_secs=.128))
    raise ValueError('unknown VAD profile')

class ProtocolProcessor(FrameProcessor):
    def __init__(self, bridge, *, early_interrupt=False):
        super().__init__()
        self.bridge = bridge
        self.early_interrupt=early_interrupt

    async def interrupt_playback(self):
        if self.bridge.delivered and not self.bridge.terminal:
            # Output-only interruption: never send STOP for VAD activity.
            await self.push_frame(InterruptionFrame())
            return True
        return False

    async def process_frame(self, frame:Frame, direction:FrameDirection):
        await super().process_frame(frame,direction)
        if isinstance(frame, ErrorFrame):
            self.bridge.stop()
        if direction == FrameDirection.DOWNSTREAM:
            if isinstance(frame, VADUserStartedSpeakingFrame) and not self.early_interrupt:
                await self.interrupt_playback()
            if isinstance(frame, TranscriptionFrame):
                decision=self.bridge.transcript(frame.text,finalized=frame.finalized)
                if decision=='request':
                    await self.push_frame(TTSSpeakFrame(text=ACK,append_to_context=False))
                elif decision=='stop':
                    # Fixed diagnostic marker, no raw microphone transcript.
                    from bridge import normalize, STOP_WORDS
                    if normalize(frame.text) in STOP_WORDS:
                        print('G5_SPOKEN_STOP_CONFIRMED',file=sys.stderr,flush=True)
                    await self.push_frame(InterruptionFrame())
                # No raw transcript sent to the client or fed to another model.
                return
            if isinstance(frame, InputAudioRawFrame):
                return
        await self.push_frame(frame,direction)

class EarlyBargeIn(FrameProcessor):
    """Emit output interruption from the VAD stage, without waiting for STT."""
    def __init__(self, protocol):
        super().__init__()
        self.protocol=protocol

    async def process_frame(self, frame, direction):
        await super().process_frame(frame,direction)
        if direction==FrameDirection.DOWNSTREAM and isinstance(frame,VADUserStartedSpeakingFrame):
            await self.protocol.interrupt_playback()
        await self.push_frame(frame,direction)

def make_pipeline(transport, assets, bridge, prepared=None, *, profile='baseline'):
    stt,tts=prepared if prepared is not None else services(assets)
    protocol=ProtocolProcessor(bridge,early_interrupt=(profile=='low_latency'))
    processors=[transport.input(),VADProcessor(vad_analyzer=vad_for_profile(profile))]
    if profile=='low_latency':processors.append(EarlyBargeIn(protocol))
    return Pipeline([*processors,stt,protocol,tts,transport.output()])
