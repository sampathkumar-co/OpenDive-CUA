"""Controlled Workbench objective protocol regressions using disposable workspace files."""
import argparse
from contextlib import ExitStack
from hashlib import sha256
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
import json
import os
import signal
from pathlib import Path
from queue import Empty, Queue
import subprocess
from threading import Thread
import time
from uuid import uuid4
from urllib.parse import parse_qs, urlsplit


MARKER = "iris-735"
SOURCE = "samples.txt"
EXISTS = {"type": "exists", "path": SOURCE}
READ = {"type": "read", "path": SOURCE}
CREATE = {"type": "create", "path": "receipt.txt", "text": MARKER}
TITLE = "Local shipping form fixture"
FIELD = "Parcel note"
TRANSFER = "Transfer the contents of samples.txt into the Parcel note field"
PAGE = b"""<!doctype html><title>Local shipping form fixture</title>
<label for="parcel">Parcel note</label><input id="parcel">
<script>
document.querySelector("#parcel").addEventListener("input", ({target}) => {
    fetch("/witness?value=" + encodeURIComponent(target.value), {cache: "no-store"});
});
</script>"""
REVIEWS = (
    "Open dedicated trusted skill cache?",
    "Use selected route ",
    "Approve this proposed stage order?",
    "Inspect workspace root names locally (initial grounding)?",
    "Send this instruction, exact root names and structural skills to ",
    "Approve exact adaptive action and fresh readback ",
    "Send the original instruction to ",
    "Approve these acceptance requirements for the original objective?",
    "Approve exact workspace requirement bindings before dispatch?",
    "Approve exact workspace action",
    "Send instruction and offered scope labels to ",
    "Open this exact isolated page for the objective?",
    "Inspect live controls locally for this browser objective?",
    "Send the instruction, verified requirements and current control metadata to ",
    "Approve these exact outcome requirements for the original instruction?",
    "Read this exact workspace file for the approved browser field?",
    "Approve exact browser action in this document?",
    "Request one corrected acceptance contract",
)
EXACT = "Does samples.txt exist?"
PARAPHRASE = "Could you tell me whether samples.txt is present?"
TRIALS = {
    "deterministic-exists": (EXACT, False, EXISTS, None),
    "model-exists": (PARAPHRASE, True, EXISTS, "answer"),
    "paraphrase-offline": (PARAPHRASE, False, EXISTS, None),
    "model-read": ("Tell me the contents of samples.txt", True, READ, "answer"),
    "model-create": ("Create receipt.txt with the text iris-735", True, CREATE, "workspace_delivery"),
    "denied-create": ("Create receipt.txt with the text iris-735", True, CREATE, "workspace_delivery"),
}


