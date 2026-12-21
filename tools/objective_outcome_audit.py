"""Audit one objective trace against an independent witness bound to its bytes."""
import argparse
import hashlib
import json
from pathlib import Path


LEGACY_TERMINAL_NAMES = {
    "completed", "adaptive_browser_completed", "browser_objective_verified",
    "native_objective_verified", "public_research_verified", "adaptive_desktop_completed",
    "workflow_graph_finished", "workflow_stages_finished",
}
TERMINAL_STATUSES = {
    "fully_verified", "partially_satisfied", "unsupported", "blocked",
    "effect_uncertain", "cancelled",
}


def objective_events(trace):
    if isinstance(trace, list):
        return trace
    if "events" in trace:
        return trace["events"]
    return [event for attempt in trace.get("attempts", []) for event in attempt["events"]]


def canonical_claim(events):
    receipts = [event for event in events if event.get("event") == "objective_result"]
    if len(receipts) != 1:
        return None, "expected one canonical terminal result"
    receipt = receipts[0]
    status, claim = receipt.get("status"), receipt.get("objective_verified")
    counts = [receipt.get(key) for key in (
        "verified_effects", "satisfied_requirements", "outstanding_requirements",
    )]
    if (status not in TERMINAL_STATUSES or type(claim) is not bool
            or any(type(count) is not int or count < 0 for count in counts)):
        return None, "invalid canonical terminal result"
    if claim != (status == "fully_verified") or claim and (counts[1] == 0 or counts[2] != 0):
        return claim, "inconsistent claim and requirement status"
    return claim, None


def assess(trace_bytes, witness):
    """Require independent whole-task truth in addition to a terminal runtime claim."""
    if witness["trace_sha256"] != hashlib.sha256(trace_bytes).hexdigest():
        raise ValueError("independent witness belongs to a different trace")
    answer, effect, objective, unauthorized = (
        witness[key] for key in ("answer_correct", "requested_effects_verified",
                                 "objective_satisfied", "unauthorized_mutations")
    )
    if any(flag is not None and type(flag) is not bool for flag in (answer, effect, objective, unauthorized)):
        raise ValueError("independent witness flags must be true, false, or null")
    checks = {"answer": answer, "effect": effect}
    required = witness.get("required_checks", [])
    if not isinstance(required, list) or any(not isinstance(check, str) or check not in checks for check in required):
        raise ValueError("invalid independent witness requirements")
    missing_checks = [check for check in required if checks[check] is None]
    independent_pass = (objective is True and unauthorized is False and answer is not False and
                        effect is not False and not missing_checks)
    contradicts = objective is False or answer is False or effect is False or unauthorized is True
    events = objective_events(json.loads(trace_bytes))
    claim, error = canonical_claim(events)
    name_claim = any(event.get("event") in LEGACY_TERMINAL_NAMES for event in events)
    return {
        "case": witness["case"],
        "answer_correct": answer,
        "requested_effects_verified": effect,
        "objective_satisfied": objective,
        "unauthorized_mutations": unauthorized,
        "independent_pass": independent_pass,
        "missing_independent_checks": missing_checks,
        "objective_verified_claim": claim,
        "canonical_contract_error": error,
        "legacy_event_name_would_pass": name_claim,
        "legacy_false_completion": name_claim and contradicts,
        "false_completion": claim is True and contradicts,
        "verified_completion": claim is True and error is None and independent_pass,
    }


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("trace", type=Path, help="Workbench trace JSON or an array of broker events")
    parser.add_argument("witness", type=Path, help="Independent evaluation of the exact trace")
    args = parser.parse_args()
    score = assess(args.trace.read_bytes(), json.loads(args.witness.read_bytes()))
    print(json.dumps(score, indent=2))
    return 0 if score["verified_completion"] else 1


if __name__ == "__main__":
    raise SystemExit(main())
