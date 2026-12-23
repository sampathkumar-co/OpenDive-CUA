"""A bounded Gemini Live transport. Audio and model output carry no action authority."""
from dataclasses import dataclass
import base64
import json
import re
import time
import unicodedata

from voice_socket import InvalidStatus, connect


MODELS = ("gemini-4-live", "gemini-3.8-live", "gemini-transcribe-live-1", "gemini-live-1",
          "gemini-3.1-flash-live-preview")
ASR = "gemini-transcribe-live-1"
ENDPOINT = ("wss://generativelanguage.googleapis.com/ws/"
            "google.ai.generativelanguage.v1beta.GenerativeService.BidiGenerateContent")
INPUT_RATE = 16000
OUTPUT_RATE = 24000
MAX_SESSION_SECONDS = 300
# Only the whole of what was said counts, so "do not stop" stops nothing.
STOP_WORDS = frozenset(("stop", "stop now", "stop it", "stop that", "stop please", "please stop", "stop opendive", "cancel task", "cancel opendive",
                        "stop cheyyi", "stop chey", "stop cheyandi", "aapu", "aapandi", "aapeyi", "aapey", "aagu", "aagandi", "aagipo",
                        "ఆపు", "ఆపండి", "ఆపేయి", "ఆపెయ్", "ఆగు", "ఆగండి", "ఆగిపో", "స్టాప్", "స్టాప్ చెయ్యి", "స్టాప్ చేయి", "స్టాప్ చేయండి"))
YES_WORDS = frozenset(("yes", "yes please", "yeah", "yep", "yes do it", "do it", "go ahead", "yes go ahead", "allow", "allow it", "allow this time", "ok", "okay", "sure",
                       "avunu", "avnu", "sare", "sarey", "cheyyi", "cheyi", "cheyandi", "ok cheyyi", "yes cheyyi", "sare cheyyi",
                       "అవును", "సరే", "చెయ్యి", "చేయి", "చేయండి", "సరే చెయ్యి", "ఓకే", "ఎస్", "ఓకే చెయ్యి"))
NO_WORDS = frozenset(("no", "nope", "no thanks", "no thank you", "don't", "do not", "don't do it", "no don't", "no don't do it", "cancel", "cancel it", "cancel that", "leave it",
                      "vaddu", "vaddhu", "oddu", "voddu", "kaadu", "kadu", "no vaddu", "cheyyaku", "cheyaku", "వద్దు", "ఒద్దు", "కాదు", "చెయ్యకు", "చేయకు", "నో", "నో వద్దు"))


class VoiceError(RuntimeError):
    """A safe diagnostic without provider message bodies or credentials."""


@dataclass(frozen=True)
class Config:
    model: str
    voice: str = ""
    thinking: str = ""
    compress_context: bool = False
    task_drafts: bool = False

    def __post_init__(self):
        if self.model not in MODELS:
            raise ValueError("Select a supported Gemini Live model")
        if self.voice and not re.fullmatch(r"[A-Za-z0-9][A-Za-z0-9_-]{0,63}", self.voice):
            raise ValueError("Voice name has an invalid format")

        if self.thinking and (self.model not in {"gemini-4-live", "gemini-live-1"} or
                              self.thinking not in {"MINIMAL", "LOW", "MEDIUM", "HIGH"}):
            raise ValueError("Select a thinking level supported by this Live model")
        if self.transcribe and (self.compress_context or self.task_drafts):
            raise ValueError("Select a conversational model to compress context")

    @property
    def transcribe(self):
        return self.model == ASR

    def setup(self, handle=None, system=None):
        config = {"model": f"models/{self.model}", "inputAudioTranscription": {},
                  "realtimeInputConfig": {"automaticActivityDetection": {"disabled": True}},
                  "sessionResumption": {"handle": handle} if handle else {}}
        if self.transcribe:
            config["generationConfig"] = {"responseModalities": ["TEXT"]}
        else:
            config["generationConfig"] = {"responseModalities": ["AUDIO"], "maxOutputTokens": 512}
            config["outputAudioTranscription"] = {}
            if system is not None:
                config["systemInstruction"] = {"parts": [{"text": system}]}
            if self.voice:
                speech = {"voiceConfig": {"prebuiltVoiceConfig": {"voiceName": self.voice}}}
                config["generationConfig"]["speechConfig"] = speech
        if self.thinking:
            config["generationConfig"]["thinkingConfig"] = {"thinkingLevel": self.thinking}
        if self.compress_context:
            config["contextWindowCompression"] = {"slidingWindow": {}}
        if self.task_drafts:
            config["tools"] = [{"functionDeclarations": [{
                "name": "draft_task",
                "description": "Offer a plain-language task for user review. Never executes anything.",
                "parameters": {"type": "OBJECT", "required": ["intent"], "properties": {
                    "intent": {"type": "STRING"}
                }}
            }]}]
        return {"setup": config}


def clean_text(value, bound=2048):
    if not isinstance(value,str):
        return ""
    return "".join(c for c in value if c in "\t\n" or unicodedata.category(c) not in {"Cc", "Cf", "Cs"})[:bound]


def whole_phrase(value):
    return " ".join(re.sub(r"[.,!?।]+", " ", value.replace("’", "'").casefold()).split())


def stop_requested(value):
    return whole_phrase(value) in STOP_WORDS


