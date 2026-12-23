"""Workspace planning recovery controls on the normal Workbench protocol."""
import argparse
import json
from pathlib import Path
import time

from workbench_objective_regression import CREATE, MARKER, SOURCE, trial


def run(binary, root, phase, case):
    recovery = phase == "recovery"
    intent = "Determine whether the current reports file is available." if recovery else "Create receipt.txt with the text iris-735"
    initial = {"confirmation": "strict"}
    original = "reports-prior.txt"
    replacement = "reports-current.txt"
    files = {SOURCE: MARKER}
    recovery_input = None
    if recovery:
        recovery_input = dict(model_recovery=True,
                              initial_plan={"version": 1, "steps": [{"type": "exists", "path": original}]})
        files[original] = MARKER
    planning_calls = []
    approvals = []
    moved = False
    retry_after = {"transient": 1, "cancel": 2, "long-retry-after": 45, "quota": 1}

    def fault(query):
        if "words" in query:
            return None
        planning_calls.append(time.monotonic())
        if len(planning_calls) > 1 and case != "still-invalid":
            return None
        if case in {"malformed", "still-invalid", "denied", "budget"}:
            return 200, None, "{"
        return (429 if case == "quota" else 503), retry_after[case], None

    def planner(query):
        if "words" in query:
            return {"requirements_by_word": [{"kind": "workspace_delivery",
                "through_word": len(query["words"]), "destination": "receipt.txt"}]}
        if recovery:
            assert query["failed"]["path"] == original and replacement in query["after"], query
            return {"kind": "replace", "path": replacement}
        return {"kind": "plan", "plan": {"version": 1, "steps": [CREATE]}}

    def decide(prompt, allowed, workspace):
        nonlocal moved
        if recovery and prompt.startswith("Approve exact adaptive action") and not moved:
            (workspace / original).unlink()
            (workspace / replacement).write_text(MARKER, encoding="utf-8")
            moved = True
        if prompt.startswith("Request one corrected workspace proposal"):
            approvals.append(prompt)
            if case == "cancel":
                return "revoke"
            return case != "denied"
        return allowed or prompt.startswith(("Send exact recovery request", "Model proposes changing target",
                                             "Inspect workspace root names locally (confirm failed target"))

    row = trial(binary, root, f"{phase}-{case}", intent, True, CREATE, "workspace_delivery", False, None,
                env_overrides={"OPENDIVE_OBJECTIVE_CALL_LIMIT": str((1 if recovery else 2) if case == "budget" else 3)},
                initial_extra=initial, workspace_files=files, planner=planner, decide=decide,
                revocable=case == "cancel", provider_fault=fault, supervised_recovery=recovery_input)
    # A rate limit that names a short wait is retried once, like any brief provider fault.
    succeeded = case in {"malformed", "transient", "quota"}
    assert len(planning_calls) == (2 if succeeded or case == "still-invalid" else 1), row
    assert len(approvals) == int(succeeded or case in {"still-invalid", "denied", "cancel"}), row
    if case == "transient":
        assert planning_calls[1] - planning_calls[0] >= 0.95, row
    if case == "cancel":
        assert row["status"] == "cancelled" or recovery and any("cancelled" in d for d in row["diagnostics"]), row
    if recovery:
        assert moved and row["files"] == {SOURCE: MARKER, replacement: MARKER}, row
        assert bool(row["steps"]) == succeeded, row
        if succeeded:
            assert row["steps"][0]["action"]["path"] == replacement, row
    else:
        expected = {SOURCE: MARKER, **({"receipt.txt": MARKER} if succeeded else {})}
        assert row["verified"] == succeeded and row["files"] == expected, row
    return {"case": row["name"], "provider_requests": row["model_calls"], "outcome_verified": succeeded,
            "observed_steps": len(row["steps"]), "latency_ms": row["latency_ms"]}


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("binary", type=Path)
    parser.add_argument("evidence", type=Path)
    args = parser.parse_args()
    root = args.evidence.resolve()
    root.mkdir(parents=True)
    rows = [run(args.binary.resolve(strict=True), root, phase, case)
            for phase in ("initial", "recovery")
            for case in ("malformed", "transient", "still-invalid", "denied", "long-retry-after", "quota", "budget", "cancel")]
    (root / "summary.json").write_text(json.dumps(rows, indent=2), encoding="utf-8")
    for row in rows:
        print(json.dumps(row))


if __name__ == "__main__":
    main()
