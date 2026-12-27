"""Run a synthetic-audio exercise against the packaged Workbench and real Gemini endpoints."""
import argparse
import csv
import json
import os
from pathlib import Path
import subprocess
import tempfile
import threading
import time
import tkinter as tk
import wave

from operator_app import Workbench
from operator_voice import Controls, Conversation
from voice_live import ASR, Config, GeminiLive, VoiceError
from voice_text import ChatConfig, answer, speak


def pump(tk_root, predicate, timeout=30):
    deadline = time.monotonic() + timeout
    while time.monotonic() < deadline:
        tk_root.update()
        if predicate():
            return True
        time.sleep(.01)
    return False


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("--binary", type=Path, required=True)
    parser.add_argument("--reasoning-model", choices=("gemini-3.8-flash", "gemini-3.1-flash-lite"),
                        default="gemini-3.1-flash-lite")
    parser.add_argument("--wave", type=Path, required=True)
    parser.add_argument("--output", type=Path, required=True)
    parser.add_argument("--confirmed-free-project", action="store_true", required=True)
    args = parser.parse_args()
    key = os.environ["GEMINI_API_KEY"]
    with wave.open(str(args.wave), "rb") as stimulus:
        clip = stimulus.readframes(stimulus.getnframes())
    clip += bytes(6400)
    evidence = {"source": "Windows System.Speech synthetic audio", "microphone_opened": False,
                "operator_approval": False, "verified_outcome": False, "qualification": False}
    with tempfile.TemporaryDirectory(prefix="opendive-g5-live-") as folder:
        base = Path(folder)
        workspace = base / "workspace"
        workspace.mkdir()
        (workspace / "north.txt").write_text("owned synthetic test", encoding="utf-8")
        sid = next(csv.reader(subprocess.check_output(["whoami.exe", "/user", "/fo", "csv", "/nh"],
                              text=True).splitlines()))[1].strip()
        subprocess.run(["icacls.exe", str(base), "/grant", f"*{sid}:RX"], check=True, capture_output=True)
        subprocess.run(["icacls.exe", str(workspace), "/grant", f"*{sid}:(OI)(CI)RX", "/T"],
                       check=True, capture_output=True)
        root = tk.Tk()
        root.withdraw()
        app = Workbench(root, args.binary.resolve(strict=True), base / "app")
        app.workspace.set(str(workspace))
        app.voice.controls = controls = Controls()
        controls.held.set()

        class SyntheticMic:
            def __init__(self, capture):
                if not capture:
                    raise AssertionError("ASR must not open a speaker")
                self.offset = 0
                self.due = time.monotonic()

            def read(self):
                if self.offset >= len(clip):
                    controls.held.clear()
                    return []
                if time.monotonic() < self.due:
                    return []
                sample = clip[self.offset:self.offset+640]
                self.offset += len(sample)
                self.due += .02
                return [sample]

            def close(self):
                pass

        transport = GeminiLive(Config(ASR), key)
        voice = Conversation(transport, controls, app.voice.publish, devices=SyntheticMic)
        worker = threading.Thread(target=voice.run, daemon=True)
        start = time.perf_counter()
        worker.start()
        try:
            if pump(root, lambda: app.voice.transcript.get() or app.voice.controls is None, 25):
                text = app.voice.transcript.get()
                evidence["transcript"] = text
                evidence["elapsed_to_draft_ms"] = round((time.perf_counter()-start) * 1000, 3)
                evidence["draft_auto_executed"] = app.process is not None
                if text:
                    app.voice.use_draft()
                    app.run_task()
                    def approve_fixture():
                        if app.pending:
                            evidence["operator_approval"] = True
                            app.allow.invoke()
                        return app.process is None
                    if pump(root, approve_fixture, 15):
                        evidence["verified_outcome"] = bool(app.final_verified)
                        evidence["verified_steps"] = app.checks
                        evidence["broker_status"] = app.status.get()
                    cfg = ChatConfig("https://generativelanguage.googleapis.com/v1beta/openai/chat/completions",
                                     args.reasoning_model, key)
                    t0 = time.perf_counter()
                    try:
                        response, usage = answer(cfg, text, threading.Event())
                        evidence["reasoning"] = {"model": cfg.model, "reply": response, "usage": usage,
                                                "elapsed_ms": round((time.perf_counter()-t0) * 1000, 3)}
                        t0 = time.perf_counter()
                        tts = speak(response, "Microsoft David Desktop")
                        try:
                            evidence["windows_tts_exit_code"] = tts.wait(timeout=15)
                            evidence["windows_tts_completion_ms"] = round((time.perf_counter()-t0) * 1000, 3)
                        finally:
                            if tts.poll() is None:
                                tts.terminate()
                    except VoiceError as error:
                        evidence["reasoning_error"] = str(error)
        finally:
            app.voice.stop()
            worker.join(12)
            if app.process:
                app.cancel(True)
                pump(root, lambda: app.process is None, 8)
            app.close()
    with args.output.open("x", encoding="utf-8") as out:
        json.dump(evidence, out, indent=2, ensure_ascii=True)
        out.write("\n")
    print(json.dumps(evidence))
    return 0 if evidence["verified_outcome"] else 1


if __name__ == "__main__":
    raise SystemExit(main())
