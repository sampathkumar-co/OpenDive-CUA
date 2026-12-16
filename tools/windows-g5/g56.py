"""G5.5 paired development ablation: compare the intermediate linear AEC tap to final suppression.
No audio devices, new speakers, oracle timing in detector, or production stop.
"""
import argparse
import ctypes as C
import collections
import hashlib
import json
import math
import statistics
import time
import zipfile
from pathlib import Path

import numpy as np
import g51
import g5_holdout as audit
from barge_in_bench import SparsePauseGate, FRAME, HISTORY

ARMS = ("sparse", "webrtc", "cascade", "linear_rms", "linear_sparse")
KINDS = ("negative", "stop", "other")


def cascade(render, clean):
    if len(render) != len(clean) or not len(clean) or len(clean) % FRAME:
        raise ValueError("invalid audio length")
    ref = np.pad(render, (HISTORY, 0))
    gate = SparsePauseGate(sensitive=False)
    for i in range(0, len(clean), FRAME):
        if gate.feed(clean[i:i+FRAME], ref[i:i+HISTORY+FRAME])[0]:
            return i + FRAME
    return None


def load_linear(path):
    lib = C.CDLL(str(path.resolve()))
    fn = lib.cancel_echo_linear
    ptr = np.ctypeslib.ndpointer(dtype=np.float32, ndim=1, flags="C_CONTIGUOUS")
    fn.argtypes = [ptr,ptr,ptr,ptr,C.c_size_t]
    fn.restype = C.c_int
    def apply(render,mic):
        if len(render)!=len(mic) or not len(mic) or len(mic)%160:
            raise ValueError("invalid length")
        full, linear = np.empty_like(mic), np.empty_like(mic)
        rc = fn(render,mic,full,linear,len(mic))
        if rc or not np.all(np.isfinite(linear)) or not np.all(np.isfinite(full)):
            raise RuntimeError(f"linear AEC failed: {rc}")
        return full,linear
    return apply


def summarize(rows):
    keys = {(r["index"], r["kind"]) for r in rows}
    if len(rows) != 360 or keys != {(i, k) for i in range(120) for k in KINDS}:
        raise ValueError("incomplete or duplicate paired cases")
    summary = {}
    for arm in ARMS:
        summary[arm] = {}
        for group in ("all", "simple", "dense", "quiet", "normal"):
            group_stats = {}
            for kind in KINDS:
                if group in ("quiet", "normal") and kind == "negative":
                    continue
                sub = [r for r in rows if r["kind"] == kind and
                       group in ("all", r["room"], "quiet" if r["quiet"] else "normal")]
                if len(sub) != (120 if group == "all" else 60):
                    raise ValueError("wrong denominator")
                counts = collections.Counter(r[arm]["status"] for r in sub)
                lags = sorted((r[arm]["hit"] - r["onset"]) / 16 for r in sub
                              if r[arm]["status"] in ("timely", "late"))
                rank = math.ceil(len(sub) * .95) - 1
                group_stats[kind] = dict(n=len(sub), counts=dict(counts),
                                        p95_audio_ms=lags[rank] if rank < len(lags) else None)
            summary[arm][group] = group_stats
    def metrics(arm):
        a = summary[arm]["all"]
        return (a["stop"]["counts"].get("timely", 0),
                a["other"]["counts"].get("timely", 0),
                a["negative"]["counts"].get("false_pause", 0))
    old = metrics("sparse")
    candidates = {arm:metrics(arm) for arm in ("linear_rms","linear_sparse")}
    dominates = {arm: (new[0]>=old[0] and new[1]>=old[1] and new[2]<=old[2] and new!=old)
                 for arm,new in candidates.items()}
    if old != (86, 89, 29) or metrics("webrtc") != (63, 86, 13):
        raise ValueError("archived comparison changed")
    if metrics("cascade") != (62,86,1):
        raise ValueError("G5.5 control changed")
    return dict(arms=summary, baseline=list(old), candidates=candidates,
                paired_tradeoff_improved=dominates,
                decision="consider fresh holdout only" if any(dominates.values()) else "retain sparse baseline",
                scope="retired recordings; offline audio positions only",
                median_aec_processing_ms=statistics.median(r["aec_ms"] for r in rows),
                median_cascade_until_hit_or_end_ms=statistics.median(r["cascade_ms"] for r in rows))


def run(archive, library, linear_library, output):
    source = Path("research/g5-audit-a")
    manifest = json.loads((source/"manifest.json").read_text())
    if audit.digest(archive.read_bytes()) != manifest["archive"]:
        raise ValueError("corpus checksum")
    if audit.digest(Path(audit.__file__).read_bytes()) != manifest["script"]:
        raise ValueError("replay script changed")
    from barge_in_bench import __file__ as sparse_source
    if audit.digest(Path(sparse_source).read_bytes()) != manifest["detector"]:
        raise ValueError("sparse detector changed")
    prior = {(r["index"],r["kind"]):r for r in map(json.loads,
             Path("research/g51/second51/paired.jsonl").read_text().splitlines())}
    if len(prior) != 360:
        raise ValueError("missing archived baseline")
    apply = g51.load_filter(library)
    apply_linear = load_linear(linear_library)
    output.mkdir(exist_ok=False)
    rows = []
    with zipfile.ZipFile(archive) as z, (output/"paired.jsonl").open("x") as log:
        for case in manifest["cases"]:
            for kind, render, mic, onset in g51.frames(z, case):
                old = prior[case["index"], kind]
                if audit.digest(mic.tobytes()) != old["input_sha256"] or onset != old["onset"]:
                    raise ValueError("changed audio")
                start = time.perf_counter()
                clean = apply(render,mic)
                aec_ms = (time.perf_counter()-start)*1000
                if not np.all(np.isfinite(clean)):
                    raise ValueError("nonfinite AEC output")
                # Must reproduce the previous WebRTC/RMS arm before comparison.
                if g51.pause(clean) != old["webrtc"]["hit"]:
                    raise ValueError("AEC control did not reproduce")
                start = time.perf_counter()
                hit = cascade(render,clean)
                cascade_ms = (time.perf_counter()-start)*1000
                row = {k:old[k] for k in ("index","room","kind","quiet","onset","input_sha256","sparse","webrtc")}
                row["cascade"] = dict(hit=hit,status=audit.classify(onset,hit,kind=="negative"))
                full,linear = apply_linear(render,mic)
                # The tap must not change the final AEC output; refuse incomparable runs.
                np.testing.assert_allclose(full,clean,atol=1e-6,rtol=1e-5)
                for name, candidate in (("linear_rms",g51.pause(linear)),
                                         ("linear_sparse",cascade(render,linear))):
                    row[name] = dict(hit=candidate,status=audit.classify(onset,candidate,kind=="negative"))
                row["linear_sha256"] = hashlib.sha256(linear.tobytes()).hexdigest()
                row["linear_rms_amplitude"] = float(np.sqrt(np.mean(linear**2)))
                row.update(aec_ms=aec_ms,cascade_ms=cascade_ms,
                           render_sha256=hashlib.sha256(render.tobytes()).hexdigest(),
                           cleaned_sha256=hashlib.sha256(clean.tobytes()).hexdigest())
                rows.append(row)
                print(json.dumps(row),file=log,flush=True)
    result = summarize(rows)
    (output/"summary.json").write_text(json.dumps(result,indent=2))
    print("G56",json.dumps(result),flush=True)


if __name__ == "__main__":
    p=argparse.ArgumentParser()
    for name in ("archive","library","linear_library","output"):
        p.add_argument(name,type=Path)
    run(**vars(p.parse_args()))
