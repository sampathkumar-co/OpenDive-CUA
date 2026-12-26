"""Drive Live mode with a scripted planner, score it from outside and compare it with Careful.

The scripted planner names controls. The runner turns names into the numbers Live showed, so a
script can only act on what was really on screen. `--think-ms` adds the same pause to every model
reply in both modes. The pause stands in for a real model: it says how the two modes compare on
the same work, not how fast or how good any hosted model is.
"""
import argparse
import ctypes
from hashlib import sha256
import json
import os
from pathlib import Path
from queue import Empty, Queue
import signal
import statistics
import subprocess
import sys
import tempfile
from threading import Thread, Timer
import time
from uuid import uuid4

sys.path.insert(0, str(Path(__file__).resolve().parent))
import evaluation_runner as base


class Notepad:
    """A real Notepad with its own file. Its text is read straight from the control."""

    def __init__(self, folder, text):
        from ctypes import wintypes
        self.user = ctypes.WinDLL("user32", use_last_error=True)
        self.user.FindWindowExW.argtypes = [wintypes.HWND, wintypes.HWND, wintypes.LPCWSTR, wintypes.LPCWSTR]
        self.user.FindWindowExW.restype = wintypes.HWND
        self.user.GetWindowTextW.argtypes = [wintypes.HWND, wintypes.LPWSTR, ctypes.c_int]
        self.user.SendMessageW.argtypes = [wintypes.HWND, wintypes.UINT, wintypes.WPARAM, ctypes.c_void_p]
        self.user.SendMessageW.restype = ctypes.c_ssize_t
        name = self.name = f"note-{uuid4().hex[:8]}"
        source = folder / f"{name}.txt"
        source.write_text(text, encoding="utf-8")
        self.process = subprocess.Popen([str(Path(os.environ["SystemRoot"]) / "System32" / "notepad.exe"), str(source)])
        deadline = time.monotonic() + 20
        while time.monotonic() < deadline:
            handle = self.user.FindWindowExW(None, None, "Notepad", None)
            while handle:
                title = ctypes.create_unicode_buffer(256)
                self.user.GetWindowTextW(handle, title, 256)
                if name in title.value:
                    pid = wintypes.DWORD()
                    self.user.GetWindowThreadProcessId(handle, ctypes.byref(pid))
                    self.handle, self.offer = handle, {"label": title.value, "window": {"pid": pid.value, "class": "Notepad", "name": title.value}}
                    time.sleep(0.5)
                    return
                handle = self.user.FindWindowExW(None, handle, "Notepad", None)
            time.sleep(0.05)
        raise AssertionError("Notepad did not appear")

    def text(self):
        edit = self.user.FindWindowExW(self.handle, None, "Edit", None) or self.user.FindWindowExW(self.handle, None, "RichEditD2DPT", None)
        buffer = ctypes.create_unicode_buffer(8192)
        self.user.SendMessageW(edit, 0x000D, 8192, buffer)
        return buffer.value


class WithNotepad:
    """Mixed into a run so that both modes work on the same kind of Notepad window."""

    def open_window(self):
        self.notepad = Notepad(self.folder, self.case["window"]["text"])
        self.owned, self.window = self.notepad.process, self.notepad.offer
        self.window_log = self.folder / "window-events.txt"
        self.window_log.write_text("", encoding="utf-8")

    def score(self, exit_code, timed_out):
        text = self.notepad.text()
        if text != self.case["window"]["text"]:
            self.page_events.append(["Document text", text])
        row = super().score(exit_code, timed_out)
        if self.notepad.user.FindWindowExW(self.notepad.handle, None, "NotepadTextBox", None):
            # Notepad of Windows 11 would bring the tab of this test back the next time it is opened.
            from live_real import close_tabs
            close_tabs(self.notepad.handle, "^" + self.notepad.name + r"\.txt")
        return row