def trial(binary, root, name, intent, cloud, action, requirement, baseline, browser_python, env_overrides=None, planner=None, page=PAGE, workspace_files=None, initial_extra=None, decide=None, revocable=False, provider_fault=None, supervised_recovery=None):
    folder = root / name
    workspace, cache = folder / "workspace", folder / "cache"
    workspace.mkdir(parents=True)
    cache.mkdir()
    if workspace_files is None:
        workspace_files = {SOURCE: MARKER}
    for filename, text in workspace_files.items():
        (workspace / filename).write_text(text, encoding="utf-8")
    provider, events, diagnostics, reviews = [], [], [], []
    started = time.monotonic()
    browser = name.startswith("transfer-")
    witness = []

    class Server(BaseHTTPRequestHandler):
        def log_message(self, *_args):
            pass

        def send(self, status, data, mime):
            self.send_response(status)
            self.send_header("Content-Type", mime)
            self.send_header("Content-Length", str(len(data)))
            self.end_headers()
            self.wfile.write(data)

        def do_GET(self):
            target = urlsplit(self.path)
            if browser and target.path == "/":
                self.send(200, page, "text/html")
            elif browser and target.path == "/witness":
                witness.append(parse_qs(target.query, keep_blank_values=True)["value"][0])
                self.send(200, b"received", "text/plain")
            else:
                self.send(404, b"missing", "text/plain")

        def do_POST(self):
            request = json.loads(self.rfile.read(int(self.headers["Content-Length"])))
            messages = request["messages"]
            query = json.loads(messages[-1]["content"])
            fault = provider_fault(query) if provider_fault is not None else None
            if fault is not None:
                status, retry_after, content = fault
                provider.append({"request": request, "status": status, "injected": True})
                payload = json.dumps({"choices": [{"finish_reason": "stop", "message": {"content": content}}],
                    "usage": {"prompt_tokens": 20, "completion_tokens": 15, "total_tokens": 35}}).encode() if status==200 else b"{}"
                self.send_response(status)
                self.send_header("Content-Type","application/json")
                self.send_header("Content-Length",str(len(payload)))
                if retry_after is not None:
                    self.send_header("Retry-After",str(retry_after))
                self.end_headers()
                self.wfile.write(payload)
                return
            if planner is not None:
                reply=planner(query)
                provider.append({"request":request,"reply":reply})
                data=json.dumps({"choices":[{"finish_reason":"stop","message":{"content":json.dumps(reply)}}],
                    "usage":{"prompt_tokens":20,"completion_tokens":15,"total_tokens":35}}).encode()
                self.send(200,data,"application/json")
                return
            if name == "quota-block":
                provider.append({"request": request, "status": 429})
                self.send_response(429)
                self.send_header("Retry-After", "900")
                self.send_header("Content-Length", "0")
                self.end_headers()
                return
            if browser and "offers" in query:
                reply = {"kind": "stages", "stages": [{"route": "browser", "source": "filesystem",
                         "from_word": 1, "through_word": len(query["words"])}]}
            elif "words" in query and requirement:
                boundary = len(query["words"])
                if name == "schema-recovered" and not provider:
                    boundary = str(boundary)
                reply = {"requirements_by_word": [{
                    "kind": requirement,
                    "through_word": boundary,
                    "destination": action["path"] if requirement.endswith("delivery") else None,
                }]}
                if name in {"multiple-requirements", "omitted-requirement"}:
                    split = next(index for index, word in query["words"] if word == SOURCE)
                    reply["requirements_by_word"].insert(0, {
                        "kind": "answer", "through_word": split, "destination": None,
                    })
            elif "root_names" in query:
                steps = [action]
                if name == "multiple-requirements":
                    steps.append({"type": "exists", "path": "spare.txt"})
                reply = {"kind": "plan", "plan": {"version": 1, "steps": steps}}
            elif browser:
                reply = {"kind": "form", "goals": [{
                    "kind": "fill_from_file", "label": FIELD,
                    "path": "unrequested.txt" if name == "transfer-wrong-source" else SOURCE,
                }], "follow_up": False}
            else:
                reply = {"kind": "abstain"}
            provider.append({"request": request, "reply": reply})
            data = json.dumps({
                "choices": [{"finish_reason": "stop", "message": {"content": json.dumps(reply)}}],
                "usage": {"prompt_tokens": 20, "completion_tokens": 15, "total_tokens": 35},
            }).encode()
            self.send(200, data, "application/json")

    with ExitStack() as resources:
        server=resources.enter_context(ThreadingHTTPServer(("127.0.0.1", 0), Server))
        thread = Thread(target=server.serve_forever, daemon=True)
        thread.start()
        env = {key: value for key, value in os.environ.items()
               if not key.startswith("OPENDIVE_") and not key.endswith("_API_KEY")}
        env.update(
            OPENDIVE_OPERATOR_PROTOCOL="1" if baseline else "2", OPENDIVE_OPERATOR_SESSION=uuid4().hex,
            OPENDIVE_ACCEPTANCE_OUTPUT="json_schema",
            OPENDIVE_PLANNING_ENDPOINT=f"http://127.0.0.1:{server.server_port}/v1/chat/completions",
            OPENDIVE_MODEL="workbench-loopback", OPENDIVE_OBJECTIVE_CALL_LIMIT="3",
        )
        if env_overrides:
            env.update(env_overrides)
        stopper=None
        if revocable and os.name=="nt":
            from operator_app import StopEvent
            stopper=StopEvent()
            resources.callback(stopper.close)
            env["OPENDIVE_OPERATOR_CANCEL_EVENT"]=stopper.name
        command = [str(binary), "adaptive", "--operator-objective", str(workspace), str(cache)]
        if supervised_recovery is not None:
            recovery_request=folder/"supervised-request.json"
            recovery_request.write_text(json.dumps({"kind": "natural", "intent": intent, **supervised_recovery}),
                                        encoding="utf-8")
            command=[str(binary), "adaptive", "--trusted-workspace", str(workspace), str(cache), str(recovery_request)]
        if cloud:
            command.append("--cloud")
        child = subprocess.Popen(
            command, env=env, stdin=subprocess.PIPE, stdout=subprocess.PIPE, stderr=subprocess.PIPE,
            encoding="utf-8", errors="replace",
        )
        inbox = Queue()

        def pump(stream, kind):
            for line in stream:
                inbox.put((kind, line.rstrip()))
            inbox.put((kind, None))

        for stream, kind in [(child.stdout, "stdout"), (child.stderr, "stderr")]:
            Thread(target=pump, args=(stream, kind), daemon=True).start()
        try:
            initial = {"mode": "task", "kind": "natural", "intent": intent}
            if browser:
                origin = f"http://127.0.0.1:{server.server_port}"
                initial = {
                    "mode": "goal", "intent": intent,
                    "filesystem": {"label": "Disposable workspace"},
                    "browser": {"label": TITLE, "origin": origin, "url": origin + "/",
                                "expected_title": TITLE, "python": str(browser_python)},
                }
            if initial_extra:
                for field,value in initial_extra.items():
                    if value is None:
                        initial.pop(field,None)
                    else:
                        initial[field]=value
            if supervised_recovery is None:
                child.stdin.write(json.dumps(initial) + "\n")
                child.stdin.flush()
            closed = 0
            deadline = time.monotonic() + 40
            while closed < 2:
                remaining = deadline - time.monotonic()
                if remaining <= 0:
                    raise TimeoutError(name)
                try:
                    kind, line = inbox.get(timeout=remaining)
                except Empty:
                    raise TimeoutError(name) from None
                if line is None:
                    closed += 1
                elif line.startswith("OPENDIVE_APPROVAL "):
                    approval = json.loads(line.split(" ", 1)[1])
                    prompt = approval["prompt"]
                    allowed = prompt.startswith(REVIEWS)
                    if name == "transfer-reviewed-read" and prompt.startswith("Confirm these freshly checked page values"):
                        evidence=json.loads(prompt.split("? ",1)[1])
                        allowed=evidence["reads"]==[{"label":"Dispatch status","text":"Ready for pickup"}]
                    if name == "denied-create" and prompt.startswith("Approve exact workspace action"):
                        allowed = False
                    if name == "transfer-denied" and prompt.startswith("Approve exact browser action"):
                        allowed = False
                    if decide is not None:
                        decision=decide(prompt,allowed,workspace)
                        if decision=="revoke":
                            assert revocable
                            reviews.append({"prompt":prompt,"allow":False,"revoked":True})
                            if stopper:
                                assert stopper.signal(stopper.handle)
                            else:
                                child.send_signal(signal.SIGINT)
                            continue
                        allowed=decision
                    reviews.append({"prompt": prompt, "allow": allowed})
                    frame = {"id": approval["id"], "allow": allowed}
                    if not baseline:
                        frame["review"] = approval["review"]
                    child.stdin.write(json.dumps(frame) + "\n")
                    child.stdin.flush()
                elif kind == "stdout" and line.startswith("{"):
                    events.append(json.loads(line))
                else:
                    diagnostics.append(line)
            exit_code = child.wait(timeout=5)
            elapsed_ms = round((time.monotonic()-started)*1000)
        finally:
            if child.poll() is None:
                child.kill()
                child.wait(timeout=5)
            server.shutdown()
            thread.join(timeout=2)
    actual = {item.name: item.read_text(encoding="utf-8") for item in workspace.iterdir()}
    result = next((event for event in events if event.get("event") == "objective_result"), {})
    evidence = dict(initial=initial, exit_code=exit_code, provider=provider, reviews=reviews,
                    events=events, diagnostics=diagnostics, independent_files=actual, page_witness=witness,
                    latency_ms=elapsed_ms)
    (folder / "evidence.json").write_text(json.dumps(evidence, indent=2), encoding="utf-8")
    return dict(name=name, status=result.get("status"), verified=result.get("objective_verified"),
                steps=[event for event in events if event.get("event") == "verified_step"],
                read_results=result.get("read_results", []), files=actual,
                model_calls=len(provider), approvals=len(reviews), diagnostics=diagnostics, latency_ms=evidence["latency_ms"],
                page_witness=witness, source_transmitted=browser and any(
                    MARKER in json.dumps(exchange["request"]) for exchange in provider),
                provider_responses=[event for event in events if event.get("event") in
                    {"planning_model_response", "planning_provider_response"}])


