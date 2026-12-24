"""A bounded Gemini Live transport. Audio and model output carry no action authority."""
from dataclasses import dataclass
import base64
import json
import re
import threading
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


def phrases(text):
    return frozenset(tuple(phrase.split()) for phrase in text.split("|"))


# One reader for typed and spoken words. Stop and No may be repeated and may carry small words around
# them. A word that is not listed here names something, so the whole is an instruction: "stop the timer".
STOP = phrases("stop|stopp|halt|abort|enough|that's enough|cancel everything|cancel all|cancel task|cancel the task|cancel this task|cancel opendive|"
               "aapu|aapandi|aapeyi|aapeyyi|aapey|aapeyandi|aapesey|aapeseyi|aagu|aagandi|aagipo|aagipondi|chaalu|"
               "ఆపు|ఆపండి|ఆపేయి|ఆపెయ్|ఆపేయ్|ఆపెయ్యి|ఆపేయండి|ఆపెయ్యండి|ఆపేసెయ్|ఆగు|ఆగండి|ఆగిపో|ఆగిపోండి|చాలు|స్టాప్")
NO = phrases("wait|wait a second|wait a minute|wait a moment|wait a sec|hold on|hold it|hang on|pause|one second|one moment|one minute|just a second|just a minute|just a moment|no|nope|nah|no way|no thanks|no thank you|not now|not that|not this|not yet|don't|do not|don't do it|do not do it|don't do that|do not do that|don't do this|do not do this|"
             "cancel|cancel it|cancel that|cancel this|leave it|leave it alone|leave that|leave this|never mind|nevermind|forget it|forget that|skip it|skip that|"
             "vaddu|vaddhu|vadhu|oddu|voddu|kaadu|kadu|ledu|cheyyaku|cheyaku|cheyyakandi|cheyakandi|cheyyoddu|cheyoddu|vadiley|vadileyi|vadileyandi|"
             "వద్దు|ఒద్దు|కాదు|లేదు|చెయ్యకు|చేయకు|చెయ్యకండి|చేయకండి|చెయ్యొద్దు|చేయొద్దు|వదిలెయ్|వదిలేయ్|వదిలేయి|వదిలేయండి|నో")
YES = phrases("yes|yes please|yeah|yep|do it|yes do it please|go ahead|allow|allow it|allow this time|ok|okay|sure|"
              "avunu|avnu|sare|sarey|cheyyi|cheyi|cheyandi|అవును|సరే|చెయ్యి|చేయి|చేయండి|ఓకే|ఎస్")
# These say nothing by themselves.
SMALL = phrases("please|now|just|right|right now|right away|immediately|at once|oh|hey|well|wait|uh|um|hmm|ah|sorry|actually|opendive|i said|"
                "ippudu|ippude|ventane|ika|inka|andi|adi|idi|ఇప్పుడు|ఇప్పుడే|వెంటనే|ఇక|ఇంకా|అండి|అది|ఇది|ప్లీజ్|దయచేసి")
WITH_STOP = SMALL | NO | phrases("ok|okay|yes|yeah|sare|సరే|ఓకే|it|that|this|everything|all|all of it|all of this|all of that|here|there|the task|this task|task|the work|working|work|"
                                 "doing that|doing this|doing it|what you are doing|what you're doing|whatever you are doing|typing|writing|clicking|pressing|going|can you|could you|will you|you|you must|"
                                 "cheyyi|chey|cheyandi|cheyi|cheseyi|cheseyandi|anni|antha|చెయ్యి|చేయి|చేయండి|చెయ్|చేసేయి|అన్నీ|అంతా")
WITH_NO = SMALL | phrases("ok|okay|sare|సరే|ఓకే|thanks|thank you|at all|it|that|this")
# "Do not stop" stops nothing.
NEGATED = frozenset(("not", "don't", "never", "cheyyaku", "cheyaku", "cheyyoddu", "cheyoddu", "చెయ్యకు", "చేయకు", "చెయ్యొద్దు", "చేయొద్దు"))
GO_ON = frozenset(("worry", "forget", "mind", "wait", "hesitate", "cancel", "leave", "skip"))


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


