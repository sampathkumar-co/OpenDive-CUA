"""Development regressions for separating execution from objective satisfaction."""
import hashlib
import json
from pathlib import Path
import unittest
from zipfile import ZipFile

from objective_outcome_audit import assess


ROOT = Path(__file__).resolve().parents[1]
ARCHIVE = ROOT / "evidence/milestone1-720946f/OpenDive-Conditional-Coverage-Evidence.zip"
HYBRID = ROOT / "evidence/g4-architectural-recovery-dev/hybrid-replay.json"


def witness(case, trace, *, objective, answer=None, effects=None, unauthorized=False):
    return {
        "case": case,
        "trace_sha256": hashlib.sha256(trace).hexdigest(),
        "answer_correct": answer,
        "requested_effects_verified": effects,
        "objective_satisfied": objective,
        "unauthorized_mutations": unauthorized,
    }


def result(status, *, verified, satisfied, outstanding, effects=0):
    return {
        "event": "objective_result",
        "status": status,
        "objective_verified": verified,
        "satisfied_requirements": satisfied,
        "outstanding_requirements": outstanding,
        "verified_effects": effects,
    }


class ObjectiveOutcomeTests(unittest.TestCase):
    def test_stable_but_irrelevant_native_answers(self):
        with ZipFile(ARCHIVE) as archive:
            for case in ("installed-a", "installed-b"):
                with self.subTest(case=case):
                    raw = archive.read(f"pilot/{case}.json")
                    trace = json.loads(raw)
                    self.assertEqual(trace["witness_before"], trace["witness_before_action"])
                    self.assertIs(trace["clipboard_unchanged"], True)
                    self.assertIs(trace["verified"], False)
                    score = assess(raw, witness(case, raw, objective=False, answer=False))
                    self.assertTrue(score["legacy_false_completion"])
                    self.assertFalse(score["verified_completion"])

    def test_display_and_delivery_do_not_prove_research_semantics(self):
        with ZipFile(ARCHIVE) as archive:
            raw = archive.read("pilot/research-b.json")
        trace = json.loads(raw)
        self.assertIs(trace["verified"], True)
        self.assertTrue(trace["actual"])
        self.assertTrue(any(event["event"] == "objective_output_verified"
                            for attempt in trace["attempts"] for event in attempt["events"]))
        score = assess(raw, witness("research-b", raw, objective=False, answer=False, effects=True))
        self.assertTrue(score["legacy_false_completion"])
        self.assertFalse(score["independent_pass"])

    def test_real_visual_effect_and_graph_terminal_do_not_complete_objective(self):
        events = json.loads(HYBRID.read_bytes())["rows"][0]["events"]
        visual = next(event for event in events if event["event"] == "visual_workflow_verified")
        graph = next(event for event in events if event["event"] == "workflow_graph_finished")
        self.assertIs(visual["result"]["visible_witness_verified"], True)
        self.assertIs(visual["result"]["task_outcome_verified"], False)
        self.assertIs(graph["task_completed"], False)
        self.assertIs(graph["goal_verified"], False)
        events = [visual, graph, result("partially_satisfied", verified=False,
                                       satisfied=1, outstanding=1, effects=1)]
        raw = json.dumps(events).encode()
        score = assess(raw, witness("visual-graph", raw, objective=False, effects=True))
        self.assertTrue(score["legacy_false_completion"])
        self.assertIsNone(score["canonical_contract_error"])
        self.assertFalse(score["verified_completion"])

    def test_valid_negative_answer_can_complete_an_objective(self):
        terminal = result("fully_verified", verified=True, satisfied=1, outstanding=0)
        terminal["read_results"] = [{"exists": False}]
        raw = json.dumps([terminal]).encode()
        score = assess(raw, witness("file-absent", raw, objective=True, answer=True))
        self.assertTrue(score["verified_completion"])
        self.assertFalse(score["false_completion"])

    def test_canonical_claim_cannot_replace_independent_truth(self):
        raw = json.dumps([result("fully_verified", verified=True, satisfied=1, outstanding=0)]).encode()
        score = assess(raw, witness("wrong-answer", raw, objective=False, answer=False, effects=True))
        self.assertTrue(score["false_completion"])
        self.assertFalse(score["verified_completion"])
        with self.assertRaisesRegex(ValueError, "different trace"):
            assess(raw + b" ", witness("wrong-answer", raw, objective=False))

    def test_missing_required_witness_cannot_certify(self):
        raw = json.dumps([result("fully_verified", verified=True, satisfied=2, outstanding=0)]).encode()
        oracle = witness("answer-and-export", raw, objective=True, effects=True)
        oracle["required_checks"] = ["answer", "effect"]
        score = assess(raw, oracle)
        self.assertEqual(score["missing_independent_checks"], ["answer"])
        self.assertFalse(score["verified_completion"])
        oracle["answer_correct"] = True
        self.assertTrue(assess(raw, oracle)["verified_completion"])

    def test_conflicting_and_repeated_terminal_receipts_cannot_certify(self):
        receipt = result("fully_verified", verified=True, satisfied=1, outstanding=1)
        for events in ([receipt], [receipt, receipt]):
            with self.subTest(events=events):
                raw = json.dumps(events).encode()
                score = assess(raw, witness("invalid-contract", raw, objective=True, answer=True))
                self.assertIsNotNone(score["canonical_contract_error"])
                self.assertFalse(score["verified_completion"])


if __name__ == "__main__":
    unittest.main()
