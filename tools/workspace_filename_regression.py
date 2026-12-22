"""Exercise live workspace filename binding through the normal objective protocol."""
import argparse
import json
from pathlib import Path

from workbench_objective_regression import trial


def main():
    args = argparse.ArgumentParser()
    args.add_argument("binary", type=Path)
    args.add_argument("evidence", type=Path)
    parsed = args.parse_args()
    binary = parsed.binary.resolve(strict=True)
    root = parsed.evidence.resolve()
    root.mkdir(parents=True, exist_ok=False)
    inventory = {
        "arrival.txt": "identifier with no trailing punctuation",
        "arrival.txt,": "literal trailing comma",
        "freight log; west.txt": "quoted name and punctuation",
        "handover.txt": "plain bare filename",
        "handover\u200b.txt": "different file with a zero-width separator",
        "handover\u00ad.txt": "different file with a soft hyphen",
        "తెలుగు\u200dపేరు.txt": "multilingual fixture",

    }
    cases = [
        ("sentence-question", "Can you tell me what is in handover.txt?", "handover.txt", True),
        ("sentence-stop", "Tell me the contents of handover.txt; please.", "handover.txt", True),
        ("quoted-spaces", "Retrieve the text in “freight log; west.txt”, please.", "freight log; west.txt", True),
        ("quoted-literal-comma", 'Could you read "arrival.txt,"?', "arrival.txt,", True),
        ("ambiguous-comma", "Please tell me what arrival.txt, contains.", "arrival.txt", False),
        ("wrong-quoted-name", 'Please tell me what "arrival.txt," contains.', "arrival.txt", False),
        ("ambiguous-offline", "Exists arrival.txt,", "arrival.txt", False),
        ("hidden-separator-denied", 'Please tell me the contents of "handover\u200b.txt".', "handover\u200b.txt", False),
        ("soft-hyphen-denied", 'Please tell me the contents of "handover\u00ad.txt".', "handover\u00ad.txt", False),
        ("telugu-joiner", 'Please tell me the contents of "తెలుగు\u200dపేరు.txt".', "తెలుగు\u200dపేరు.txt", True),
        ("report-existing", "Report whether handover.txt exists?", "handover.txt", True),
    ]
    rows = []
    for name, objective, path, expected in cases:
        exists = name in {"ambiguous-offline", "report-existing"}
        row = trial(binary, root, name, objective, name != "ambiguous-offline",
                    {"type": "exists" if exists else "read", "path": path},
                    "answer", False, None, workspace_files=inventory)
        assert row["verified"] == expected, row
        assert row["files"] == inventory, row
        if expected:
            assert row["steps"][0]["action"]["path"] == path, row
            observed = row["read_results"][0]["result"]
            assert observed == ({"exists": True} if exists else {"text": inventory[path]}), row
        else:
            assert not row["steps"] and not row["read_results"], row
        rows.append(row)
        print(json.dumps(row), flush=True)
    destination = "new manifest; west.txt"
    payload = "disposable receipt text"
    row = trial(binary, root, "punctuated-destination",
                f'Could you write {payload} to “{destination}”?', True,
                {"type": "create", "path": destination, "text": payload},
                "workspace_delivery", False, None, workspace_files=inventory)
    assert row["verified"] and row["files"] == {**inventory, destination: payload}, row
    rows.append(row)
    print(json.dumps(row), flush=True)
    (root / "summary.json").write_text(json.dumps({"cases": len(rows), "rows": rows}, indent=2), encoding="utf-8")


if __name__ == "__main__":
    main()
