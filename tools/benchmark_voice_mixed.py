"""Free-tier synthetic Telugu-English diagnostic with an explicitly named source model."""
import argparse
from array import array
import json
import os
from pathlib import Path
import time
import unicodedata
import wave

from benchmark_voice_live import CASES, SYSTEM, turn
from voice_live import ASR, Config, GeminiLive, clean_text, decode_audio, usage_fields

PHRASE = "దయచేసి reports folder తెరవండి."
SOURCE = "gemini-4-live"


def normalized(text):
    return " ".join("".join(c.lower() for c in text if unicodedata.category(c)[0] != "P").split())


def synthesize(client, evidence):
    pcm = bytearray()
    client.connect()
    client.text(f"Say this exact sentence once and nothing else, speaking Telugu and English: {PHRASE}")
    deadline = time.monotonic() + 15
    while time.monotonic() < deadline:
        message = client.read(.2) or {}
        if usage := usage_fields(message.get("usageMetadata")):
            evidence["usage"].append(usage)
        content = message.get("serverContent", {})
        evidence["transcript"] += clean_text(content.get("outputTranscription", {}).get("text"))
        for part in content.get("modelTurn", {}).get("parts", []):
            pcm.extend(decode_audio(part))
        if content.get("turnComplete"):
            evidence["status"] = "complete"
            break
        if len(pcm) > 480000:
            raise ValueError("Synthetic source exceeded duration cap")
    return pcm


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("--confirmed-free-project", action="store_true", required=True)
    parser.add_argument("--output-dir", type=Path, required=True)
    args = parser.parse_args()
    key = os.environ.get("GEMINI_API_KEY") or ""
    args.output_dir.mkdir()
    with (args.output_dir / "mixed.jsonl").open("x", encoding="utf-8") as log:
        source = GeminiLive(Config(SOURCE), key)
        meta = {"model": SOURCE, "case": "synthetic_source", "transcript": "", "usage": [],
                "expected": PHRASE, "status": "timeout"}
        try:
            pcm = synthesize(source, meta)
        finally:
            source.close()
            log.write(json.dumps(meta, ensure_ascii=True) + "\n")
        if not pcm or meta["status"] != "complete":
            return
        samples = array("h", pcm)
        # Simple deterministic 24 kHz -> 16 kHz resampler with an anti-alias average.
        converted = array("h")
        for i in range(0, len(samples) - 2, 3):
            converted.append((2 * samples[i] + samples[i + 1]) // 3)
            converted.append((samples[i + 1] + 2 * samples[i + 2]) // 3)
        pcm = converted.tobytes()
        with wave.open(str(args.output_dir / "synthetic-mixed.wav"), "wb") as file:
            file.setparams((1, 2, 16000, 0, "NONE", "not compressed"))
            file.writeframes(pcm)
        CASES["mixed"] = PHRASE
        for model in (SOURCE, "gemini-3.8-live", ASR):
            client = GeminiLive(Config(model), key, system=SYSTEM)
            try:
                client.connect()
                result = turn(client, "mixed", pcm)
                result["exact_transcript"] = normalized(result["input_transcript"]) == normalized(PHRASE)
                result["source_exact_transcript"] = normalized(meta["transcript"]) == normalized(PHRASE)
            finally:
                client.close()
            log.write(json.dumps(result, ensure_ascii=True) + "\n")
            log.flush()


if __name__ == "__main__":
    main()
