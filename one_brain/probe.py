"""Stage 1. One fresh Live connection per generated picture. No desktop I/O."""
import base64
import io
import json
from pathlib import Path
import sys
import time

from PIL import Image, ImageDraw, ImageFont

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE.parent / "tools"))
from voice_live import Config, GeminiLive, VoiceError
from voice_try import saved_key

LEVELS = ("MINIMAL", "LOW", "MEDIUM")
LABELS = ("Orchid", "Maple", "Cobalt", "Peach", "River")
PROMPT = "Click the single blue button in this picture. Use click_name exactly once with its visible label."
SYSTEM = "Use the supplied tool to act on the pictured test window. Do not narrate. After the tool returns, say OK."


def picture(label):
    img = Image.new("RGB", (640, 360), "#f2f3f4")
    draw = ImageDraw.Draw(img)
    draw.rounded_rectangle((110, 115, 530, 245), 12, fill="#005abc")
    draw.text((320, 180), label, font=ImageFont.truetype("segoeuib.ttf", 54),
              anchor="mm", fill="white")
    out = io.BytesIO()
    img.save(out, format="PNG")
    return base64.b64encode(out.getvalue()).decode("ascii")


class ProbeConfig(Config):
    def setup(self, handle=None, system=None):
        setup = super().setup(handle, system)
        tool = {"name": "click_name", "description": "Click the button by exact visible name.",
                "behavior": "BLOCKING" if self.thinking == "MINIMAL" else "NON_BLOCKING",
                "parameters": {"type": "OBJECT", "properties": {"name": {"type": "STRING"}},
                               "required": ["name"]}}
        setup["setup"]["tools"] = [{"functionDeclarations": [tool]}]
        return setup


def listen(client, row, start):
    while time.monotonic() - start < 90:
        msg = client.read(.25) or {}
        content = msg.get("serverContent", {})
        status = content.get("interactionStatus")
        if status:
            row["statuses"].append(status)
        usage = msg.get("usageMetadata", {})
        if "totalTokenCount" in usage:
            row["last_total_tokens"] = usage["totalTokenCount"]
        calls = msg.get("toolCall", {}).get("functionCalls", [])
        if calls:
            replies = []
            for call in calls:
                valid = (call.get("name") == "click_name" and
                         isinstance(call.get("args", {}).get("name"), str) and
                         bool(call["args"]["name"].strip()))
                row["calls"] += 1
                if valid and not row["called"]:
                    row.update(called=True, ms=round(1000 * (time.monotonic() - start)),
                               right_label=call["args"]["name"] == row["label"])
                replies.append({"id": call.get("id"), "name": call.get("name"),
                                "response": {"recorded": bool(valid), "simulation": True}})
            client.send({"toolResponse": {"functionResponses": replies}})
        if status == "IDLE" or (row["level"] == "MINIMAL" and content.get("turnComplete")
                                and status != "IN_PROGRESS"):
            return "complete"
    return "timeout"


def trial(level, label):
    client = GeminiLive(ProbeConfig("gemini-4-live", thinking=level), saved_key(), system=SYSTEM)
    row = dict(level=level, label=label, sent=False, calls=0, called=False, statuses=[])
    try:
        client.connect()
        start = time.monotonic()
        client.image(picture(label))
        client.text(PROMPT)
        row["sent"] = True
        row["end"] = listen(client, row, start)
    except VoiceError as exc:
        row["end"] = str(exc)  # OpenDive's sanitized diagnostic only
    except Exception as exc:
        row["end"] = type(exc).__name__
    finally:
        client.close()
    return row


def main():
    log = HERE / "stage1.jsonl"
    history = [json.loads(s) for s in log.read_text().splitlines()] if log.exists() else []
    for level in LEVELS:
        for label in LABELS:
            if any(r["level"] == level and r["label"] == label and r["sent"] for r in history):
                continue
            row = trial(level, label)
            with log.open("a", encoding="utf-8") as f:
                print(json.dumps(row), file=f)
            print(row, flush=True)
            if row["end"] not in ("complete", "timeout"):
                return 2
    return 0


if __name__ == "__main__":
    sys.exit(main())
