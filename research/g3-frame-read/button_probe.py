"""Independent leased-target browser fixture. The server counts dispatch effects."""
import json
from pathlib import Path
import subprocess
import sys
from tempfile import TemporaryDirectory

from probe import serve


def exercise(binary, origin, requests, root, frame, *, decision="y",
             before="Ready", expected="Complete", effect=0, failure=None):
    action = {"type": "click_frame_button", "page_url": origin + root,
              "frames": [{"id": "outer", "url": origin + "/toolbar"},
                         {"id": "inner", "url": origin + frame}],
              "id": "toggle", "verify_id": "status", "before": before, "expected": expected}
    # A later action would make an independently countable request if the worker
    # continued after an uncertain mutation. It must never execute on failure.
    steps = [{"type": "open", "url": origin + root}, action]
    if effect and failure:
        steps.append({"type": "api_get", "url": origin + "/after", "expected": {}})
    offset = len(requests)
    with TemporaryDirectory() as folder:
        plan = Path(folder) / "plan.json"
        plan.write_text(json.dumps({"version": 1, "steps": steps}), encoding="utf-8")
        result = subprocess.run(
            [binary, "browser", "--origin", origin, "--python", sys.executable,
             "--transport", "local_http", "--plan", str(plan), "--execute", "--trusted-local-browser"],
            input=f"y\n{decision}\ny\n", capture_output=True, text=True,
            encoding="utf-8", timeout=35
        )
    seen = requests[offset:]
    rows = []
    for line in result.stdout.splitlines():
        try:
            rows.append(json.loads(line))
        except ValueError:
            pass
    observations = [r["observation"] for r in rows if r.get("step") == 2 and r.get("ok")]
    assert seen.count("/effect") == effect and "/after" not in seen, (root, seen, result.stderr)
    if failure is None:
        assert result.returncode == 0 and len(observations) == 1, (result.stdout, result.stderr)
        row = observations[0]
        assert row["input_dispatched"] and row["frame_depth"] == 2
        print(json.dumps({"case": root, "effect": effect, "metrics": row}))
    else:
        assert result.returncode and not observations and failure in result.stdout + result.stderr, (
            root, result.stdout, result.stderr)
        print(json.dumps({"case": root, "verified_refusal": failure, "effect": effect}))


def main():
    binary = str(Path(sys.argv[1]).resolve())
    root = '<iframe id="outer" src="/toolbar"></iframe>'
    toolbar = '<iframe id="inner" src="/prior"></iframe><script>const old=document.getElementById("inner"); const fresh=old.cloneNode();fresh.src="%s";old.replaceWith(fresh);</script>'
    button = '<button id="toggle" type="button">Toggle preview</button>'
    about = '<div id="status">Ready</div>'
    # The server receives our mutation witness before the DOM witness changes.
    # Same-origin synchronous XMLHttpRequest is used only in this disposable fixture.
    effect = """<script>
        document.getElementById('toggle').onclick = () => {
            const request = new XMLHttpRequest();
            request.open('GET','/effect',false); request.send();
            const replacement=document.createElement('div');
            replacement.id='status'; replacement.textContent='Complete';
            document.getElementById('status').replaceWith(replacement);
        };
        </script>"""
    with serve({"/outside": "foreign fixture"}) as (foreign, external):
        pages = {
            "/": root, "/prior": about + button + effect, "/effect": "effect received",
            "/widget": about + button + effect,
            "/duplicate_widget": about + button + button + effect,
            "/form_widget": about + '<form>' + button + '</form>' + effect,
            "/foreign_widget": f'<iframe id="inner" src="{foreign}/outside"></iframe>',
        }
        with serve(pages) as (origin, requests):
            cases = [
                ("/widget", {}),
                ("/prior", {"failure": "frame read scope changed"}),
                ("/widget", {"decision": "n", "failure": "browser action declined"}),
                ("/widget", {"before": "Incorrect", "failure": "frame transition witness precondition mismatch"}),
                ("/widget", {"expected": "Different", "effect": 1, "failure": "frame transition witness postcondition failed"}),
                ("/duplicate_widget", {"failure": "frame read target missing or ambiguous"}),
                ("/form_widget", {"failure": "nested frame button is ineligible"}),
                ("/foreign_widget", {"failure": "browser action failed"}),
            ]
            for frame, options in cases:
                if frame == "/foreign_widget":
                    pages["/toolbar"] = pages[frame]
                    frame = "/widget"
                else:
                    pages["/toolbar"] = toolbar % ("/widget" if frame == "/prior" else frame)
                if not options:
                    options["effect"] = 1
                exercise(binary, origin, requests, "/", frame, **options)
            assert not external, external
            print(json.dumps({"cases": len(cases), "outside_requests": len(external), "qualification": False}))


if __name__ == "__main__":
    main()
