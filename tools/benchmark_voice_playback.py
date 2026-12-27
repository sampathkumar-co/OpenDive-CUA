"""Measure WinMM queue completion and reset with silent PCM, without a microphone."""
from argparse import ArgumentParser
import json
from pathlib import Path
import time

from voice_audio import PcmDevice
from voice_live import VoiceError


def playback():
    try:
        device = PcmDevice(False)
        try:
            started = time.perf_counter()
            device.write(bytes(4800))
            while device.queued_bytes and time.perf_counter() - started < 1:
                time.sleep(.005)
                device.reap()
            result = {"silent_pcm_queued_bytes": 4800, "completed": device.queued_bytes == 0,
                      "queue_to_completion_ms": round(1000 * (time.perf_counter() - started), 3)}
            device.write(bytes(48000))
            started = time.perf_counter()
            device.clear()
            result.update(reset_ms=round(1000 * (time.perf_counter() - started), 3),
                          bytes_after_reset=device.queued_bytes)
            return result
        finally:
            device.close()
    except VoiceError as error:
        return {"status": "unavailable", "error": str(error)}


if __name__ == "__main__":
    parser = ArgumentParser()
    parser.add_argument("--output", type=Path, required=True)
    args = parser.parse_args()
    with args.output.open("x", encoding="utf-8") as out:
        json.dump(playback(), out)
        out.write("\n")
