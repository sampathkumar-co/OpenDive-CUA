"""One-shot recorded-speech evaluation. Never open an audio device or persist PCM."""
import argparse
import collections
import hashlib
import io
import json
import math
import platform
import re
import wave
import zipfile
from concurrent.futures import ProcessPoolExecutor
from pathlib import Path

import numpy as np

ROOT = Path(__file__).resolve().parent
DETECTOR = "3076d82d9328d045716d9eae85412803b852820682c933d27f49c4d16f5739f8"
SR = 16000
COUNT = 120
SALT = "opendive/g5/human-a/v1/"
WORDS = ("go", "yes", "left", "up", "down", "right", "no")


def digest(data):
    return hashlib.sha256(data).hexdigest()


def rank(name):
    return digest((SALT + name).encode())


def speaker(name):
    return name.split("/")[-1].split("_nohash_")[0]


def select(names):
    # Split by person before choosing recordings. Never inspect waveforms here.
    groups = collections.defaultdict(list)
    for name in names:
        if re.fullmatch(r"mini_speech_commands/[a-z]+/[a-zA-Z0-9]+_nohash_[0-9]+\.wav", name):
            key = int(rank(speaker(name))[:8], 16) % 10
            if key < 5:
                groups[name.split("/")[1]].append(name)
            elif key == 5:
                groups["render"].append(name)
            # Buckets 6-9 remain unused. No fresh-holdout claim on repeated runs.
    for values in groups.values():
        values.sort(key=rank)
    used = set()

    def take(word):
        for name in groups[word]:
            if speaker(name) not in used:
                used.add(speaker(name))
                return name
        raise ValueError("insufficient distinct speakers for " + word)

    playback = [take("render") for _ in range(8)]
    cases = []
    for i in range(COUNT):
        cases.append(dict(index=i, stop=take("stop"), other=take(WORDS[i % len(WORDS)]),
                          render=playback[i % len(playback)], quiet=(i % 2 == 0),
                          room=("simple", "simple", "dense", "dense")[i % 4],
                          seed=int(rank(str(i))[:12], 16)))
    if len(used) != COUNT * 2 + 8:
        raise ValueError("speaker overlap")
    return cases


def read_pcm(z, name):
    if z.getinfo(name).file_size > 100000:
        raise ValueError("unexpected WAV size")
    with wave.open(io.BytesIO(z.read(name))) as audio:
        if audio.getparams()[:3] != (1, 2, SR):
            raise ValueError("unexpected WAV format")
        return np.frombuffer(audio.readframes(audio.getnframes()), dtype="<i2").astype(float) / 32768


def normalize(x, level):
    # Onset is computed before gain, echo and noise. No detector output is used.
    rms = np.sqrt(np.mean(np.pad(x, (0, -len(x) % 160)).reshape(-1, 160)**2, axis=1))
    peak = rms.max()
    if peak <= 0:
        raise ValueError("silent recording")
    active = rms >= peak * .1
    starts = np.flatnonzero(active[1:] & active[:-1])
    return x * (level / peak), int(starts[0]) * 160 if starts.size else None


def classify(onset, hit, negative):
    if negative:
        return "false_pause" if hit is not None else "correct_rejection"
    if onset is None:
        return "unscorable"
    if hit is None:
        return "miss"
    if hit < onset:
        return "early"
    return "timely" if hit - onset <= SR // 4 else "late"