def plain_words(value):
    value = unicodedata.normalize("NFKC", value).casefold().replace("\u2019", "'")
    kept = []
    for c in value:
        kind = unicodedata.category(c)
        # Invisible characters are dropped, as Telugu words may hold them. Punctuation parts words.
        if kind not in {"Cf", "Cs"}:
            kept.append(" " if kind[0] in "CPSZ" and c != "'" else c)
    return ["don't" if word == "dont" else word for word in (word.strip("'") for word in "".join(kept).split()) if word]


def made_of(words, wanted, small=frozenset()):
    """Whether the words are nothing but wanted phrases, at least one, with small ones around them."""
    # For each place that can be reached: whether a wanted phrase was on the way.
    reached = {0: False}
    for at in range(len(words)):
        if at not in reached:
            continue
        for size in range(1, 6):
            piece = tuple(words[at:at + size])
            if len(piece) == size and (piece in wanted or piece in small):
                reached[at + size] = reached.get(at + size, False) or reached[at] or piece in wanted
    return reached.get(len(words), False)


def read_part(part):
    words = plain_words(part)
    if not words or len(words) > 24:
        return "" if not words else None
    if made_of(words, STOP, WITH_STOP):
        for at, word in enumerate(words):
            before = [other for other in words[:at] if other not in {"please", "ever", "just", "you"}]
            after = words[at + 1:at + 2]
            if (word,) in STOP and (before[-1:] and before[-1] in NEGATED or after and after[0] in NEGATED - {"not", "don't", "never"}):
                return None
        return "stop"
    # "Don't cancel it" and "don't forget that" refuse nothing.
    if any(word in {"don't", "not"} and after in GO_ON for word, after in zip(words, words[1:])):
        return None
    # "Don't send it" names nothing, so it is a refusal of what is under way.
    if len(words) > 2 and words[-1] in {"it", "that", "this"}:
        rest = words[:-2]
        if (words[-2],) not in STOP and rest[-1] in {"don't", "not"} and made_of(rest, NO, WITH_NO):
            return "no"
    if made_of(words, NO, WITH_NO | YES):
        return "no"
    if made_of(words, YES):
        return "yes"
    return "" if made_of(words, SMALL) else None


def read_words(value):
    """What typed or spoken words are: "stop", "yes", "no", or None for an instruction.

    In doubt between stop and an instruction it is stop. In doubt about a yes it is none.
    """
    text = value.strip().strip("\"\u201c\u201d").strip()
    # What is quoted is text to use, not something said to OpenDive.
    text = re.sub(r"\"[^\"]*\"|\u201c[^\u201d]*\u201d", " quoted ", text)
    sentences = [[kind for part in re.split(r"[,;:\u2013\u2014]+", sentence) if (kind := read_part(part)) != ""] for sentence in re.split(r"[.!?\u0964\n]+", text)]
    sentences = [kinds for kinds in sentences if kinds]
    kinds = [kind for sentence in sentences for kind in sentence]
    if "stop" in kinds:
        return "stop"
    if not kinds:
        return None
    if None in kinds:
        # "Press Send. No, no." takes the rest back. "No, put 9 in Note" is a correction.
        return "no" if set(sentences[-1]) == {"no"} else None
    return "no" if "no" in kinds else "yes"


def stop_requested(value):
    return read_words(value) == "stop"


def spoken_answer(value):
    """Yes, no, or neither. Anything longer is a new instruction."""
    return {"yes": True, "no": False}.get(read_words(value))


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
        # Set by Stop. Nothing is sent from then on.
        self.stopped=threading.Event()

    def connect(self, *, resume=False):
        self.close()
        if self.stopped.is_set():
            return
        try:
            more={} if self.connector else {"stopped":self.stopped.is_set}
            self.socket=(self.connector or connect)(ENDPOINT, {"x-goog-api-key":self.key}, open_timeout=8, max_size=1<<20, **more)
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
        if self.socket is None or self.stopped.is_set():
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
                if self.stopped.is_set():
                    # After Stop not even a goodbye is sent.
                    socket.abort()
                socket.close()
            except Exception:
                pass

    def abort(self):
        """Stop, from another thread. Whatever waits for the network ends now."""
        self.stopped.set()
        socket=self.socket
        if socket is not None:
            try:
                socket.abort()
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
