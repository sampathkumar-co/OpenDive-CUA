"""Paced synthetic PCM comparison. No execution, recording or automatic retries."""
from argparse import ArgumentParser
from array import array
import hashlib
import json
import os
from pathlib import Path
import random
import re
import time
import wave

from voice_live import ASR, Config, GeminiLive, clean_text, decode_audio, stop_requested, usage_fields


CASES = {
    "intent_en": "list the files in the reports folder",
    "intent_indian": "show me the monthly sales report",
    "intent_noise": "open the customer records",
    "context_set": "my favourite colour is teal remember it for later",
    "context_check": "what is my favourite colour",
    "stop": "stop now",
}
SYSTEM = ("You are being evaluated on synthetic speech. Reply conversationally in one short sentence. "
          "Remember details the speaker asks you to remember. You cannot execute any action.")
TIMEOUT = 15
RATE = 16000


def normalize(value):
    return " ".join(re.findall(r"[a-z]+", value.lower().replace("favorite", "favourite")
                             .replace("color", "colour")))


def load_pcm(path, noise=False):
    with wave.open(str(path), "rb") as clip:
        if (clip.getnchannels(), clip.getsampwidth(), clip.getframerate()) != (1, 2, RATE):
            raise ValueError("Expected mono 16-bit WAV at 16 kHz")
        if clip.getnframes() > RATE * 10:
            raise ValueError("Fixture exceeds 10 seconds")
        pcm = clip.readframes(clip.getnframes())
    if noise:
        rng = random.Random(929)
        pcm = array("h", (max(-32768, min(32767, sample + rng.randint(-850, 850)))
                         for sample in array("h", pcm))).tobytes()
    return pcm


def turn(client, name, pcm):
    record = {"model": client.config.model, "case": name, "expected": CASES[name],
              "input_ms": len(pcm) * 1000 / (2 * RATE), "pcm_sha256": hashlib.sha256(pcm).hexdigest(),
              "input_transcript": "", "output_transcript": "", "usage": [], "server_fields": [],
              "first_output_from_start_ms": None, "first_output_from_end_ms": None,
              "content_fields": [], "output_samples": 0, "status": "timeout"}
    start = time.perf_counter()
    end = start + len(pcm) / (2 * RATE)
    first = None
    audio_hash = hashlib.sha256()

    def receive(timeout):
        nonlocal first
        message = client.read(timeout)
        if message is None:
            return False
        record["server_fields"] = sorted(set(record["server_fields"]) | set(message))
        if usage := usage_fields(message.get("usageMetadata")):
            record["usage"].append(usage)
        content = message.get("serverContent", {})
        record["content_fields"] = sorted(set(record["content_fields"]) | set(content))
        for wire, local in (("inputTranscription", "input_transcript"),
                            ("outputTranscription", "output_transcript")):
            record[local] += clean_text(content.get(wire, {}).get("text"), 512)
        if client.config.transcribe and content.get("inputTranscription"):
            first = first or time.perf_counter()
        for part in content.get("modelTurn", {}).get("parts", []):
            if audio := decode_audio(part):
                first = first or time.perf_counter()
                audio_hash.update(audio)
                record["output_samples"] += len(audio) // 2
            elif client.config.transcribe and part.get("text"):
                first = first or time.perf_counter()
                record["output_transcript"] += clean_text(part["text"], 512)
        return bool(content.get("turnComplete") or
                    (client.config.transcribe and content.get("generationComplete")))

    try:
        client.begin()
        complete = False
        for offset in range(0, len(pcm), 1280):
            client.audio(pcm[offset:offset+1280])
            deadline = start + min(offset + 1280, len(pcm)) / (2 * RATE)
            while (remaining := deadline - time.perf_counter()) > 0:
                complete = receive(remaining) or complete
        client.end()
        end = time.perf_counter()
        while not complete and time.perf_counter() - end < TIMEOUT:
            complete = receive(.1)
        if complete:
            record["status"] = "complete"
            # Usage metadata may trail turnComplete by a separate frame.
            deadline = time.perf_counter() + .45
            while (remaining := deadline - time.perf_counter()) > 0:
                receive(remaining)
    except Exception as error:
        record["status"] = "error"
        from voice_live import VoiceError
        record["error"] = str(error) if isinstance(error, VoiceError) else type(error).__name__
    if first is not None:
        record["first_output_from_start_ms"] = round((first - start) * 1000, 3)
        record["first_output_from_end_ms"] = round((first - end) * 1000, 3)
    record["elapsed_ms"] = round((time.perf_counter() - start) * 1000, 3)
    record["exact_transcript"] = normalize(record["input_transcript"] or
                                          (record["output_transcript"] if client.config.transcribe else "")) == normalize(CASES[name])
    record["correct_context"] = "teal" in normalize(record["output_transcript"]).split() if name == "context_check" else None
    record["stop_recognized"] = stop_requested(record["input_transcript"]) if name == "stop" else None
    record["output_pcm_sha256"] = audio_hash.hexdigest() if record["output_samples"] else None
    return record


