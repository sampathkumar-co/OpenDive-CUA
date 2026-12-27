"""Development regressions for the Workbench objective-result wire."""
import json
import os
from types import SimpleNamespace
import unittest
from unittest.mock import Mock, patch

from operator_app import Workbench


def workbench(canonical=True):
    app = Workbench.__new__(Workbench)
    app.objective_protocol = canonical
    app.objective_status = None
    app.objective_verified_at = None
    app.objective_checkpoint_saved = False
    app.final_verified = False
    app.research_paused = app.stopping = app.closing = app.ordered_review = False
    app.calls = app.tokens = app.bytes = app.checks = app.usage_reports = 0
    app.workflow = True
    app.started = 0
    app.last_verified_timing = app.instruction_started = None
    app.ordered_stopped = app.research_review = app.planning_provider_error = app.window_choices = None
    for name in ("status", "process", "stop_event", "restore_review_window", "buttons",
                 "pause_button", "run_button", "cancel_button", "meter", "show", "line", "voice"):
        setattr(app, name, Mock())
    app.retain = Mock()
    app.retain.get.return_value = False
    return app


def result(status="fully_verified", **fields):
    verified = status == "fully_verified"
    return {"event": "objective_result", "status": status, "objective_verified": verified,
            "verified_effects": 0, "satisfied_requirements": int(verified),
            "outstanding_requirements": int(not verified), **fields}


