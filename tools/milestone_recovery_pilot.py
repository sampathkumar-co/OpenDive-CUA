"""Run a frozen positive pilot in resumable batches through Windows Workbench."""
import argparse
import hashlib
import json
import msvcrt
import os
from pathlib import Path
import subprocess
import sys
from urllib.parse import urlsplit

from g3_https_origin import MAX_RESEARCH_DOCUMENT, fetch


def digest(path):
    with path.open("rb") as stream:
        return hashlib.file_digest(stream, "sha256").hexdigest()


def write(path, value):
    temporary = path.with_name(path.name + ".tmp")
    with temporary.open("w", encoding="utf-8", newline="\n") as output:
        json.dump(value, output, indent=2)
        output.write("\n")
        output.flush()
        os.fsync(output.fileno())
    temporary.replace(path)



def preflight_sources(entries):
    urls = sorted({url for entry in entries for url in entry.get("urls", ())})
    rows = []
    for url in urls:
        try:
            observation = fetch(url, "https://" + urlsplit(url).netloc, lambda _: True, interactive=True, research_document=True)
            rows.append({"url": url, "accepted": True, "bytes": observation["bytes"]})
        except (ValueError, OSError) as error:
            rows.append({"url": url, "accepted": False, "reason": str(error)})
    return {"body_limit": MAX_RESEARCH_DOCUMENT, "sources": rows}

def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("binary", type=Path)
    parser.add_argument("fixture", type=Path)
    parser.add_argument("manifest", type=Path)
    parser.add_argument("output", type=Path)
    parser.add_argument("--browser-python", type=Path, required=True)
    parser.add_argument("--model", default="gemini-3.5-flash-lite")
    modes = parser.add_mutually_exclusive_group()
    modes.add_argument("--resume", action="store_true")
    modes.add_argument("--preflight-sources", action="store_true")
    parser.add_argument("--max-remote-objectives", type=int, choices=range(13), default=12)
    args = parser.parse_args()
    code = Path(__file__).resolve().parent
    manifest = json.loads(args.manifest.read_bytes())
    entries = manifest["positives"]
    ids = [entry["id"] for entry in entries]
    if len(entries) != 12 or len(set(ids)) != 12 or manifest["positive_threshold"] != 10:
        parser.error("invalid frozen positive pilot manifest")
    if args.preflight_sources:
        source_checks = preflight_sources(entries)
        print(json.dumps(source_checks, indent=2))
        return int(any(not row["accepted"] for row in source_checks["sources"]))
    runners = [code / name for name in ("milestone_recovery_pilot.py",
               "milestone_workbench_document.py", "milestone_workbench_public.py",
               "milestone_workbench_installed.py", "operator_app.py", "g3_https_origin.py")]
    identity = {"manifest_sha256": digest(args.manifest), "binary_sha256": digest(args.binary),
                "fixture_sha256": digest(args.fixture), "model": args.model,
                "browser_python": str(args.browser_python.resolve(strict=True)),
                "runner_sha256": {path.name: digest(path) for path in runners}}
    if not args.resume:
        source_checks = preflight_sources(entries)
        print(json.dumps(source_checks, indent=2), flush=True)
        if any(not row["accepted"] for row in source_checks["sources"]):
            parser.error("a frozen source is outside the runtime's supported fetch scope")
        args.output.mkdir(exist_ok=False)
        write(args.output / "source-preflight.json", source_checks)
    # Lock across every objective and checkpoint write. Windows releases it
    # if the runner exits abruptly; the journal still preserves in-flight state.
    with (args.output / "run.lock").open("a+b") as lock:
        lock.seek(0)
        try:
            msvcrt.locking(lock.fileno(), msvcrt.LK_NBLCK, 1)
        except OSError:
            parser.error("another runner owns this pilot directory")
        run_batch(args, parser, code, entries, ids, identity)


def run_batch(args, parser, code, entries, ids, identity):
    results = args.output / "results.json"
    if args.resume:
        state = json.loads(results.read_bytes())
        if state["identity"] != identity or [row["case"] for row in state["rows"]] != ids:
            parser.error("resume requires the exact frozen pilot, runtime, fixture and provider profile")
        for row in state["rows"]:
            if row["result"] == "running":
                row.update(result="interrupted", reason="Outcome uncertain; objective will not be replayed")
    else:
        state = {"manifest_sha256": identity["manifest_sha256"], "identity": identity,
                 "rows": [dict(case=e["id"], route=e["route"], result="pending") for e in entries],
                 "batches": []}
    batch = {"remote_objectives_started": 0, "provider_stop": None}
    state["batches"].append(batch)
    write(results, state)
    binary = str(args.binary.resolve(strict=True))
    for entry, item in zip(entries, state["rows"], strict=True):
        if item["result"] != "pending":
            continue
        name, route = entry["id"], entry["route"]
        raw, spec, log = (args.output / (name + suffix) for suffix in (".json", "-case.json", ".log"))
        if route == "installed_application" and "witness_automation_id" not in entry:
            item.update(result="blocked", reason="No prepared disposable installed-app session with the declared witness")
        elif route != "document" and (batch["provider_stop"] or
                batch["remote_objectives_started"] >= args.max_remote_objectives):
            continue
        else:
            if route == "document":
                write(spec, [entry])
                command = [sys.executable, "-B", str(code/"milestone_workbench_document.py"), binary, str(raw),
                    "--edit", "--save-copy", "--allow-existing-editor", "--local-only", "--case-file", str(spec), "--case", name]
            elif route == "installed_application":
                write(spec, entry)
                command = [sys.executable, "-B", str(code/"milestone_workbench_installed.py"), binary, str(raw),
                           "--case", str(spec), "--model", args.model]
                batch["remote_objectives_started"] += 1
            else:
                write(spec, {key: value for key, value in entry.items() if key not in {"route", "id"}})
                command = [str(args.browser_python), "-B", str(code/"milestone_workbench_public.py"), binary, str(raw),
                    "--case", str(spec), "--model", args.model, "--recovery-calls", "2", "--phase-timeout", "90"]
                if route in {"transfer", "learn"}:
                    command += ["--transfer", str(args.fixture.resolve(strict=True))]
                if route == "learn":
                    command.append("--learn")
                if route == "checkpoint":
                    command.append("--checkpoint")
                batch["remote_objectives_started"] += 1
            item["result"] = "running"
            write(results, state)
            with log.open("xb") as stream:
                try:
                    result = subprocess.run(command, stdout=stream, stderr=subprocess.STDOUT, timeout=315)
                    item["result"] = "witness_pass" if result.returncode == 0 else "failed"
                except subprocess.TimeoutExpired:
                    item["result"] = "timed_out"
            if raw.is_file():
                item["trace"] = raw.name
                content = raw.read_text(encoding="utf-8")
                for status in (401, 403, 429):
                    if f"planning endpoint returned HTTP {status}" in content:
                        batch["provider_stop"] = f"Planning provider HTTP {status}"
                data = json.loads(content)
                item.update(elapsed_ms=round(data["elapsed_ms"], 3), model_attempts=data["model_calls"],
                            reported_tokens=data["tokens"])
            elif route != "document":
                batch["provider_stop"] = "Attempt produced no trace; check runner and provider before resuming"
        print(json.dumps(item), flush=True)
        write(results, state)


if __name__ == "__main__":
    raise SystemExit(main())
