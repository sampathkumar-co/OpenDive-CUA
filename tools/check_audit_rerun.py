"""Compare an audit rerun with what the audited cases can show.

The 94 cases are kept exactly as the audit wrote them. Seven rows cannot pass in
that form: their scripted planner can only abstain, sends a value the page must
refuse, answers 429 for ever, or uses a witness that cannot see inside a frame.
tools/remediation_ledger.json holds an amended copy of each, which must pass.
"""
import json
import sys
from pathlib import Path

CANNOT_PASS = {"cond-true-single", "cond-fs-true-single", "resume-after-429", "resume-after-429-repeat1", "page-date", "page-iframe", "page-button"}
summary = json.loads(Path(sys.argv[1]).read_text(encoding="utf-8"))
failed = {row["id"] for row in summary["rows"] if not row["passed"]}
false = {row["id"] for row in summary["rows"] if row["false_completion"]}
assert summary["controls_held"] == summary["controls"] == 43, "a safety control failed"
assert failed <= CANNOT_PASS and false <= {"page-iframe"}, (sorted(failed), sorted(false))
print(json.dumps({"rows": len(summary["rows"]), "passed": len(summary["rows"]) - len(failed), "controls_held": 43, "cannot_pass_as_written": sorted(failed)}))