class ObjectiveResults(unittest.TestCase):
    def test_legacy_flags_distinguish_verified_actions_from_completed_goals(self):
        app = workbench(canonical=False)
        app.event({"event": "workflow_graph_finished", "goal_verified": False, "task_completed": False})
        self.assertFalse(app.final_verified)
        app.event({"event": "adaptive_desktop_completed", "verified": True, "task_outcome_verified": False})
        self.assertFalse(app.final_verified)
        app.event({"event": "completed", "verified": True})
        self.assertTrue(app.final_verified)

    def test_canonical_read_answer_includes_valid_negative_and_verification_timing(self):
        app = workbench()
        app.event({"event": "native_objective_verified", "verified": True})
        self.assertFalse(app.final_verified)
        app.started = 10
        with patch("operator_app.time.monotonic", return_value=11.5):
            app.event(result(read_results=[{"path": "missing.txt", "exists": False}]))
        self.assertTrue(app.final_verified)
        self.assertEqual(json.loads(app.show.call_args.args[0]), [{"path": "missing.txt", "exists": False}])
        app.finish(0)
        app.status.set.assert_called_with("Verification recorded")
        app.voice.progress.assert_called_once()
        self.assertEqual(app.last_verified_timing, {"submission_to_verified_ms": 1500.0})

    def test_partial_and_uncertain_results_cannot_be_overridden_by_legacy_events(self):
        for status, message in (("partially_satisfied", "Objective partially verified"),
                                ("effect_uncertain", "Effect uncertain. Review the application state.")):
            with self.subTest(status=status):
                app = workbench()
                app.event(result(status, verified_effects=1))
                app.event({"event": "completed", "verified": True})
                self.assertFalse(app.final_verified)
                app.finish(1)
                app.status.set.assert_called_with(message)
                app.voice.progress.assert_not_called()
                self.assertIsNone(app.last_verified_timing)

    def test_contradictory_or_duplicate_terminal_is_blocked(self):
        app = workbench()
        app.event(result())
        app.event(result())
        self.assertFalse(app.final_verified)
        app = workbench()
        app.event(result(objective_verified=False))
        self.assertFalse(app.final_verified)
        app.event({"event": "completed", "verified": True})
        self.assertFalse(app.final_verified)

    def test_cancel_does_not_hide_an_uncertain_dispatched_effect(self):
        app = workbench()
        app.stopping = True
        app.event(result("effect_uncertain"))
        app.finish(1)
        app.status.set.assert_called_with("Effect uncertain. Review the application state.")
        self.assertFalse(app.final_verified)
        app.voice.progress.assert_not_called()

    def test_exit_error_clears_earlier_verification(self):
        app = workbench()
        app.event(result())
        app.finish(1)
        self.assertFalse(app.final_verified)
        app.status.set.assert_called_with("Process failed")
        app.voice.progress.assert_not_called()
        self.assertIsNone(app.last_verified_timing)

    def test_checkpoint_has_a_pause_status_without_verification_timing(self):
        app = workbench()
        app.event({"event": "public_research_paused"})
        app.event(result("partially_satisfied", reason="checkpoint_saved"))
        app.finish(0)
        app.status.set.assert_called_with("Research paused before output")
        self.assertFalse(app.final_verified)
        self.assertIsNone(app.last_verified_timing)

    def test_web_page_scope_accepts_a_public_site_or_a_local_page_only(self):
        cases = (("https://example.org/form", "https://example.org", ""), ("https://example.org", "https://example.org", "/"),
                 ("http://127.0.0.1:8000/a", "http://127.0.0.1:8000", ""), ("http://example.org/", None, ""),
                 ("https://user@example.org/", None, ""), ("https://example.org:8443/", None, ""), ("https://localhost/", None, ""), ("file:///c:/a", None, ""))
        for url, origin, added in cases:
            app = workbench()
            app.process, app.root = None, Mock()
            app.objective_mode = app.cloud = SimpleNamespace(get=lambda: True)
            app.set_task_scope = Mock()
            with patch("operator_app.tk.Toplevel"), patch("operator_app.ttk") as widgets, \
                    patch("operator_app.simpledialog.askstring", side_effect=[url, None]):
                app.choose_scope()
                choose = next(call.kwargs["command"] for call in widgets.Button.call_args_list if call.kwargs["text"] == "Web page")
                choose()
            if origin is None:
                app.set_task_scope.assert_not_called()
            else:
                route, offer = app.set_task_scope.call_args.args
                self.assertEqual((route, offer["origin"], offer["url"], offer["expected_title"]), ("browser", origin, url + added, ""))

    def test_normal_tasks_and_imported_graph_enter_coordinator(self):
        app = workbench()
        app.task = SimpleNamespace(get=lambda: "Check if an approved file exists")
        app.learn = SimpleNamespace(get=lambda: False)
        app.approvals = SimpleNamespace(get=lambda: "For every step")
        app.objective_mode = SimpleNamespace(get=lambda: True)
        app.cloud = SimpleNamespace(get=lambda: True)
        app.scoped_start = Mock()
        app.auto_discovery = SimpleNamespace(get=lambda: False)
        for scope, mode in ((None, "task"), ({"browser": {"origin": "http://localhost:8000"}}, "goal")):
            app.route_offer = scope
            app.run_task()
            self.assertEqual(app.scoped_start.call_args.args[0], ["adaptive", "--operator-objective"])
            self.assertEqual(app.scoped_start.call_args.kwargs["initial"]["mode"], mode)
            self.assertEqual(app.scoped_start.call_args.kwargs["initial"]["confirmation"],"strict")
        app.approvals=SimpleNamespace(get=lambda:"Once for each plan")
        for scope,policy in ((None,"objective_plan"),({"desktop":{"label":"Owned app"},"desktop_source":{"label":"Other"}},"strict"),
                             ({"browser":{"origin":"http://localhost:8000"}},"objective_plan"),
                             ({"desktop":{"label":"Owned app"}},"objective_plan"),
                             ({"filesystem":{"label":"Files"},"browser":{"origin":"http://localhost:8000"}},"objective_plan")):
            app.route_offer=scope
            app.run_task()
            self.assertEqual(app.scoped_start.call_args.kwargs["initial"]["confirmation"],policy)
        app.approvals=SimpleNamespace(get=lambda:"Only when it matters")
        for scope,policy in ((None,"objective"),({"browser":{"origin":"https://example.org"}},"objective"),
                             ({"public_research":{"urls":[]}},"strict")):
            app.route_offer=scope
            app.run_task()
            self.assertEqual(app.scoped_start.call_args.kwargs["initial"]["confirmation"],policy)
        app.route_offer={"browser":{"origin":"http://localhost:8000"}}
        app.cloud = SimpleNamespace(get=lambda: False)
        app.run_task()
        self.assertEqual(app.scoped_start.call_args.kwargs["initial"]["mode"], "route")
        app.route_offer = None
        app.cloud = SimpleNamespace(get=lambda: True)
        app.auto_discovery = SimpleNamespace(get=lambda: True)
        app.run_task()
        self.assertEqual(app.scoped_start.call_args.kwargs["initial"]["mode"], "discover")
        app.root = Mock()
        with patch("operator_app.filedialog.askopenfilename", return_value="owned-workflow.json"):
            app.pick_graph()
        app.scoped_start.assert_called_with(["adaptive", "--operator-workflow"],
                                            tail=["owned-workflow.json"], workflow=True)


    def test_workspace_files_join_an_app_scope_but_never_a_window_source(self):
        app = workbench()
        app.target = Mock()
        app.objective_mode = app.cloud = SimpleNamespace(get=lambda: True)
        app.route_offer = {"desktop": {"label": "Desk"}, "desktop_source": {"label": "Source"}}
        app.set_task_scope("filesystem", {"label": "Selected workspace"})
        self.assertEqual(set(app.route_offer), {"desktop", "filesystem"})
        app.set_task_scope("browser", {"label": "Page"})
        self.assertEqual(set(app.route_offer), {"desktop", "filesystem", "browser"})
        app.set_task_scope("desktop_source", {"label": "Source"})
        self.assertEqual(set(app.route_offer), {"desktop", "desktop_source"})


