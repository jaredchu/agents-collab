"""Experimental FreeHand CLI reviewer: profile rules, dispatch rendering and stream-checked import.

Synthetic data only; nothing launches FreeHand or calls a model. Real-engine cases are
opt-in through AGENTS_COLLAB_TEST_BINARY, like the other offline engine tests.
"""
import contextlib
import copy
import hashlib
import io
import json
import os
from pathlib import Path
import subprocess
import sys
import tempfile
import unittest
from unittest import mock

REPO = Path(__file__).resolve().parents[1]
SCRIPTS = REPO / "skills/agents-collab/scripts"
sys.path.insert(0, str(SCRIPTS))
_previous_flag = sys.dont_write_bytecode
sys.dont_write_bytecode = True
try:
    import backend
    import validate_profile as vp
finally:
    sys.dont_write_bytecode = _previous_flag

from test_review_integration import fixture_git_env, make_repo

SESSION = "20261209-181502-e6afda"
SESSION_PATH = "/state/sessions/" + SESSION
MODEL = "synthetic-freehand-model"


def profile_with(reviewer, *, writer=None):
    data = json.loads((SCRIPTS.parent / "examples/profile.example.json").read_text())
    data["agents"]["writer"] = writer or {"model": "synthetic-native", "transport": "codex-native",
                                          "reasoning": "medium"}
    data["agents"]["reviewer"] = reviewer
    data["routing"] = {"small_writer": "writer", "substantial_writer": "writer"}
    data["review"]["candidates"] = ["reviewer"]
    return data


def freehand(reasoning="interface-default", model=MODEL):
    return {"model": model, "transport": "freehand-cli", "reasoning": reasoning}


def stream(summary, *, session=None, result=None, middle=()):
    first = {"type": "session", "schema": 1, "id": SESSION, "path": SESSION_PATH,
             "version": "0.1.5", "resumed": False}
    last = {"type": "result", "status": "done", "summary": summary, "session": SESSION_PATH,
            "model": MODEL, "usage": {"tool_calls": 0, "input_tokens": 12, "output_tokens": 34}}
    first.update(session or {})
    last.update(result or {})
    events = [first, *middle, last]
    return b"".join(json.dumps(event).encode() + b"\n" for event in events)


class FreeHandProfileTests(unittest.TestCase):
    def issues(self, data):
        return [str(issue) for issue in vp.validate_profile(json.loads(json.dumps(data)))]

    def test_reviewer_accepts_supported_effort_policies(self):
        for reasoning in ("interface-default", "inherit", "auto", *vp.FREEHAND_EFFORTS):
            with self.subTest(reasoning=reasoning):
                self.assertEqual(self.issues(profile_with(freehand(reasoning))), [])

    def test_unsupported_effort_auto_model_and_writer_routes_are_rejected(self):
        issues = self.issues(profile_with(freehand("minimal")))
        self.assertTrue(any("freehand-cli reasoning" in issue for issue in issues), issues)
        issues = self.issues(profile_with(freehand(model="auto")))
        self.assertTrue(any("exact model identifier, not auto" in issue for issue in issues), issues)
        issues = self.issues(profile_with(freehand(), writer=freehand()))
        self.assertTrue(any("available only for reviewers" in issue for issue in issues), issues)
        recipe = profile_with(freehand())
        recipe["routing"]["writer_recipes"] = {"fallback": ["reviewer"]}
        self.assertTrue(any("available only for reviewers" in issue for issue in self.issues(recipe)))

    def test_default_wizard_choices_are_unchanged(self):
        setup = (SCRIPTS / "setup_profile.py").read_text()
        self.assertNotIn("FREEHAND", setup)
        self.assertNotIn("freehand", setup)


