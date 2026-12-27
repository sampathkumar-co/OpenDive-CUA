"""Speak computer-made sentences to the real Gemini 4 Live and write down what was heard, and when.

It uses the saved key without showing it, the same voice code as OpenDive, and no microphone. Nothing is
carried out. It says nothing about how well a person's own voice and room are understood.
"""
import argparse
from array import array
import json
from pathlib import Path
import subprocess
import sys
import tempfile
import threading
import time
import wave

sys.path.insert(0, str(Path(__file__).resolve().parent))
from operator_app import Vault, load
from operator_voice import LIVE_SYSTEM, VOICE_KEY, Controls, Conversation
from voice_audio import FRAME_BYTES
from voice_live import ENDPOINT, Config, GeminiLive, clean_text, decode_audio, spoken_answer, stop_requested
import os
from urllib.parse import urlsplit

ENGLISH = ["Put amber forty one in Note.", "No, put blue nine in Note.", "Yes.", "No.", "Open Notepad and write milk and bread.", "Stop."]
TELUGU = ["Note lo milk ani type cheyyi.", "Kaadu, Note lo bread ani pettu.", "Avunu.", "Vaddu.", "Notepad open chesi naa shopping list raayi.", "Aapu."]
SPEAK = r"""
Add-Type -AssemblyName System.Speech; $v=[System.Speech.Synthesis.SpeechSynthesizer]::new()
$f=[System.Speech.AudioFormat.SpeechAudioFormatInfo]::new(16000,'Sixteen','Mono'); $n=0
foreach($t in ($env:LINES -split '\|')){ $v.SetOutputToWaveFile((Join-Path $env:INTO "$n.wav"),$f); $v.Speak($t); $n++ }; $v.Dispose()
"""


def saved_key():
    profile = load(Path(os.environ["LOCALAPPDATA"]) / "OpenDive" / "providers.json", {})
    vault = Vault()
    key = vault.read(vault.target(VOICE_KEY, {}))
    planning = urlsplit(profile.get("OPENDIVE_PLANNING_ENDPOINT", ""))
    if not key and (planning.scheme, planning.hostname) == ("https", urlsplit(ENDPOINT).hostname):
        key = vault.read(vault.target("OPENDIVE_PLANNING_API_KEY", profile))
    if not key:
        raise SystemExit("Save a Gemini voice key in OpenDive first.")
    return key


def windows_voice(lines):
    with tempfile.TemporaryDirectory() as folder:
        subprocess.run(["powershell.exe", "-NoProfile", "-Command", SPEAK], check=True, env={**os.environ, "LINES": "|".join(lines), "INTO": folder})
        clips = []
        for number in range(len(lines)):
            with wave.open(str(Path(folder) / f"{number}.wav")) as clip:
                clips.append(clip.readframes(clip.getnframes()))
        return clips


