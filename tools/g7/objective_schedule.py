"""Development test of coordinated workspace-to-browser execution through the normal entry."""
import argparse
import json
from pathlib import Path
import subprocess
import sys
from tempfile import TemporaryDirectory

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
import g3_workflows as fixture
import os

# This harness answers approvals itself. Plain piped input is refused by default.
os.environ.setdefault("OPENDIVE_SUPERVISED_STDIN", "1")


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("exe", type=Path)
    parser.add_argument("output", type=Path)
    args = parser.parse_args()
    args.output.mkdir()
    fixture.SELECTORS = "dom"
    app = fixture.APPS[0]
    page = fixture.page
    fixture.page = lambda app, token: page(app, token).replace(
        'get("option").addEventListener',
        'get("editor").addEventListener("input",e=>report("filled",e.target.value));'
        'get("option").addEventListener', 1,
    )
    outside, fixture.outside_url = fixture.launch(True)
    server, origin = fixture.launch()
    try:
        with TemporaryDirectory() as temp:
            root = Path(temp)
            workspace, cache = root / "workspace", root / "cache"
            workspace.mkdir()
            cache.mkdir()
            source = workspace / "dispatch.txt"
            value = "Approved shipment reference"
            source.write_text(value, encoding="utf-8")
            for token, label, success in (
                ("eligible", "dom_id:editor", True),
                ("absent", "dom_id:nonexistent", False),
            ):
                fixture.records[token] = {"app": app, "events": [], "navigations": 0, "state_reads": 0}
                url = f"{origin}/app/{app[0]}?token={token}"
                request = {"mode": "route",
                    "intent": f'Check if dispatch.txt exists then fill "{label}" with the contents of "dispatch.txt"',
                    "filesystem": {"label": "Test workspace"},
                    "browser": {"label": "Owned form", "origin": origin, "url": url,
                                "expected_title": app[1], "python": sys.executable}}
                response = subprocess.run(
                    [str(args.exe.resolve()), "adaptive", "--operator-objective", str(workspace), str(cache)],
                    input=json.dumps(request) + "\n" + "y\n" * 32, text=True, encoding="utf8",
                    capture_output=True, timeout=45,
                )
                events = [json.loads(line) for line in response.stdout.splitlines() if line.startswith("{")]
                terminal = [record for record in events if record.get("event") == "objective_result"]
                witness = fixture.records[token]["events"]
                (args.output / (token + ".json")).write_text(json.dumps({
                    "events": events, "stderr": response.stderr, "exit": response.returncode,
                    "independent_browser_effects": witness,
                }, indent=2), encoding="utf8")
                assert len(terminal) == 1 and terminal[0]["objective_verified"] == success, terminal
                assert terminal[0]["status"] == ("fully_verified" if success else "partially_satisfied"), terminal
                assert terminal[0]["verified_effects"] == int(success), terminal
                assert terminal[0]["outstanding_requirements"] == (0 if success else 2), terminal
                mutations = [event for event in witness if event[0] != "context_prior"]
                assert mutations == ([["filled", value]] if success else []), witness
                assert not any(event.get("event") == "model_call_attempt" for event in events)
                assert source.read_text(encoding="utf8") == value and not fixture.outside_requests
        print("2/2 coordinated objectives, one verified mutation and zero model calls")
    finally:
        server.shutdown()
        server.server_close()
        outside.shutdown()
        outside.server_close()


if __name__ == "__main__":
    main()