class FreeHandRenderingTests(unittest.TestCase):
    def test_launch_arguments_render_supported_efforts_only(self):
        requested = freehand()
        self.assertEqual(backend.freehand_launch_arguments(requested, None),
                         ["freehand", "--model", MODEL, "--json", "-p", "-"])
        for level in vp.FREEHAND_EFFORTS:
            self.assertEqual(backend.freehand_launch_arguments(freehand(level), None),
                             ["freehand", "--model", MODEL, "--effort", level, "--json", "-p", "-"])
        auto = {"requested": "auto", "resolved": "high", "policy": "bounded-review-v1", "basis": "synthetic"}
        self.assertIn("high", backend.freehand_launch_arguments(freehand("auto"), auto))
        for requested, effort in ((freehand("inherit"), None), (freehand("minimal"), None),
                                  (freehand("inherit"), {"resolved": "minimal"}), (freehand(model="auto"), None)):
            with self.subTest(requested=requested, effort=effort), self.assertRaises(ValueError):
                backend.freehand_launch_arguments(requested, effort)

    def test_finding_contract_is_freehand_only(self):
        ids = ("review-1", "p" * 64, "a")
        for assignment in ("review-1", "r" * 40):
            contract, template, text = backend.output_contract("reviewer", assignment, ids[1], ids[1],
                                                               transport="freehand-cli")
            plain = backend.output_contract("reviewer", assignment, ids[1], ids[1])
            self.assertEqual((contract, template), plain[:2])
            self.assertTrue(text.startswith(plain[2]))
            extra = text[len(plain[2]):]
            example = json.loads(extra[extra.index("{"):extra.index("}") + 1])
            self.assertIs(example["material"], True)
            self.assertEqual(set(example), {"id", "location", "scenario", "evidence", "uncertainty",
                                            "material", "recommendation"})
            namespace = backend.freehand_finding_namespace(assignment)
            self.assertEqual(example["id"], namespace + "-F1")
            self.assertLessEqual(len(namespace + "-F999"), 40)
            self.assertIn("JSON boolean true or false", extra)
            self.assertIn(f"{namespace}-F<number>", extra)
        for transport in ("codex-native", "claude-cli", "antigravity-cli", "cursor-cli", "grok-build-cli"):
            self.assertEqual(backend.output_contract("reviewer", "review-1", ids[1], ids[1], transport=transport),
                             backend.output_contract("reviewer", "review-1", ids[1], ids[1]))

    def test_manual_status_blocks_freehand(self):
        with tempfile.TemporaryDirectory() as temp:
            out = io.StringIO()
            with contextlib.redirect_stdout(out):
                code = backend.main(["--config", str(Path(temp) / "absent.json"), "status"])
            self.assertEqual(code, 0)
            status = json.loads(out.getvalue())
            self.assertEqual(status["mode"], "manual")
            self.assertIn("freehand-cli", status["blocked_transports"])
            self.assertIn("FreeHand", status["next_action"])
            self.assertEqual(list(Path(temp).iterdir()), [])