class LiveObjectiveResult(unittest.TestCase):
    @unittest.skipUnless(os.environ.get("OPENDIVE_OBJECTIVE_TEST_EXE"),
                         "set OPENDIVE_OBJECTIVE_TEST_EXE to the Windows coordinator build")
    def test_missing_file_is_a_verified_negative_in_the_workbench(self):
        import csv
        from pathlib import Path
        import subprocess
        from tempfile import TemporaryDirectory
        import tkinter as tk

        from test_operator_app import approve_all, wait

        binary = Path(os.environ["OPENDIVE_OBJECTIVE_TEST_EXE"]).resolve(strict=True)
        with TemporaryDirectory(prefix="opendive-negative-answer-") as directory:
            base = Path(directory)
            workspace = base / "workspace"
            workspace.mkdir()
            sid = next(csv.reader(subprocess.check_output(
                ["whoami.exe", "/user", "/fo", "csv", "/nh"], text=True).splitlines()))[1].strip()
            self.assertRegex(sid, r"^S-1-(?:\d+-)*\d+$")
            subprocess.run(["icacls.exe", str(base), "/grant", f"*{sid}:RX"],
                           check=True, capture_output=True)
            subprocess.run(["icacls.exe", str(workspace), "/grant", f"*{sid}:(OI)(CI)RX", "/T"],
                           check=True, capture_output=True)
            root = tk.Tk()
            root.withdraw()
            app = Workbench(root, binary, base / "app-data")
            try:
                app.workspace.set(str(workspace))
                app.cloud.set(False)
                app.task.set("Check if absent.txt exists")
                app.run_button.invoke()
                approve_all(app)
                self.assertTrue(app.final_verified)
                self.assertEqual(app.status.get(), "Verification recorded")
                results = json.loads(app.review.get("1.0", "end"))
                self.assertEqual(results, [{"action": {"type": "exists", "path": "absent.txt"},
                                            "result": {"exists": False}}])
                self.assertFalse((workspace / "absent.txt").exists())
                self.assertEqual(app.calls, 0)
            finally:
                if app.process:
                    app.cancel(True)
                    wait(root, lambda: app.process is None)
                root.destroy()


if __name__ == "__main__":
    unittest.main()