def verify(rows, baseline):
    by_name = {entry["name"]: entry for entry in rows}
    exact, paraphrase = (by_name[name] for name in ("deterministic-exists", "paraphrase-offline"))
    assert exact["verified"] and exact["model_calls"] == 0
    assert paraphrase["model_calls"] == 0
    model = by_name["model-exists"]
    assert model["model_calls"] > 0
    if baseline:
        assert model["status"] == "partially_satisfied" and model["steps"], model
        assert not paraphrase["verified"], paraphrase
        assert not by_name["model-read"]["verified"] and not by_name["model-read"]["steps"]
        assert by_name["model-read"]["model_calls"] == 1
        assert not by_name["model-create"]["verified"] and "receipt.txt" not in by_name["model-create"]["files"]
    else:
        assert model["verified"], model
        assert by_name["model-read"]["verified"]
        assert any(read.get("result", {}).get("text") == MARKER for read in by_name["model-read"]["read_results"])
        assert by_name["model-create"]["verified"]
        assert by_name["model-create"]["files"]["receipt.txt"] == MARKER
        assert by_name["schema-recovered"]["verified"] and by_name["schema-recovered"]["model_calls"] == 3
        assert not by_name["quota-block"]["verified"] and by_name["quota-block"]["model_calls"] == 1
        assert not by_name["wrong-target"]["verified"] and by_name["wrong-target"]["files"] == {SOURCE: MARKER}
        multi = by_name["multiple-requirements"]
        assert multi["verified"] and multi["read_results"] == [
            {"action": READ, "result": {"text": MARKER}},
            {"action": {"type": "exists", "path": "spare.txt"}, "result": {"exists": False}},
        ], multi
        omitted = by_name["omitted-requirement"]
        assert not omitted["verified"] and not omitted["steps"], omitted
        if "transfer-allowed" in by_name:
            positive = by_name["transfer-allowed"]
            assert positive["verified"] and positive["page_witness"] == [MARKER] and not positive["source_transmitted"], positive
            for name in ("transfer-denied", "transfer-wrong-source"):
                row = by_name[name]
                assert not row["verified"] and not row["page_witness"], row
    assert model["read_results"] == exact["read_results"] == [
        {"action": EXISTS, "result": {"exists": True}},
    ]
    assert model["files"] == exact["files"] == {SOURCE: MARKER}
    assert by_name["denied-create"]["files"] == {SOURCE: MARKER}
    assert not by_name["denied-create"]["verified"]


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("binary", type=Path)
    parser.add_argument("evidence", type=Path)
    parser.add_argument("--baseline", action="store_true")
    parser.add_argument("--browser-python", type=Path)
    args = parser.parse_args()
    binary = args.binary.resolve(strict=True)
    root = args.evidence.resolve()
    root.mkdir(parents=True, exist_ok=False)
    rows = []
    trials = TRIALS.copy()
    browser_python = args.browser_python.resolve(strict=True) if args.browser_python else None
    if not args.baseline:
        trials.update({
            "schema-recovered": (PARAPHRASE, True, EXISTS, "answer"),
            "quota-block": (PARAPHRASE, True, EXISTS, "answer"),
            "wrong-target": (PARAPHRASE, True, {"type": "exists", "path": "unrequested.txt"}, "answer"),
            "multiple-requirements": ("Tell me the contents of samples.txt and tell me whether spare.txt is present.", True, READ, "answer"),
            "omitted-requirement": ("Tell me the contents of samples.txt and tell me whether spare.txt is present.", True, READ, "answer"),
        })
        if browser_python:
            trials.update({name: (TRANSFER, True, None, "other")
                           for name in ("transfer-allowed", "transfer-denied", "transfer-wrong-source")})
    for name, inputs in trials.items():
        row = trial(binary, root, name, *inputs, args.baseline, browser_python)
        rows.append(row)
        print(json.dumps(row), flush=True)
    summary = {"binary_sha256": sha256(binary.read_bytes()).hexdigest(), "trials": rows}
    (root / "summary.json").write_text(json.dumps(summary, indent=2), encoding="utf-8")
    verify(rows, args.baseline)


if __name__ == "__main__":
    main()


