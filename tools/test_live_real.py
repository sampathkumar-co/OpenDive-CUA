"""Check the real-model test itself, with a small stand-in for the model."""
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
import json
from pathlib import Path
import sys
from threading import Thread
import time

sys.path.insert(0, str(Path(__file__).resolve().parent))
import live_real

PLANS = {
    "Write amber 41 in the document": [("set", "Text Editor", "amber 41")],
    "Add a new line that says milk to the document": [("append", "Text Editor", "\nmilk")],
    "no, write blue 9 in the document": [("set", "Text Editor", "blue 9")],
    "Write a two sentence thank you note for a customer in the document": [("set", "Text Editor", "Thank you for your order. We hope to see you again.")],
    "Put Ravi in Name, put amber 41 in Note and turn Hold on": [("set", "Name", "Ravi"), ("set", "Note", "amber 41"), ("on", "Hold", None)],
    "no, put blue 9 in Note": [("set", "Note", "blue 9")],
    "Put amber 41 in Note": [("set", "Note", "amber 41")],
    "Put amber 41 in Note and press Send order": [("set", "Note", "amber 41"), ("press", "Send order", None)],
}


class Handler(BaseHTTPRequestHandler):
    def log_message(self, *_):
        pass

    def do_POST(self):
        query = json.loads(json.loads(self.rfile.read(int(self.headers["Content-Length"])))["messages"][-1]["content"])
        time.sleep(0.6)
        said, screen = query["said"][-1], query["screen"]
        # Each version of Notepad has its own name for its only text area.
        area = next((row["name"] for row in screen if row["sort"] == "field"), "")
        plan = [(verb, area if name == "Text Editor" else name, text) for verb, name, text in PLANS.get(said, [])] or [("set", name, value) for name, value in
                                   (("Item", "chain"), ("Weight", "12"), ("Purity", "22K"), ("Length", "45"), ("Maker", "Asha"), ("Bin", "B7"))]
        if said.startswith("What does"):
            reply = {"acts": [], "done": True, "say": "At 14:20", "from": [row["n"] for row in screen if "14:20" in (row.get("value") or "")]}
        else:
            done = " ".join(query.get("finished_steps", []))
            left = [step for step in plan if f'"{step[1]}"' not in done and "declined" not in query.get("note", "")]
            acts = [{"n": next(row["n"] for row in screen if row["name"] == name), "do": verb, **({"text": text} if text else {})} for verb, name, text in left]
            # Like a real model: every step at once, and pointing at a field it filled is not an answer.
            reply = {"acts": acts, "done": not left, "say": "Done", "from": [] if left else [row["n"] for row in screen if row["name"] == plan[0][1]]}
        body = json.dumps({"choices": [{"finish_reason": "stop", "message": {"content": json.dumps(reply)}}],
                           "usage": {"prompt_tokens": 700, "completion_tokens": 40, "total_tokens": 740}}).encode()
        try:
            self.send_response(200)
            self.send_header("Content-Type", "application/json")
            self.send_header("Content-Length", str(len(body)))
            self.end_headers()
            self.wfile.write(body)
        except OSError:
            pass


def main():
    server = ThreadingHTTPServer(("127.0.0.1", 0), Handler)
    Thread(target=server.serve_forever, daemon=True).start()
    secret = "stand-in-key-0123456789"
    settings = {"OPENDIVE_PLANNING_ENDPOINT": f"http://127.0.0.1:{server.server_port}/v1/chat/completions", "OPENDIVE_MODEL": "stand-in",
                "OPENDIVE_LIVE_PRICES": "0.25,1.50", live_real.KEY: secret}
    output = Path(sys.argv[2])
    summary = live_real.run(Path(sys.argv[1]).resolve(strict=True), settings, output, pause=0)
    text = output.read_text(encoding="utf-8")
    print(text)
    assert secret not in text
    assert summary["passed"] == summary["tasks"] and not summary["unexpected_changes"] and not summary["wrong_claims"], summary


if __name__ == "__main__":
    main()
