"""Development regressions with independent browser, disk and provider witnesses."""

import argparse
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
import json
import os
from pathlib import Path
import subprocess
import sys
from tempfile import TemporaryDirectory
from threading import Thread

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
import g3_workflows as fixture

# This harness answers approvals itself. Plain piped input is refused by default.
os.environ.setdefault("OPENDIVE_SUPERVISED_STDIN", "1")


RESEARCH_CLAUSES = ("Identify the permitted use of Example Domain.", "State its warning about operational use.",
                    "Put the findings in facts.txt.")
RESEARCH_USE = "It is for documentation examples without needing permission."
RESEARCH_WARNING = "avoid relying on it for testing and monitoring purposes"
RESEARCH_ANSWER = f"{RESEARCH_USE} The site says to {RESEARCH_WARNING}."
QUOTE_CLAUSE = "Quote only a statement describing the permitted use of Example Domain."
QUOTE_TEXT = "documentation examples without needing permission"


class Gateway(BaseHTTPRequestHandler):
    def do_POST(self):
        data = json.loads(self.rfile.read(int(self.headers["Content-Length"])))
        query = json.loads(data["messages"][1]["content"])
        self.server.requests += 1
        if query.get("surface") == "research" and query["intent"].startswith(QUOTE_CLAUSE):
            export = query["intent"][len(QUOTE_CLAUSE):].strip()
            reply = {"requirements": [{"kind": "quotation", "excerpt": QUOTE_CLAUSE},
                                      {"kind": "workspace_delivery", "excerpt": export,
                                       "destination": export.removesuffix(".").rsplit(maxsplit=1)[1]}]}
        elif query.get("surface") == "research":
            reply = {"requirements": [
                {"kind": "answer", "excerpt": text} for text in RESEARCH_CLAUSES[:2]
            ] + [{"kind": "workspace_delivery", "excerpt": RESEARCH_CLAUSES[2], "destination": "facts.txt"}]}
        elif query.get("surface") == "browser":
            reply = {"requirements": [{"kind": "answer", "excerpt": "Copy the report summary"},
                                      {"kind": "workspace_delivery", "excerpt": "into report.txt.",
                                       "destination": "report.txt"}]}
        elif "pages" in query:
            passages = query["pages"][0]["passages"]
            matched = [item["position"] for item in passages
                       if "documentation examples" in item["text"] or RESEARCH_WARNING in item["text"]]
            reply = {"kind": "research", "per_page": [matched[:3]],
                     "answer": RESEARCH_USE if self.server.incomplete else RESEARCH_ANSWER}
            if query["quote_only"]:
                reply.pop("answer")
        elif "sources" in query:
            excerpts = [item for page in query["sources"] for item in page["passages"]]
            evidence = []
            coverage = []
            facts = (((QUOTE_TEXT, "permitted use"),) if query["deliverable"] == "quotation" else
                     (("documentation examples", "permitted use"), (RESEARCH_WARNING, "operational use")))
            for index, (fact, requirement) in enumerate(facts, start=1):
                if self.server.incomplete and index == 2:
                    break
                source = next(item for item in excerpts if fact in item["text"])
                if source["evidence_id"] not in evidence:
                    evidence.append(source["evidence_id"])
                coverage.append({"requirement_id": index, "request_excerpt": requirement, "answer_excerpt": fact,
                                 "source_excerpt": fact, "evidence_id": source["evidence_id"]})
            reply = {"decision": "supported", "evidence": evidence, "coverage": coverage}
        else:
            text = next(row for row in query["observation"]["controls"] if row.get("text") == fixture.APPS[0][2])
            reply = {"kind": "form", "follow_up": False,
                     "goals": [{"kind": "read", "label": text["label"], "output": "report.txt"}]}
        body = json.dumps({"choices": [{"message": {"content": json.dumps(reply)}}]}).encode()
        self.send_response(200)
        self.send_header("Content-Length", str(len(body)))
        self.end_headers()
        self.wfile.write(body)

    def log_message(self, *_):
        pass


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("binary", type=Path)
    parser.add_argument("output", type=Path)
    parser.add_argument("--public-research", action="store_true")
    args = parser.parse_args()
    args.output.mkdir()
    app = fixture.APPS[0]
    fixture.SELECTORS = "dom"
    page = fixture.page
    fixture.page = lambda current, token: page(current, token).replace(
        '<p id="summary"', '<p aria-label="Report summary" id="summary"', 1)
    outside, fixture.outside_url = fixture.launch(True)
    server, origin = fixture.launch()
    gateway = ThreadingHTTPServer(("127.0.0.1", 0), Gateway)
    gateway.requests = 0
    Thread(target=gateway.serve_forever, daemon=True).start()
    env = dict(os.environ, OPENDIVE_PLANNING_ENDPOINT=f"http://127.0.0.1:{gateway.server_port}/v1/chat/completions",
               OPENDIVE_MODEL="owned-receipt-fixture")
    env.pop("OPENDIVE_OBJECTIVE_CALL_LIMIT", None)
    try:
        with TemporaryDirectory() as directory:
            root = Path(directory)
            workspace, cache = root / "workspace", root / "cache"
            workspace.mkdir()
            cache.mkdir()
            args_base = [str(args.binary.resolve(strict=True)), "adaptive"]

            def scope(token):
                fixture.records[token] = {"app": app, "events": [], "navigations": 0, "state_reads": 0}
                return {"label": "Owned receipt test", "origin": origin,
                        "url": f"{origin}/app/{app[0]}?token={token}",
                        "expected_title": app[1], "python": sys.executable}

            def run(token, option, tail, stdin, settings):
                response = subprocess.run(
                    [*args_base, option, str(workspace), str(cache), *tail],
                    input=stdin + "y\n" * 48, env=settings, capture_output=True,
                    text=True, encoding="utf-8", errors="replace", timeout=50,
                )
                events = [json.loads(line) for line in response.stdout.splitlines() if line.startswith("{")]
                (args.output / f"{token}.json").write_text(json.dumps({
                    "events": events, "exit": response.returncode, "diagnostics": response.stderr,
                    "independent_browser_events": fixture.records.get(token, {}).get("events", []),
                }, indent=2), encoding="utf-8")
                receipts = [row for row in events if row.get("event") == "objective_result"]
                assert len(receipts) == 1, (events, response.stderr)
                return receipts[0]

            export = {"mode": "goal", "intent": "Copy the report summary into report.txt.",
                      "browser": scope("export")}
            receipt = run("export", "--operator-objective", ["--cloud"], json.dumps(export) + "\n", env)
            assert (workspace / "report.txt").read_text(encoding="utf-8") == app[2]
            assert receipt["verified_effects"] == 1 and receipt["objective_verified"], receipt
            assert len([item for item in receipt["requirements"]
                        if item["criterion"] == "delivery" and item["satisfied"]]) == 1, receipt
            assert not fixture.records["export"]["events"]

            browser = scope("uncertain")
            request = {"intent": "Apply the fixture change and check the result.", "browser": browser, "graph": [
                {"id": "open", "step": {"kind": "browser", "action": {
                    "type": "navigate", "url": browser["url"], "expected_title": app[1]}}},
                {"id": "apply", "depends_on": ["open"], "step": {"kind": "browser", "action": {
                    "type": "click", "id": "dom_id:apply", "verify_id": "dom_id:status", "expected": "Unavailable witness"}}},
            ]}
            graph = root / "graph.json"
            graph.write_text(json.dumps(request), encoding="utf-8")
            receipt = run("uncertain", "--operator-workflow", [str(graph)], "", env)
            assert fixture.records["uncertain"]["events"] == [["applied", ""]]
            assert receipt["status"] == "effect_uncertain" and receipt["verified_effects"] == 0, receipt

            limited = {"mode": "discover", "intent": "Tell me whether I have a local report."}
            count = gateway.requests
            receipt = run("zero-budget", "--operator-objective", ["--cloud"], json.dumps(limited) + "\n",
                          dict(env, OPENDIVE_OBJECTIVE_CALL_LIMIT="0"))
            assert not receipt["objective_verified"] and gateway.requests == count, receipt
            assert not fixture.outside_requests
            if args.public_research:
                research = {"mode": "goal", "intent": " ".join(RESEARCH_CLAUSES),
                            "public_research": {"urls": ["https://example.com/"], "python": sys.executable}}
                for incomplete in (True, False):
                    gateway.incomplete = incomplete
                    token = "research-incomplete" if incomplete else "research-export"
                    receipt = run(token, "--operator-objective", ["--cloud"], json.dumps(research) + "\n", env)
                    assert receipt["objective_verified"] is not incomplete, receipt
                    output = workspace / "facts.txt"
                    assert output.exists() is not incomplete, receipt
                    if not incomplete:
                        assert output.read_text(encoding="utf-8").startswith(RESEARCH_ANSWER)
                        assert receipt["verified_effects"] == 1
                print("2/2 public research development cases with independent file readback")
                quote = dict(research, intent=f"{QUOTE_CLAUSE} Put the quotation in restored.txt.")
                checkpoint = {"mode": "pause", "name": "research.json"}
                pause = run("quotation-pause", "--operator-objective", ["--cloud"],
                            json.dumps(dict(quote, checkpoint=checkpoint)) + "\n", env)
                output = workspace / "restored.txt"
                assert pause["reason"] == "checkpoint_saved" and not output.exists(), pause
                checkpoint["mode"] = "resume"
                count = gateway.requests
                payload = json.dumps(dict(quote, checkpoint=checkpoint)) + "\n"
                receipt = run("quotation-resume", "--operator-objective", ["--cloud"], payload, env)
                assert receipt["objective_verified"] and receipt["planning_attempts"] == 0, receipt
                expected = output.read_bytes()
                assert QUOTE_TEXT.encode() in expected and gateway.requests == count
                repeated = run("quotation-consumed", "--operator-objective", ["--cloud"], payload, env)
                assert not repeated["objective_verified"] and output.read_bytes() == expected and gateway.requests == count
                train = dict(research, intent=f"{QUOTE_CLAUSE} Put the quotation in trained.txt.", learn=True)
                receipt = run("quotation-train", "--operator-objective", ["--cloud"], json.dumps(train) + "\n", env)
                assert receipt["objective_verified"], receipt
                count = gateway.requests
                replay = dict(research, intent=f"{QUOTE_CLAUSE} Put the quotation in replay.txt.")
                receipt = run("quotation-replay", "--operator-objective", ["--cloud"], json.dumps(replay) + "\n", env)
                assert receipt["objective_verified"] and receipt["planning_attempts"] == 0, receipt
                assert (workspace / "replay.txt").read_bytes() == (workspace / "trained.txt").read_bytes()
                assert gateway.requests == count
                print("5/5 research pause, resume, replay-refusal, training and learned-replay development cases")
        print("3/3 development cases with independent file, browser event, and provider witnesses")
    finally:
        for service in (gateway, server, outside):
            service.shutdown()
            service.server_close()


if __name__ == "__main__":
    main()