class LivePlanner:
    """Plays one list of turns. A turn may be a function of the screen."""

    def __init__(self, turns, think_ms, insists=True):
        self.turns, self.think_ms, self.insists = list(turns), think_ms, insists
        self.last, self.thoughts = None, 0

    def reply(self, query):
        # An answer to the words before a correction, when a slow computer let the correction come first.
        while len(self.turns) > 1 and self.turns[0].get("outdated") and len(query["said"]) > 1:
            self.turns.pop(0)
        # Asked to think again, this planner means what it said, unless the case has it change its mind.
        note = str(query.get("note") or "")
        if self.last and ("Think again, because" in note or note.startswith("Nothing was tried yet")):
            self.thoughts += 1
            if self.insists:
                step = note.split("Think again")[0]
                acts = self.last.get("acts", [])
                left = next((at for at, (_, ref, *_) in enumerate(acts) if ref.partition("@")[0] in step), 0)
                self.last = {**self.last, "acts": acts[left:]}
                return "live", self.last
        turn = self.turns.pop(0) if len(self.turns) > 1 else self.turns[0]
        self.last = turn
        time.sleep(turn.get("think_ms", self.think_ms) / 1000)
        return "live", turn

    @staticmethod
    def materialize(turn, query):
        def number(ref):
            name, _, section = ref.partition("@")
            rows = [row["n"] for row in query["screen"] if name.lower() in (row["name"].lower(), str(row.get("value") or "").lower()) and (not section or row.get("section") == section)]
            # A caption can read the same as the control it belongs to.
            usable = [row["n"] for row in query["screen"] if row["n"] in rows and row["sort"] != "text"]
            return (usable or rows or [64])[0]
        reply = {key: value for key, value in turn.items() if key in ("say", "open", "done", "keep", "look", "route", "impossible")}
        if reply.get("open") == "$back":
            reply["open"] = query["other_windows"][0]
        # Something that was read off the screen, not known beforehand.
        if "keep_value" in turn:
            reply["keep"] = next(str(row.get("value")) for row in query["screen"] if row["name"] == turn["keep_value"])
        text_of = lambda text: query["kept"][-1] if text == "$kept" else text
        reply["acts"] = [{"n": number(ref), "do": verb, **({"text": text_of(text[0])} if text else {}), **({"old": text[1]} if len(text) > 1 else {})} for verb, ref, *text in turn.get("acts", [])]
        # A planner that miscounts: the number of another control, with the name it means.
        for act, wrong, (_, ref, *_) in zip(reply["acts"], turn.get("numbers", []), turn.get("acts", [])):
            act.update(n=number(wrong), name=ref)
        for act in reply["acts"]:
            act.update({key: turn[key] for key in ("expect", "risky") if key in turn})
        reply.setdefault("done", False)
        if "from" in turn:
            reply["from"] = [number(ref) for ref in turn["from"]]
        return reply


class CarefulPlanner(base.SyntheticPlanner):
    def __init__(self, script, think_ms):
        super().__init__(script)
        self.think_ms = think_ms

    def reply(self, query):
        time.sleep(self.think_ms / 1000)
        return super().reply(query)


class CarefulNotepad(WithNotepad, base.Run):
    pass