def gemini_voice(key, lines):
    """Let the provider's own voice read the sentences, as Windows here has no Telugu voice."""
    client = GeminiLive(Config("gemini-4-live"), key, system="You are a voice actor from Hyderabad. Read out exactly the sentence you are given, once, in natural Telugu mixed with English. Say nothing else.")
    client.connect()
    clips = []
    try:
        for line in lines:
            client.text("Read this out: " + line)
            pcm, started = b"", time.monotonic()
            while time.monotonic() - started < 15:
                content = (client.read(.2) or {}).get("serverContent", {})
                for part in content.get("modelTurn", {}).get("parts", []):
                    pcm += decode_audio(part)
                if content.get("turnComplete"):
                    break
            wide = array("h", pcm)
            # 24,000 to 16,000 samples a second.
            clips.append(array("h", ((wide[at * 3 // 2] + wide[min(at * 3 // 2 + (at & 1), len(wide) - 1)]) // 2 for at in range(len(wide) * 2 // 3))).tobytes())
    finally:
        client.close()
    return clips


class Room:
    """A microphone that plays one clip in real time and then stays quiet, and a silent loudspeaker."""

    def __init__(self):
        self.clip, self.started, self.sent, self.ended, self.played = b"", 0, 0, None, 0

    def say(self, clip):
        self.sent, self.ended, self.clip, self.started = 0, None, clip + bytes(FRAME_BYTES * 60), time.monotonic()
        self.speech = len(clip)

    def device(self, capture):
        room = self

        class Device:
            queued_bytes = 0

            def read(self):
                frames = []
                while room.sent < min(len(room.clip), (time.monotonic() - room.started) * 32000):
                    frames.append(room.clip[room.sent:room.sent + FRAME_BYTES].ljust(FRAME_BYTES, b"\0"))
                    room.sent += FRAME_BYTES
                    if room.ended is None and room.sent >= room.speech:
                        room.ended = time.monotonic()
                return frames

            def write(self, pcm):
                room.played += len(pcm)

            def reap(self):
                pass

            clear = close = reap
        return Device()


def converse(key, clips, lines):
    room, controls, rows, events = Room(), Controls(), [], []
    controls.direct.set()
    arrived = threading.Condition()

    def publish(kind, value):
        with arrived:
            events.append((kind, value, time.monotonic()))
            arrived.notify_all()

    session = Conversation(GeminiLive(Config("gemini-4-live"), key, system=LIVE_SYSTEM), controls, publish, automatic=True, devices=room.device, limit=240, quiet=30)
    worker = threading.Thread(target=session.run, daemon=True)
    began = time.monotonic()
    worker.start()

    def wait(kinds, since, seconds):
        with arrived:
            arrived.wait_for(lambda: any(kind in kinds for kind, _, _ in events[since:]) or not worker.is_alive(), seconds)
            return next(((kind, value, at) for kind, value, at in events[since:] if kind in kinds), None)

    while not (events and events[-1][:2] == ("state", "Listening")) and time.monotonic() - began < 15 and worker.is_alive():
        time.sleep(.02)
    connected = round((time.monotonic() - began) * 1000)
    for clip, line in zip(clips, lines):
        since = len(events)
        room.say(clip)
        found = wait(("spoken", "stop", "error"), since, 20)
        heard = found[1][0] if found and found[0] == "spoken" else "stop" if found and found[0] == "stop" else None
        rows.append({"said": line, "heard": heard, "as": "stop" if found and found[0] == "stop" else {True: "yes", False: "no", None: "instruction"}[spoken_answer(heard or "")] if heard else None,
                     "ms_after_last_word": round((found[2] - room.ended) * 1000) if found and room.ended else None, "seconds_of_speech": round(len(clip) / 32000, 1),
                     **({"problem": str(found[1]) if found else "nothing heard"} if not heard else {})})
        print(json.dumps(rows[-1], ensure_ascii=False), flush=True)
        if not found or found[0] != "spoken":
            break
        reply = wait(("reply",), since, 8)
        rows[-1]["reply"] = reply[1] if reply else None
        time.sleep(.6)
    controls.closed.set()
    worker.join(5)
    return {"connect_ms": connected, "turns": rows, "lost": sum(kind == "lost" for kind, _, _ in events)}


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--output", type=Path, required=True)
    args = parser.parse_args()
    key = saved_key()
    result = {"model": "gemini-4-live", "voice": "computer-made speech, no microphone", "english": converse(key, windows_voice(ENGLISH), ENGLISH)}
    try:
        result["telugu_english"] = converse(key, gemini_voice(key, TELUGU), TELUGU)
    except Exception as error:
        result["telugu_english"] = {"problem": f"{type(error).__name__}: {error}"}
        print(result["telugu_english"])
    args.output.write_text(json.dumps(result, indent=1, ensure_ascii=False), encoding="utf-8")


if __name__ == "__main__":
    sys.stdout.reconfigure(encoding="utf-8")
    main()