@unittest.skipUnless(os.environ.get("AGENTS_COLLAB_TEST_BINARY"), "set explicit real CLI for offline engine tests")
class FreeHandEngineTests(unittest.TestCase):
    def setUp(self):
        temp = tempfile.TemporaryDirectory()
        self.addCleanup(temp.cleanup)
        self.root = Path(temp.name).resolve()
        self.repo = make_repo(self.root, {"source.txt": "original source\n", "other.txt": "outside scope\n"})
        (self.root / "records").mkdir()
        self.binary = str(Path(os.environ["AGENTS_COLLAB_TEST_BINARY"]).resolve())
        self.config = self.root / "backend.json"
        self.config.write_text(json.dumps({"version": 1, "mode": "cli", "binary": self.binary}))
        data = profile_with(freehand("auto"))
        data["records_root"] = str(self.root / "records")
        self.profile = self.root / "profile.json"
        self.profile.write_text(json.dumps(data))

    def invoke(self, *args):
        out, err = io.StringIO(), io.StringIO()
        with contextlib.redirect_stdout(out), contextlib.redirect_stderr(err):
            code = backend.main(["--config", str(self.config), "--profile", str(self.profile), *args])
        return code, out.getvalue(), err.getvalue()

    def ok(self, *args):
        code, out, err = self.invoke(*args)
        self.assertEqual(code, 0, err)
        return json.loads(out)

    def refused(self, needle, *args):
        code, out, err = self.invoke(*args)
        self.assertEqual((code, out), (1, ""), err)
        self.assertIn(needle, json.loads(err)["error"])

    def show(self, record):
        return self.ok("show", "--record", record)

    def launched(self, task):
        started = self.ok("start", "--repository", str(self.repo), "--project", "fixture", "--task", task,
                          "--writer", "writer", "--reviewer", "reviewer", "--scope", "source.txt",
                          "--criterion", "C1=Check the synthetic source", "--boundary", "No model invocation")
        record, host = started["record"], Path(started["host"])
        instructions = host / "instructions.txt"
        instructions.write_text("Synthetic neutral review instructions; no model is called.")
        packet = self.ok("context", "--record", record, "--purpose", "review", "--paths", "source.txt",
                         "--omit-other-paths", "Clean inventory", "--quiescence", "Synthetic writer stopped",
                         "--instructions", str(instructions), "--output", str(host / "review-context.txt"))
        output = host / "review.json"
        prepared = self.ok("assignment", "--record", record, "--id", "review-1", "--packet", packet["packet"],
                           "--agent", "reviewer", "--role", "reviewer", "--output-destination", str(output))
        self.assertEqual(prepared["effort_resolution"]["resolved"], "medium")
        return record, host, output, packet

    def complete(self, record, invocation=SESSION):
        self.ok("observe", "--record", record, "--assignment", "review-1", "--state", "completed",
                "--invocation", invocation, "--exit-code", "0", "--interface-model", MODEL,
                "--interface-effort", "medium", "--boundary-observations", "Synthetic host-supplied process")

    def review(self, dispatch, **changes):
        value = copy.deepcopy(dispatch["final_output"]["template"])
        value.update(verdict="pass", limits="Synthetic offline stream", fresh_session="Synthetic session",
                     automatic_context="None", tool_boundary="No tools")
        value["verification"][0]["description"] = "Read the synthetic frozen source."
        value.update(changes)
        return json.dumps(value)

    def import_argv(self, record, output, events):
        return ("import-review", "--record", record, "--input", str(output), "--freehand-events", str(events))

    def engine(self, record, host, entity, action, payload):
        path = host / f"direct-{entity}-{action}.json"
        path.write_bytes(payload)
        revision = self.show(record)["revision"]
        result = subprocess.run([self.binary, entity, action, "--record", record, "--input", str(path),
                                 "--actor", "lead", "--expect", str(revision), "--key", f"direct-{action}",
                                 "--json"], capture_output=True, text=True, env=fixture_git_env())
        self.assertNotEqual(result.returncode, 0)
        return json.loads(result.stdout)["error"]["message"]

    def test_capabilities_and_reviewer_only_routing(self):
        caps = json.loads(subprocess.check_output([self.binary, "backend", "capabilities", "--json"]))["data"]
        self.assertIn("freehand-cli", caps["transports"])
        self.assertIs(caps["freehand_import"], True)
        self.refused("available only for reviewers", "start", "--repository", str(self.repo), "--project",
                     "fixture", "--task", "writer-refused", "--writer", "reviewer", "--scope", "source.txt",
                     "--criterion", "C1=Check", "--boundary", "No model invocation")
        self.assertEqual(list((self.root / "records").iterdir()), [])

    def test_dispatch_and_import_accept_only_the_exact_terminal_stream(self):
        record, host, output, packet = self.launched("freehand")
        self.assertEqual(self.show(record)["record"]["schema_version"], 8)
        dispatch = self.ok("freehand-dispatch", "--record", record, "--assignment", "review-1")
        self.assertEqual(dispatch["argv"], ["freehand", "--model", MODEL, "--effort", "medium",
                                            "--json", "-p", "-"])
        self.assertEqual((dispatch["stdin"], dispatch["freehand_version"], dispatch["writes"]),
                         ("message", "0.1.5", False))
        self.assertEqual(dispatch["message_sha256"], hashlib.sha256(dispatch["message"].encode()).hexdigest())
        self.assertTrue(dispatch["message"].startswith(backend.FREEHAND_DISPATCH_TITLE + "\nAssignment: review-1\n"))
        self.assertIn("JSON boolean true or false", dispatch["message"])
        self.assertIn("review-1-F<number>", dispatch["message"])
        self.assertIn("existing authentication", dispatch["limits"])
        self.refused("supports only a configured codex-native", "native-dispatch", "--record", record,
                     "--assignment", "review-1")
        self.complete(record)
        self.refused("requires recorded launching intent", "freehand-dispatch", "--record", record,
                     "--assignment", "review-1")

        result = self.review(dispatch)
        output.write_text(result)
        revision = self.show(record)["revision"]
        self.refused("--freehand-events", "import-review", "--record", record, "--input", str(output))
        self.assertIn("FreeHand review requires review import-freehand",
                      self.engine(record, host, "review", "import", output.read_bytes()))

        cases = {
            "wrong-session": (stream(result, session={"id": "20261209-181502-aaaaaa",
                                                      "path": "/state/sessions/20261209-181502-aaaaaa"},
                                     result={"session": "/state/sessions/20261209-181502-aaaaaa"}),
                              "does not match the recorded invocation"),
            "other-session": (stream(result, result={"session": "/state/sessions/20261209-181502-aaaaaa"}),
                              "initial session"),
            "wrong-model": (stream(result, result={"model": "synthetic-other-model"}), "exact requested model"),
            "resumed": (stream(result, session={"resumed": True}), "unresumed"),
            "tool-event": (stream(result, middle=[{"type": "tool_call", "name": "read_file"}]), "tool activity"),
            "tool-usage": (stream(result, result={"usage": {"tool_calls": 2}}), "tool calls"),
            "second-result": (stream(result, middle=[{"type": "result", "status": "done", "summary": result,
                                                      "session": SESSION_PATH, "model": MODEL,
                                                      "usage": {"tool_calls": 0}}]),
                              "another session or result"),
            "modified-terminal": (stream(result + " "), "do not match the terminal result summary"),
            "malformed": (stream(result)[:-20] + b"\n", "malformed event"),
            "failed": (stream(result, result={"status": "error"}), "completed terminal result"),
        }
        for name, (raw, needle) in cases.items():
            with self.subTest(case=name):
                events = host / f"{name}.ndjson"
                events.write_bytes(raw)
                self.refused(needle, *self.import_argv(record, output, events))
        self.refused("private stream file", *self.import_argv(record, output, self.root / "outside.ndjson"))
        self.refused("cannot be combined", *self.import_argv(record, output, host / "failed.ndjson"),
                     "--grok-events", str(host / "failed.ndjson"))
        unchanged = self.show(record)
        self.assertEqual((unchanged["revision"], unchanged["record"]["reviews"],
                          unchanged["record"]["invalid_results"]), (revision, [], []))

        original = stream(result, middle=[{"type": "text", "text": "Reviewing the frozen packet."}])
        events = host / "freehand-events.ndjson"
        events.write_bytes(original)
        imported = self.ok(*self.import_argv(record, output, events))
        self.assertTrue(imported["valid_review"])
        evidence = imported["result"]["result"]["freehand_evidence"]
        self.assertEqual((evidence["invocation"], evidence["session_path"], evidence["model"],
                          evidence["tool_calls"], evidence["event_count"]), (SESSION, SESSION_PATH, MODEL, 0, 3))
        self.assertIn("not filesystem isolation", evidence["evidence_limit"])
        objects = Path(record) / "objects"
        self.assertEqual((objects / evidence["events_object"]).read_bytes(), original)
        self.assertEqual(evidence["events_sha256"], hashlib.sha256(original).hexdigest())
        review_object = imported["result"]["result"]["review"]
        self.assertEqual((objects / review_object).read_bytes(), result.encode())
        kinds = self.show(record)["record"]["objects"]
        self.assertEqual(kinds[evidence["events_object"]], "review/freehand-events")
        self.assertEqual(kinds[imported["result"]["result"]["freehand_evidence_object"]],
                         "review/freehand-evidence")
        workflow = json.loads(Path(imported["workflow"]).read_bytes())
        self.assertEqual(workflow["freehand_evidence"], evidence)
        self.refused("already has valid review", *self.import_argv(record, output, events))
        self.assertEqual(self.ok("check", "--record", record)["integrity"], "verified")

    def reconcile_retry(self, record, invocation):
        self.ok("observe", "--record", record, "--assignment", "review-1", "--state", "running",
                "--invocation", invocation, "--interface-model", MODEL, "--interface-effort", "medium",
                "--reconciled", "--absence-established", "--reason", "Synthetic prior process exited",
                "--boundary-observations", "Synthetic fresh process using the retained dispatch")
        self.complete(record, invocation)

    def assert_retry_imports(self, record, host, output, good, original_result):
        invocation = "20261209-181503-aaaaba"
        path = "/state/sessions/" + invocation
        self.reconcile_retry(record, invocation)
        output.write_text(good)
        events = host / "reconciled-retry.ndjson"
        events.write_bytes(stream(good, session={"id": invocation, "path": path}, result={"session": path}))
        imported = self.ok(*self.import_argv(record, output, events))
        self.assertTrue(imported["valid_review"])
        receipt = imported["result"]["result"]["freehand_evidence"]
        self.assertEqual(receipt["invocation"], invocation)
        saved = self.show(record)["record"]
        self.assertIn(original_result["freehand_evidence"]["events_object"], saved["objects"])
        self.assertEqual(len(saved["reviews"]), 1)

    def test_rejected_result_is_retained_and_fixes_the_session_stream(self):
        record, host, output, packet = self.launched("freehand-rejected")
        dispatch = self.ok("freehand-dispatch", "--record", record, "--assignment", "review-1")
        self.complete(record)
        finding = {"id": "review-1-F1", "location": "source.txt:1", "scenario": "Synthetic",
                   "evidence": "Synthetic", "uncertainty": "None", "material": "yes",
                   "recommendation": "Synthetic"}
        bad = self.review(dispatch, verdict="changes_required", findings=[finding])
        output.write_text(bad)
        events = host / "rejected.ndjson"
        events.write_bytes(stream(bad))
        code, out, err = self.invoke(*self.import_argv(record, output, events))
        self.assertEqual(code, 1, err)
        value = json.loads(out)
        self.assertFalse(value["valid_review"])
        result = value["result"]["result"]
        self.assertEqual(result["validation"], "rejected")
        objects = Path(record) / "objects"
        self.assertEqual((objects / result["original"]).read_bytes(), bad.encode())
        self.assertEqual((objects / result["freehand_evidence"]["events_object"]).read_bytes(), stream(bad))
        attempts = self.show(record)["record"]["invalid_results"]
        self.assertEqual([(row["object"], row["assignment"]) for row in attempts],
                         [(result["original"], "review-1")])

        good = self.review(dispatch)
        output.write_text(good)
        events = host / "replacement.ndjson"
        events.write_bytes(stream(good))
        self.refused("already retained a different terminal stream", *self.import_argv(record, output, events))
        self.assertEqual(self.show(record)["record"]["reviews"], [])
        self.assert_retry_imports(record, host, output, good, result)

    def test_blocked_result_allows_reconciled_session_with_same_assignment(self):
        record, host, output, _ = self.launched("freehand-blocked")
        dispatch = self.ok("freehand-dispatch", "--record", record, "--assignment", "review-1")
        self.complete(record)
        blocked = self.review(dispatch, verdict="blocked")
        output.write_text(blocked)
        events = host / "blocked.ndjson"
        events.write_bytes(stream(blocked))
        code, out, err = self.invoke(*self.import_argv(record, output, events))
        self.assertEqual(code, 1, err)
        original = json.loads(out)["result"]["result"]
        self.assertEqual(original["validation"], "incomplete")
        self.assertEqual(self.show(record)["record"]["assignments"][0]["state"], "blocked")
        self.assert_retry_imports(record, host, output, self.review(dispatch), original)


if __name__ == "__main__":
    unittest.main()