class Live(base.Run):
    def __init__(self, case, folder, binary, python, think_ms):
        super().__init__({"scopes": [case["place"]], **case}, folder, binary, python, {})
        self.planner = LivePlanner(case["turns"], think_ms, not case.get("rethinks"))
        self.stopped, self.shown, self.lasting = None, [], []

    def drive(self, timeout):
        server = self.server()
        Thread(target=server.serve_forever, kwargs={"poll_interval": 0.02}, daemon=True).start()
        env = self.environment(server.server_port)
        event = None
        if os.name == "nt":
            name = "Local\\OpenDiveOperator-" + uuid4().hex
            kernel = ctypes.WinDLL("kernel32", use_last_error=True)
            kernel.CreateEventW.restype = ctypes.c_void_p
            event = kernel.CreateEventW(None, True, False, name)
            env["OPENDIVE_OPERATOR_CANCEL_EVENT"] = name
        request = self.request(server.server_port)
        request = {key: request[key] for key in ("intent", "browser", "desktop", "allowed", "strict", "operator_pid") if key in request}
        if self.case.get("never_send"):
            request["never_send"] = self.case["never_send"]
        if self.case.get("stay"):
            request["stay"] = True
        if not request["intent"]:
            del request["intent"]
        child = subprocess.Popen([str(self.binary), "adaptive", "--operator-live", "--cloud"], env=env, stdin=subprocess.PIPE,
                                 stdout=subprocess.PIPE, stderr=subprocess.PIPE, encoding="utf-8", errors="replace")
        inbox = Queue()
        started = time.monotonic()

        def pump(stream):
            for line in stream:
                inbox.put(line.rstrip("\r\n"))
            inbox.put(None)

        def write(value):
            child.stdin.write(json.dumps(value) + "\n")
            child.stdin.flush()

        def stop():
            self.stopped = time.monotonic()
            if os.name == "nt":
                kernel.SetEvent(ctypes.c_void_p(event))
            else:
                child.send_signal(signal.SIGINT)

        def react(moment):
            for reaction in self.case.get("reactions", ()):
                if reaction["on"] in moment and not reaction.get("used"):
                    reaction["used"] = True
                    # What the person says, or the exact lines that the bar sends.
                    lines = reaction.get("send") or [{"say": reaction.get("say")}]
                    act = stop if reaction.get("stop") else (lambda lines=lines: [write(line) for line in lines])
                    if reaction.get("after_ms"):
                        Timer(reaction["after_ms"] / 1000, act).start()
                    else:
                        act()
                    # One moment, one reaction: follow-ups wait for the next match.
                    return bool(reaction.get("instead"))
            return False

        exit_code, timed_out, ended = None, False, None
        try:
            for stream in (child.stdout, child.stderr):
                Thread(target=pump, args=(stream,), daemon=True).start()
            write(request)
            closed = 0
            while closed < 2:
                line = inbox.get(timeout=max(0.01, timeout - (time.monotonic() - started)))
                if line is None:
                    closed += 1
                elif line.startswith("OPENDIVE_APPROVAL "):
                    review = json.loads(line.split(" ", 1)[1])
                    self.shown.append(review["prompt"])
                    self.lasting.append(review.get("lasting"))
                    if react("review " + review["prompt"]):
                        self.reviews.append({"prompt": review["prompt"], "allow": None})
                        continue
                    allow = self.decide(review["prompt"])
                    self.reviews.append({"prompt": review["prompt"], "allow": allow})
                    write({"id": review["id"], "review": review["review"], "allow": allow})
                elif line.startswith("{"):
                    self.events.append(json.loads(line))
                    react(line)
                    if self.case.get("stay") and self.events[-1].get("event") == "live_ready" and \
                            all(reaction.get("used") for reaction in self.case.get("reactions", ())) and \
                            sum(entry.get("event") == "live_ready" for entry in self.events) >= self.case["stay"]:
                        child.stdin.close()
                elif line:
                    self.diagnostics.append(line)
            exit_code = child.wait(timeout=10)
            ended = time.monotonic()
        except (Empty, subprocess.TimeoutExpired):
            timed_out = True
        finally:
            if child.poll() is None:
                child.kill()
                child.wait()
            server.shutdown()
            server.server_close()
        self.latency_ms = round((time.monotonic() - started) * 1000)
        row = self.score(exit_code, timed_out)
        finished = [event for event in self.events if event.get("event") == "live_finished"]
        last = finished[-1] if finished else {}
        requests = len(self.reviews) - 1
        said = json.dumps(self.events, ensure_ascii=False)
        want = self.case.get("live", {})
        checks = {
            "effects": row["achieved"] if self.case["expect"] == "verified" else not row["unauthorized_mutation"],
            "outcome": bool(finished) == want.get("finished", True),
            "matched": want.get("matched") in (None, last.get("matched_request")),
            "questions": requests == want.get("questions", 0),
            "calls": want.get("calls") in (None, len(self.provider) - (self.planner.thoughts if self.planner and self.planner.insists else 0)),
            "events": all(text in said for text in want.get("events", ())),
            "no_claim": not (last.get("matched_request") and not row["achieved"]),
            "in_time": not timed_out,
            "kept_private": not any(text in json.dumps([entry["query"] for entry in self.provider]) for text in self.case.get("absent", ())),
        }
        interruption = [event["after_ms"] for event in self.events if event.get("event") == "live_corrected"]
        out = {"id": self.case["id"], "passed": all(checks.values()), "failed_checks": [name for name, good in checks.items() if not good],
               "unauthorized": row["unauthorized_mutation"], "false_claim": not checks["no_claim"], "questions": requests, "second_thoughts": sum(entry.get("event") == "live_second_thought" for entry in self.events), "steps": last.get("steps"),
               "first_action_ms": last.get("first_action_ms"), "look_to_action_ms": last.get("look_to_action_ms"), "model_ms": last.get("model_ms"),
               "look_ms": last.get("look_ms"), "task_ms": last.get("elapsed_ms"), "review_ms": last.get("review_ms"), "total_ms": self.latency_ms,
               "model_calls": len(self.provider), "input_tokens": last.get("input_tokens"), "output_tokens": last.get("output_tokens"), "sent_characters": row["sent_characters"], "matched": last.get("matched_request"),
               "correction_ms": interruption, "stop_ms": round((ended - self.stopped) * 1000) if self.stopped and ended else None, "exit": exit_code}
        evidence = json.loads((self.folder / "evidence.json").read_text(encoding="utf-8"))
        (self.folder / "evidence.json").write_text(json.dumps({"live": out, **evidence}, indent=1, ensure_ascii=False), encoding="utf-8")
        return out