def spoken_answer(value):
    """Yes, no, or neither. Anything longer is a new instruction."""
    phrase = whole_phrase(value)
    return True if phrase in YES_WORDS else False if phrase in NO_WORDS else None


def usage_fields(usage):
    if not isinstance(usage,dict):
        return {}
    result={}
    for field in ("promptTokenCount","responseTokenCount","candidatesTokenCount","totalTokenCount",
                  "thoughtsTokenCount","cachedContentTokenCount"):
        value=usage.get(field)
        if type(value) is int and 0<=value<=10_000_000:
            result[field]=value
    for field in ("promptTokensDetails","responseTokensDetails","candidatesTokensDetails"):
        items=usage.get(field)
        if isinstance(items,list):
            result[field]=[{"modality":item["modality"],"tokenCount":item["tokenCount"]}
                for item in items[:8] if isinstance(item,dict) and item.get("modality") in ("TEXT","AUDIO","IMAGE","VIDEO")
                and type(item.get("tokenCount")) is int and 0<=item["tokenCount"]<=10_000_000]
    return result


class GeminiLive:
    def __init__(self, config, key, *, connector=None, system=None):
        if not isinstance(key,str) or not re.fullmatch(r"[A-Za-z0-9_-]{20,200}",key):
            raise VoiceError("Gemini credential missing or invalid")
        self.config,self.key=config,key
        self.system=system
        self.connector=connector
        self.socket=None
        self.handle=None
        self.active=False

    def connect(self, *, resume=False):
        self.close()
        try:
            self.socket=(self.connector or connect)(ENDPOINT, {"x-goog-api-key":self.key}, open_timeout=8, max_size=1<<20)
            self.send(self.config.setup(self.handle if resume else None,self.system))
            deadline=time.monotonic()+8
            while time.monotonic()<deadline:
                reply=self.read(deadline-time.monotonic())
                if reply is not None and "setupComplete" in reply:
                    return
        except InvalidStatus as error:
            self.close()
            raise VoiceError(f"Gemini Live handshake HTTP {error.status}") from None
        except VoiceError:
            self.close()
            raise
        except Exception as error:
            self.close()
            raise VoiceError(f"Gemini Live setup failed ({type(error).__name__})") from None
        self.close()
        raise VoiceError("Gemini Live setup timed out")

    def send(self,value):
        if self.socket is None:
            raise VoiceError("Live connection is closed")
        self.socket.send(json.dumps(value,separators=(",",":")))

    def begin(self):
        if not self.active:
            self.send({"realtimeInput":{"activityStart":{}}})
            self.active=True

    def audio(self, pcm):
        if not self.active or not pcm or len(pcm)>6400 or len(pcm)%2:
            raise VoiceError("Invalid or unapproved voice audio frame")
        self.send({"realtimeInput":{"audio":{"mimeType":"audio/pcm;rate=16000",
            "data":base64.b64encode(pcm).decode("ascii")}}})

    def end(self):
        if self.active:
            self.send({"realtimeInput":{"activityEnd":{}}})
            self.active=False

    def text(self,value):
        if self.config.transcribe or self.active or not value or len(value)>256:
            raise VoiceError("Text feedback cannot be sent in this voice state")
        self.send({"realtimeInput":{"text":value}})

    def image(self, encoded, mime="image/png"):
        if self.config.transcribe or mime not in {"image/png", "image/jpeg"}:
            raise VoiceError("This Live session cannot accept images")
        if not isinstance(encoded, str) or not 1 <= len(encoded) <= 436908:
            raise VoiceError("Image exceeds the Live transfer budget")
        self.send({"realtimeInput": {"video": {"mimeType": mime, "data": encoded}}})

    def read(self, timeout=.02):
        if self.socket is None:
            raise VoiceError("Live connection is closed")
        try:
            raw=self.socket.recv(timeout=max(timeout,.001))
        except TimeoutError:
            return None
        reply=json.loads(raw)
        if not isinstance(reply,dict):
            raise VoiceError("Invalid Live API message")
        if "error" in reply:
            error=reply["error"]
            code=error.get("code") if isinstance(error,dict) else None
            raise VoiceError(f"Gemini Live rejected the session ({code if type(code) is int else 'protocol error'})")
        update=reply.get("sessionResumptionUpdate")
        if isinstance(update,dict):
            if update.get("resumable") is False:
                self.handle=None
            handle=update.get("newHandle")
            if update.get("resumable") is True and isinstance(handle,str) and len(handle)<=8192:
                self.handle=handle
        return reply

    def close(self):
        socket,self.socket=self.socket,None
        self.active=False
        if socket is not None:
            try:
                socket.close()
            except Exception:
                pass


def decode_audio(part):
    audio=part.get("inlineData")
    if not isinstance(audio,dict):
        return b""
    mime=audio.get("mimeType")
    mime=mime.replace(" ","").lower() if isinstance(mime,str) else ""
    if not mime.startswith("audio/pcm;") or "rate=24000" not in mime.split(";"):
        raise VoiceError("Unexpected voice playback sample format")
    data=audio.get("data")
    if not isinstance(data,str) or len(data)>524288:
        raise VoiceError("Voice output frame exceeds its buffer")
    pcm=base64.b64decode(data,validate=True)
    if len(pcm)%2:
        raise VoiceError("Voice output contains an incomplete sample")
    return pcm