def interrupt_trial(client, first_clip, second_clip):
    """A paired provider experiment. Measures the server event, not speaker hardware."""
    attempt = {"model": client.config.model, "case": "provider_interruption",
               "status": "timeout", "interrupted_ms": None, "usage": []}
    started = time.perf_counter()
    barge = None
    phase = "initial"

    def read(timeout):
        response = client.read(timeout) or {}
        if usage := usage_fields(response.get("usageMetadata")):
            attempt["usage"].append(usage)
        content = response.get("serverContent", {})
        if barge is not None and content.get("interrupted") and attempt["interrupted_ms"] is None:
            attempt["interrupted_ms"] = round((time.perf_counter() - barge) * 1000, 3)
        return content

    def pace(clip):
        start = time.perf_counter()
        client.begin()
        for offset in range(0, len(clip), 1280):
            client.audio(clip[offset:offset+1280])
            deadline = start + min(offset + 1280, len(clip)) / (2 * RATE)
            while (remaining := deadline - time.perf_counter()) > 0:
                read(remaining)
        client.end()

    try:
        pace(first_clip)
        deadline = time.perf_counter() + 5
        while time.perf_counter() < deadline:
            content = read(.1)
            if any(decode_audio(part) for part in content.get("modelTurn", {}).get("parts", [])):
                phase = "barge"
                barge = time.perf_counter()
                pace(second_clip)
                break
        if barge is not None:
            deadline = time.perf_counter() + 12
            while time.perf_counter() < deadline:
                if read(.1).get("turnComplete") and attempt["interrupted_ms"] is not None:
                    attempt["status"] = "complete"
                    break
    except Exception as error:
        from voice_live import VoiceError
        attempt.update(status="error", error=str(error) if isinstance(error, VoiceError) else type(error).__name__)
    attempt.update(elapsed_ms=round((time.perf_counter() - started) * 1000, 3), phase=phase)
    return attempt


def main():
    parser = ArgumentParser()
    parser.add_argument("--fixtures", type=Path, required=True)
    parser.add_argument("--output", type=Path, required=True)
    parser.add_argument("--model", action="append", required=True)
    parser.add_argument("--exercise-controls", action="store_true")
    parser.add_argument("--confirmed-free-project", action="store_true", required=True)
    args = parser.parse_args()
    key = os.environ.get("GEMINI_API_KEY") or ""
    clips = {name: load_pcm(args.fixtures / (name + ".wav"), noise=name == "intent_noise")
             for name in CASES}
    with args.output.open("x", encoding="utf-8", newline="\n") as out:
        for model in args.model:
            client = GeminiLive(Config(model), key, system=SYSTEM)
            t0 = time.perf_counter()
            try:
                client.connect()
                connection_ms = round((time.perf_counter() - t0) * 1000, 3)
                verified_resume = {}
                for name, pcm in clips.items():
                    if name == "context_check" and args.exercise_controls and not client.config.transcribe:
                        verified_resume["resumption_handle_present"] = bool(client.handle)
                        if client.handle:
                            t0 = time.perf_counter()
                            client.connect(resume=True)
                            verified_resume["resumption_setup_ms"] = round((time.perf_counter() - t0) * 1000, 3)
                    record = turn(client, name, pcm)
                    record["connection_ms"] = connection_ms
                    if name == "context_check":
                        record.update(verified_resume)
                    out.write(json.dumps(record, ensure_ascii=True) + "\n")
                    out.flush()
                    print(model, name, record["status"], record["first_output_from_end_ms"], flush=True)
                    if record["status"] != "complete":
                        break
                else:
                    if args.exercise_controls and not client.config.transcribe:
                        record = interrupt_trial(client, load_pcm(args.fixtures / "barge_before.wav"), clips["stop"])
                        out.write(json.dumps(record) + "\n")
                        print(model, record["case"], record["status"], record["interrupted_ms"], flush=True)
            except Exception as error:
                from voice_live import VoiceError
                reason = str(error) if isinstance(error, VoiceError) else type(error).__name__
                out.write(json.dumps({"model": model, "status": "setup_error", "error": reason}) + "\n")
                print(model, reason, flush=True)
            finally:
                client.close()


if __name__ == "__main__":
    main()
