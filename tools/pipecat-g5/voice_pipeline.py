"""Pipecat v1.18.0 services and OpenDive's bounded protocol adapter."""
from pathlib import Path
import sys
from pipecat.audio.vad.silero import SileroVADAnalyzer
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

ACK = 'Request received. Review the exact action in the console. The task is awaiting your approval.'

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

class ProtocolProcessor(FrameProcessor):
    def __init__(self, bridge):
        super().__init__()
        self.bridge = bridge

    async def process_frame(self, frame:Frame, direction:FrameDirection):
        await super().process_frame(frame,direction)
        if isinstance(frame, ErrorFrame):
            self.bridge.stop()
        if direction == FrameDirection.DOWNSTREAM:
            if isinstance(frame, VADUserStartedSpeakingFrame) and self.bridge.delivered and not self.bridge.terminal:
                # This interrupts *playback*, not the action broker. Only a final
                # terminal transcript or explicit UI stop cancels a task.
                await self.push_frame(InterruptionFrame())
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

def make_pipeline(transport, assets, bridge, prepared=None):
    stt,tts=prepared if prepared is not None else services(assets)
    return Pipeline([transport.input(), VADProcessor(vad_analyzer=SileroVADAnalyzer()),
                     stt, ProtocolProcessor(bridge), tts, transport.output()])