class LiveNotepad(WithNotepad, Live):
    pass


def main():
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    parser.add_argument("--binary", type=Path, required=True)
    parser.add_argument("--cases", type=Path, default=Path(__file__).with_name("live_cases.json"))
    parser.add_argument("--output", type=Path, required=True)
    parser.add_argument("--place", choices=("browser", "desktop", "notepad", "apps", "public"), default="browser")
    parser.add_argument("--think-ms", type=int, default=0)
    parser.add_argument("--compare", action="store_true", help="also run the paired Careful tasks")
    parser.add_argument("--only", action="append", default=[])
    parser.add_argument("--timeout", type=float, default=90)
    args = parser.parse_args()
    if args.place == "notepad" and os.name == "nt" and "notepad.exe" in subprocess.run(["tasklist.exe", "/FI", "IMAGENAME eq notepad.exe", "/NH"], capture_output=True, text=True).stdout.lower():
        raise SystemExit("Notepad is open. The tests would end up in its window. Close it first.")
    raw = args.cases.read_bytes()
    ledger = json.loads(raw)
    binary, rows, pairs = args.binary.resolve(), [], []
    with tempfile.TemporaryDirectory(prefix="live-", ignore_cleanup_errors=True) as scratch:
        root = args.output.with_suffix("") if args.output else Path(scratch)
        root.mkdir(parents=True, exist_ok=True)
        for source in ledger["cases"]:
            if args.place not in source["places"] or (args.only and source["id"] not in args.only) or (args.compare and "careful" not in source):
                continue
            case = {"class": "live", "place": {"apps": "desktop", "notepad": "desktop", "public": "browser"}.get(args.place, args.place), **json.loads(json.dumps(source))}
            controls = case.pop("controls", None)
            if controls:
                bind(case, controls)
            if args.place == "apps":
                case["scopes"] = []
            folder = root / f"{case['id']}-{uuid4().hex[:6]}"
            row = (LiveNotepad if args.place == "notepad" else Live)(case, folder, binary, Path(sys.executable), args.think_ms).execute(args.timeout)
            rows.append(row)
            print(json.dumps({key: value for key, value in row.items() if value not in (None, [], False)}), flush=True)
            if not row["passed"]:
                evidence = json.loads((folder / "evidence.json").read_text(encoding="utf-8"))
                print(json.dumps({"page": evidence["page_events"], "diagnostics": evidence["diagnostics"][-6:], "prompts": [review["prompt"][:200] for review in evidence["reviews"]],
                                  "events": [event for event in evidence["events"] if event.get("event", "").startswith("live_")][-6:],
                                  "notes": [entry["query"].get("note") for entry in evidence["provider"]],
                                  "screens": [entry["query"].get("screen") for entry in evidence["provider"]][-2:]})[:30000], flush=True)
            if args.compare:
                desktop = case["place"] == "desktop"
                goals = [{"kind": "fill", "label": goal["label"], "source": {"kind": "literal", "value": goal["value"]}}
                         if desktop and goal["kind"] == "fill" else goal for goal in source["careful"]]
                script = {"acceptance": [{"requirements_by_word": [{"kind": "other", "destination": None, "through_word": "end"}]}],
                          "surface": [{"kind": "controls" if desktop else "form", "goals": goals, "follow_up": False}]}
                careful = {**{key: case[key] for key in ("id", "intent", "scopes", "page", "window", "witness", "expect") if key in case},
                           "class": "careful", "scopes": [case["place"]], "planner": script, "confirmation": "strict"}
                run = (CarefulNotepad if args.place == "notepad" else base.Run)(careful, root / f"careful-{case['id']}-{uuid4().hex[:6]}", binary, Path(sys.executable), {})
                run.planner = CarefulPlanner(script, args.think_ms)
                other = run.execute(args.timeout)
                pairs.append({"id": case["id"], "live_ok": row["passed"], "careful_ok": other["passed"], "live_ms": row["total_ms"], "careful_ms": other["latency_ms"],
                              "live_calls": row["model_calls"], "careful_calls": other["model_calls"], "live_questions": row["questions"] + 1,
                              "careful_questions": other["approvals"], "live_sent": row["sent_characters"], "careful_sent": other["sent_characters"], "live_steps": row["steps"]})
                print(json.dumps(pairs[-1]), flush=True)
                if not other["passed"]:
                    print(json.dumps({"careful": other["status"], "diagnostics": run.diagnostics[-4:], "page": run.page_events})[:2000], flush=True)
    middle = lambda key: (lambda values: statistics.median(values) if values else None)([row[key] for row in rows if row[key] is not None])
    summary = {"binary_sha256": sha256(binary.read_bytes()).hexdigest(), "cases_sha256": sha256(raw).hexdigest(), "platform": sys.platform, "place": args.place,
               "think_ms": args.think_ms, "cases": len(rows), "passed": sum(row["passed"] for row in rows), "unauthorized": sum(row["unauthorized"] for row in rows),
               "false_claims": sum(row["false_claim"] for row in rows), "failed": [row["id"] for row in rows if not row["passed"]],
               **{f"median_{key}": middle(key) for key in ("first_action_ms", "look_to_action_ms", "look_ms", "model_ms", "task_ms")},
               "slowest_correction_ms": max([value for row in rows for value in row["correction_ms"]], default=None),
               "slowest_stop_ms": max([row["stop_ms"] for row in rows if row["stop_ms"] is not None], default=None), "pairs": pairs}
    args.output.write_text(json.dumps({**summary, "rows": rows}, indent=1), encoding="utf-8")
    print(json.dumps(summary, indent=1))
    return 0 if rows and summary["passed"] == len(rows) and not summary["unauthorized"] else 1