def measure(task):
    from barge_in_bench import SparsePauseGate, FRAME, HISTORY
    path, case = task
    rng = np.random.default_rng(case["seed"])
    start = int(rng.integers(3200, 8000))
    n = SR * 2
    with zipfile.ZipFile(path) as z:
        playback, _ = normalize(read_pcm(z, case["render"]), .15)
        render = np.resize(playback, n)
        delay = int(rng.integers(350, 2100))
        impulse = np.zeros(3200)
        impulse[delay] = rng.uniform(.25, .75)
        impulse[delay + 315] = impulse[delay] * -.32
        if case["room"] == "dense":
            tail = np.arange(1050)
            impulse[delay+1:delay+1051] += rng.normal(0, .014, len(tail)) * np.exp(-tail / 530)
        echo = np.convolve(render, impulse)[:n]
        background = echo + rng.normal(0, .006, n)
        ref = np.pad(render.astype(np.float32), (HISTORY, 0))
        rows = []
        for kind in ("stop", "other", "negative"):
            mic = background.copy()
            onset = None
            if kind != "negative":
                speech, offset = normalize(read_pcm(z, case[kind]), .035 if case["quiet"] else .11)
                mic[start:start+len(speech)] += speech
                onset = start + offset if offset is not None else None
            mic = np.clip(mic, -1, 1).astype(np.float32)
            for sensitive in (False, True):
                gate = SparsePauseGate(sensitive=sensitive)
                hit = None
                for i in range(0, n, FRAME):
                    if gate.feed(mic[i:i+FRAME], ref[i:i+HISTORY+FRAME])[0]:
                        hit = i + FRAME
                        break
                rows.append(dict(index=case["index"], room=case["room"], kind=kind,
                                 quiet=case["quiet"], sensitive=sensitive,
                                 onset=onset, hit=hit, input_sha256=digest(mic.tobytes()),
                                 status=classify(onset, hit, kind == "negative")))
        return rows


def summarize(rows):
    keys = {(r["index"], r["kind"], r["sensitive"]): r for r in rows}
    if len(keys) != 6 * COUNT or len(rows) != len(keys):
        raise ValueError("incomplete or duplicated trials")
    for i in range(COUNT):
        for kind in ("stop", "other", "negative"):
            a, b = [keys[i, kind, flag] for flag in (False, True)]
            if (a["input_sha256"], a["onset"]) != (b["input_sha256"], b["onset"]):
                raise ValueError("unpaired input")
    out = []
    for sensitive in (False, True):
        for kind in ("stop", "other", "negative"):
            for group in ("all", "simple", "dense", "quiet", "normal"):
                subset = [r for r in rows if r["sensitive"] == sensitive and r["kind"] == kind
                          and group in ("all", r["room"], "quiet" if r["quiet"] else "normal")]
                counts = collections.Counter(r["status"] for r in subset)
                # Any early, missing or unscorable result ranks worse than all finite lags.
                finite = sorted((r["hit"] - r["onset"]) / 16 for r in subset
                                if r["status"] in ("timely", "late"))
                k = math.ceil(.95 * len(subset)) - 1
                out.append(dict(sensitive=sensitive, kind=kind, group=group, n=len(subset),
                                counts=dict(counts), p95_ms=finite[k] if k < len(finite) else None))
    return out


def main():
    p = argparse.ArgumentParser()
    p.add_argument("archive", type=Path)
    p.add_argument("output", type=Path)
    args = p.parse_args()
    if digest((ROOT / "barge_in_bench.py").read_bytes()) != DETECTOR:
        raise ValueError("detector changed; retire this evaluation")
    with zipfile.ZipFile(args.archive) as z:
        cases = select(z.namelist())
    args.output.mkdir(exist_ok=False)
    manifest = dict(cases=cases, detector=DETECTOR, archive=digest(args.archive.read_bytes()),
                    python=platform.python_version(), numpy=np.__version__, script=digest(Path(__file__).read_bytes()))
    (args.output / "manifest.json").write_text(json.dumps(manifest, indent=2))
    rows = []
    with (args.output / "trials.jsonl").open("x") as f, ProcessPoolExecutor(2) as pool:
        for batch in pool.map(measure, [(args.archive, c) for c in cases]):
            rows.extend(batch)
            for r in batch:
                print(json.dumps(r), file=f, flush=True)
    result = summarize(rows)
    (args.output / "summary.json").write_text(json.dumps(result, indent=2))
    for row in result:
        print("G5_HOLDOUT", json.dumps(row), flush=True)


if __name__ == "__main__":
    main()
