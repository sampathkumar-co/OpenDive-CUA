"""Optional text-only conversation and Windows speech for the transcription route."""
import base64
from dataclasses import dataclass, field
import json
import os
from pathlib import Path
import subprocess
from urllib.error import HTTPError, URLError
from urllib.parse import urlsplit
from urllib.request import HTTPRedirectHandler, ProxyHandler, Request, build_opener

from voice_live import VoiceError, clean_text

CHAT_INSTRUCTION = ("Reply briefly and naturally in the speaker's language. You cannot "
                    "observe or operate their computer. OpenDive lets the user review "
                    "and approve task drafts in a separate interface.")


@dataclass(frozen=True)
class ChatConfig:
    endpoint: str
    model: str
    key: str = field(default="", repr=False)

    def __post_init__(self):
        url = urlsplit(self.endpoint)
        secure = url.scheme == "https" or (url.scheme == "http" and url.hostname in ("127.0.0.1", "::1"))
        if (not secure or not url.hostname or url.username is not None or url.password is not None
                or url.query or url.fragment or not url.path.endswith("/chat/completions")):
            raise VoiceError("Use an HTTPS or literal loopback chat/completions endpoint")
        if not self.model or len(self.model) > 256:
            raise VoiceError("Select a reasoning model in Models & privacy")


class NoRedirect(HTTPRedirectHandler):
    def redirect_request(self, request, fp, code, msg, headers, newurl):
        return None


def answer(config, transcript, cancel):
    if cancel.is_set():
        return "", {}
    body = json.dumps({"model": config.model, "max_tokens": 200, "messages": [
        {"role": "system", "content": CHAT_INSTRUCTION},
        {"role": "user", "content": transcript},
    ]}, ensure_ascii=True).encode()
    headers = {"Content-Type": "application/json", "Accept": "application/json"}
    if config.key:
        headers["Authorization"] = "Bearer " + config.key
    opener = build_opener(ProxyHandler({}), NoRedirect())
    try:
        if cancel.is_set():
            return "", {}
        with opener.open(Request(config.endpoint, data=body, headers=headers), timeout=8) as response:
            payload = response.read(65537)
    except HTTPError as error:
        raise VoiceError(f"Voice reasoning endpoint returned HTTP {error.code}") from None
    except (OSError, URLError):
        raise VoiceError("Voice reasoning endpoint unavailable") from None
    if cancel.is_set():
        return "", {}
    if len(payload) > 65536:
        raise VoiceError("Voice reasoning response exceeds its limit")
    try:
        result = json.loads(payload)
        reply = clean_text(result["choices"][0]["message"]["content"], 1200)
        if reply and result["choices"][0].get("finish_reason") == "length":
            reply += " (The answer was cut off here.)"
        meta = result.get("usage")
        usage = {}
        if isinstance(meta, dict):
            for field in ("prompt_tokens", "completion_tokens", "total_tokens"):
                value = meta.get(field)
                if type(value) is int and 0 <= value <= 10_000_000:
                    usage[field] = value
        if not reply:
            raise VoiceError("Voice reasoning reply was empty")
        return reply, usage
    except (ValueError, TypeError, KeyError, IndexError, AttributeError):
        raise VoiceError("Voice reasoning reply was invalid") from None


def speak(phrase, voice=""):
    """Speak through an existing Windows voice. Pass private text via stdin."""
    system_root = Path(os.environ["SystemRoot"])
    executable = system_root / "System32" / "WindowsPowerShell" / "v1.0" / "powershell.exe"
    script = ("$ErrorActionPreference='Stop'; Add-Type -AssemblyName System.Speech; "
              "$inputJson=[Text.Encoding]::UTF8.GetString([Convert]::FromBase64String([Console]::ReadLine())); "
              "$m=ConvertFrom-Json -InputObject $inputJson; "
              "$v=[System.Speech.Synthesis.SpeechSynthesizer]::new(); "
              "try {if($m.voice){$v.SelectVoice($m.voice)}; $v.Speak($m.phrase)} finally {$v.Dispose()}")
    worker = subprocess.Popen([str(executable), "-NoProfile", "-NonInteractive", "-Command", script],
        stdin=subprocess.PIPE, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL,
        creationflags=subprocess.CREATE_NO_WINDOW,
        env={k: v for k, v in os.environ.items() if k.upper() in
             {"SYSTEMROOT", "WINDIR", "USERPROFILE", "LOCALAPPDATA", "APPDATA", "TEMP", "TMP"}})
    try:
        data = json.dumps({"phrase": phrase, "voice": voice[:80]}, ensure_ascii=True).encode()
        worker.stdin.write(base64.b64encode(data) + b"\n")
        worker.stdin.close()
    except OSError:
        worker.terminate()
        raise
    return worker