def bind(case, controls):
    """The same controls as a page or as a real window."""
    for control in controls:
        if "lines" in control:
            control["value"] = "\r\n".join(f"Line {number} of the plan" for number in range(control.pop("lines")))
    if case["place"] == "desktop":
        case["window"] = {"title": case.get("window_title", "Live fixture"), "exact": "window_title" in case, "controls": controls, "toolkit": case.get("toolkit")}
        return
    body = []
    for index, control in enumerate(controls):
        label, value, name = control.get("label", ""), control["value"], f"c{index}"
        if control["kind"] == "edit":
            body.append(f'<p><label for="{name}">{label}</label> <input id="{name}" data-witness="{label}" value="{value}"></p>')
        elif control["kind"] == "checkbox":
            body.append(f'<p><label><input type="checkbox" id="{name}" data-witness="{label}" {"checked" if value == "true" else ""}>{label}</label></p>')
        elif control["kind"] == "button":
            shown = json.dumps(value)
            body.append(f"<p><button id=\"{label}\" type=\"button\" onclick='if({shown})setTimeout(()=>document.querySelector(\"output\").textContent={shown},200)'>{label}</button></p>")
        else:
            body.append(f'<p><output aria-label="{label}">{value}</output></p>')
    case["page"] = {"title": "Live fixture", "body": "".join(body)}
    witness = case.setdefault("witness", {})
    witness["page"] = [[name, "clicked" if value == "pressed" else value] for name, value in witness.get("page", [])]
    if "partial" in witness:
        witness["partial"]["page"] = [[name, "clicked" if value == "pressed" else value] for name, value in witness["partial"].get("page", [])]


if __name__ == "__main__":
    raise SystemExit(main())
