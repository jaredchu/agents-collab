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
import sqlite3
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

    def test_unsupported_effort_and_auto_model_are_rejected(self):
        issues = self.issues(profile_with(freehand("minimal")))
        self.assertTrue(any("freehand-cli reasoning" in issue for issue in issues), issues)
        issues = self.issues(profile_with(freehand(model="auto")))
        self.assertTrue(any("exact model identifier, not auto" in issue for issue in issues), issues)

    def test_writer_routes_and_recipes_accept_freehand_only(self):
        native = {"model": "synthetic-native", "transport": "codex-native", "reasoning": "medium"}
        self.assertEqual(self.issues(profile_with(native, writer=freehand())), [])
        recipe = profile_with(freehand())
        recipe["routing"]["writer_recipes"] = {"fallback": ["reviewer", "writer"]}
        self.assertEqual(self.issues(recipe), [])
        grok = {"model": "synthetic-grok", "transport": "grok-build-cli", "reasoning": "high"}
        issues = self.issues(profile_with(native, writer=grok))
        self.assertTrue(any("available only for reviewers" in issue for issue in issues), issues)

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
        for transport in ("codex-native", "claude-cli", "antigravity-cli", "grok-build-cli"):
            self.assertEqual(backend.output_contract("reviewer", "review-1", ids[1], ids[1], transport=transport),
                             backend.output_contract("reviewer", "review-1", ids[1], ids[1]))

    def test_freehand_short_reference_preserves_the_top_level_identity(self):
        artifact = "a" * 64
        args = ("reviewer", "review-1", "p" * 64, artifact)
        _, legacy, _ = backend.output_contract(*args, transport="freehand-cli")
        _, template, text = backend.output_contract(
            *args, transport="freehand-cli", artifact_reference=True)
        self.assertEqual(legacy["verification"][0]["object"], artifact)
        self.assertEqual(template["artifact"], artifact)
        self.assertEqual(template["verification"][0]["object"], "reviewed-artifact")
        self.assertIn('literal string "reviewed-artifact"', text)

    def test_freehand_packet_reference_only_changes_the_packet_template_value(self):
        packet, artifact = "0123456789abcdef" * 4, "a" * 64
        args = ("reviewer", "review-1", packet, artifact)
        _, legacy, _ = backend.output_contract(*args, transport="freehand-cli")
        _, template, text = backend.output_contract(*args, transport="freehand-cli", packet_reference=True)
        self.assertEqual(legacy["packet"], packet)
        self.assertEqual(template, dict(legacy, packet="packet-0123456789abcdef"))
        self.assertIn("short packet reference from the JSON template", text)

    def test_writer_contract_requires_exact_identity_lines_and_scope(self):
        packet, artifact = "p" * 64, "a" * 64
        text = backend.freehand_writer_contract("write-1", packet, artifact, ["src/a.py", "tests"])
        self.assertIn(f"\nAssignment: write-1\nPacket-SHA256: {packet}\nArtifact-SHA256: {artifact}\n", text)
        self.assertIn("plain terminal text", text)
        self.assertIn("src/a.py, tests. Leave every other file unchanged", text)
        self.assertIn("never as passing", text)

    def test_manual_status_blocks_freehand(self):
        with tempfile.TemporaryDirectory() as temp:
            root = Path(temp).resolve()
            out = io.StringIO()
            with contextlib.redirect_stdout(out):
                code = backend.main(["--config", str(root / "absent.json"), "status"])
            self.assertEqual(code, 0)
            status = json.loads(out.getvalue())
            self.assertEqual(status["mode"], "manual")
            self.assertIn("freehand-cli", status["blocked_transports"])
            self.assertIn("FreeHand", status["next_action"])
            self.assertEqual(list(root.iterdir()), [])


FAKE_CLI = """#!/bin/sh
echo "$*" >> '{log}'
if [ "$1 $2" = "backend capabilities" ]; then
  echo '{capabilities}'; exit 0
fi
echo '{{"schema_version":1,"ok":true,"data":{{"revision":0,"result":{{}}}}}}'
"""


class FreeHandWriterCapabilityTests(unittest.TestCase):
    """A backend must accept all writer routes in the frozen profile."""

    def setUp(self):
        temp = tempfile.TemporaryDirectory()
        self.addCleanup(temp.cleanup)
        self.root = Path(temp.name).resolve()
        self.repo = make_repo(self.root, {"source.txt": "original source\n"})
        (self.root / "records").mkdir()
        self.log = self.root / "calls.log"
        self.binary = self.root / "fake-cli"
        self.config = self.root / "backend.json"
        self.config.write_text(json.dumps({"version": 1, "mode": "cli", "binary": str(self.binary)}))
        data = profile_with({"model": "synthetic-native", "transport": "codex-native", "reasoning": "medium"},
                            writer=freehand("medium"))
        data["agents"]["backup"] = {"model": "synthetic-native", "transport": "claude-cli", "reasoning": "high"}
        data["routing"]["writer_recipes"] = {"chain": ["writer", "backup"]}
        data["records_root"] = str(self.root / "records")
        self.profile = self.root / "profile.json"
        self.profile.write_text(json.dumps(data))

    def start(self, task, freehand_writer, *writer, reviewer="reviewer"):
        data = {"capabilities": 1, "version": "0.0.0", "writes": False, "writer_recipes": True,
                "transports": ["host", "codex-native", "claude-cli", "freehand-cli"]}
        if freehand_writer:
            data["freehand_writer"] = True
        response = json.dumps({"schema_version": 1, "ok": True, "data": data})
        self.binary.write_text(FAKE_CLI.format(log=self.log, capabilities=response))
        self.binary.chmod(0o755)
        self.log.write_text("")
        out, err = io.StringIO(), io.StringIO()
        with contextlib.redirect_stdout(out), contextlib.redirect_stderr(err):
            code = backend.main(["--config", str(self.config), "--profile", str(self.profile), "start",
                                 "--repository", str(self.repo), "--project", "fixture", "--task", task,
                                 *writer, "--reviewer", reviewer, "--scope", "source.txt",
                                 "--criterion", "C1=Check", "--boundary", "Offline"])
        return code, err.getvalue(), self.log.read_text()

    def test_start_checks_the_entire_frozen_profile_before_creating_traces(self):
        for name, writer in (("direct", ("--writer", "writer")), ("recipe", ("--writer-recipe", "chain"))):
            with self.subTest(route=name):
                code, err, calls = self.start(name, False, *writer)
                self.assertEqual(code, 1)
                self.assertIn("FreeHand writer support", err)
                self.assertNotIn("task create", calls)
                self.assertEqual(list((self.root / "records").iterdir()), [])
        code, err, calls = self.start("skipped", False, "--writer-recipe", "chain",
                                      "--writer-unavailable", "writer=Synthetic preflight")
        self.assertEqual(code, 1)
        self.assertIn("FreeHand writer support", err)
        self.assertNotIn("task create", calls)
        saved = json.loads(self.profile.read_text())
        saved["routing"].update(small_writer="backup", substantial_writer="backup")
        self.profile.write_text(json.dumps(saved))
        code, err, calls = self.start("unused-recipe", False, "--writer", "backup")
        self.assertEqual(code, 1)
        self.assertIn("FreeHand writer support", err)
        self.assertNotIn("task create", calls)
        self.assertEqual(list((self.root / "records").iterdir()), [])
        code, err, calls = self.start("supported", True, "--writer", "writer")
        self.assertEqual(code, 0, err)
        self.assertIn("task create", calls)
        code, err, calls = self.start("recipe-effort", True, "--writer-recipe", "chain",
                                      "--writer-effort", "minimal")
        self.assertEqual(code, 1)
        self.assertIn("writer recipe effort must be one of", err)
        self.assertNotIn("task create", calls)

    def test_fixed_freehand_reviewer_does_not_limit_native_recipe_effort(self):
        saved = json.loads(self.profile.read_text())
        saved["agents"]["backup"]["transport"] = "codex-native"
        saved["routing"]["writer_recipes"]["mixed"] = ["backup", "writer"]
        self.profile.write_text(json.dumps(saved))
        fixed = ("--writer-recipe", "mixed", "--writer-effort", "minimal")
        # The later FreeHand member is the fixed reviewer, which fallback skips,
        # so only the native candidate can write and minimal effort is accepted.
        code, err, calls = self.start("fixed-reviewer", True, *fixed, reviewer="writer")
        self.assertEqual(code, 0, err)
        self.assertIn("task create", calls)
        # The saved profile still names FreeHand writer routes, so capability
        # negotiation is unchanged.
        code, err, calls = self.start("fixed-reviewer-old", False, *fixed, reviewer="writer")
        self.assertEqual(code, 1)
        self.assertIn("FreeHand writer support", err)
        self.assertNotIn("task create", calls)
        # Positive control: a reachable FreeHand candidate still restricts effort.
        code, err, calls = self.start("reachable", True, *fixed)
        self.assertEqual(code, 1)
        self.assertIn("writer recipe effort must be one of", err)
        self.assertNotIn("task create", calls)


class FreeHandEngineCase(unittest.TestCase):
    """Shared real-engine fixture; defines no tests itself."""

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

    def engine(self, record, host, entity, action, payload, *, succeeds=False, expect=None):
        path = host / f"direct-{entity}-{action}.json"
        path.write_bytes(payload)
        revision = self.show(record)["revision"] if expect is None else expect
        result = subprocess.run([self.binary, entity, action, "--record", record, "--input", str(path),
                                 "--actor", "lead", "--expect", str(revision), "--key", f"direct-{action}",
                                 "--json"], capture_output=True, text=True, env=fixture_git_env())
        if succeeds:
            self.assertEqual(result.returncode, 0, result.stdout + result.stderr)
            return json.loads(result.stdout)["data"]
        self.assertNotEqual(result.returncode, 0)
        return json.loads(result.stdout)["error"]["message"]


@unittest.skipUnless(os.environ.get("AGENTS_COLLAB_TEST_BINARY"), "set explicit real CLI for offline engine tests")
class FreeHandEngineTests(FreeHandEngineCase):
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

    def test_capabilities_and_distinct_routing(self):
        caps = json.loads(subprocess.check_output([self.binary, "backend", "capabilities", "--json"]))["data"]
        self.assertIn("freehand-cli", caps["transports"])
        self.assertIs(caps["freehand_import"], True)
        self.assertIs(caps["freehand_writer"], True)
        self.assertIs(caps["freehand_artifact_reference"], True)
        self.assertIs(caps["freehand_packet_reference"], True)
        self.refused("distinct saved non-host agent", "start", "--repository", str(self.repo), "--project",
                     "fixture", "--task", "writer-refused", "--writer", "reviewer", "--reviewer", "reviewer",
                     "--scope", "source.txt", "--criterion", "C1=Check", "--boundary", "No model invocation")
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
        # The current CLI agrees on finding identity: local IDs and prior_refs, no namespaced IDs.
        self.assertIn("F1, F2, ... with no assignment prefix", dispatch["message"])
        self.assertNotIn("review-1-F<number>", dispatch["message"])
        self.assertEqual((dispatch["final_output"]["template"]["schema_version"],
                          dispatch["final_output"]["template"]["prior_refs"]), (2, []))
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
        self.assertEqual(json.loads(result)["packet"], "packet-" + dispatch["packet"][:16])
        self.assertEqual(json.loads(result)["verification"][0]["object"], "reviewed-artifact")
        saved = self.show(record)["record"]
        self.assertEqual(saved["reviews"][0]["spec"]["packet"], dispatch["packet"])
        self.assertEqual(saved["reviews"][0]["spec"]["verification"][0]["object"], packet["artifact"])
        kinds = saved["objects"]
        self.assertEqual(kinds[evidence["events_object"]], "review/freehand-events")
        evidence_object = imported["result"]["result"]["freehand_evidence_object"]
        self.assertEqual(kinds[evidence_object], "review/freehand-evidence")
        # Replay requires these exact bytes, the engine's compact key-sorted encoding of the inline
        # evidence; equal JSON in another encoding would not verify.
        self.assertEqual((objects / evidence_object).read_bytes(),
                         json.dumps(evidence, sort_keys=True, separators=(",", ":"),
                                    ensure_ascii=False).encode())
        workflow = json.loads(Path(imported["workflow"]).read_bytes())
        self.assertEqual(workflow["freehand_evidence"], evidence)
        self.refused("already has valid review", *self.import_argv(record, output, events))
        self.assertEqual(self.ok("check", "--record", record)["integrity"], "verified")

    def test_malformed_literal_is_rejected_even_with_a_short_reference(self):
        record, host, output, packet = self.launched("bad-artifact-reference")
        dispatch = self.ok("freehand-dispatch", "--record", record, "--assignment", "review-1")
        self.complete(record)
        terminal = json.loads(self.review(dispatch))
        artifact = packet["artifact"]
        malformed = artifact[:40] + artifact[26:40] + artifact[40:]
        terminal["verification"].append({
            "category": "verified_observation", "description": "Malformed literal citation.",
            "object": malformed,
        })
        raw = json.dumps(terminal)
        output.write_text(raw)
        events = host / "freehand-events.ndjson"
        events.write_bytes(stream(raw))
        code, out, err = self.invoke(*self.import_argv(record, output, events))
        self.assertEqual(code, 1, err)
        rejected = json.loads(out)["result"]["result"]
        self.assertEqual((rejected["validation"], rejected["reason"]),
                         ("rejected", "evidence object not frozen"))
        self.assertEqual((Path(record) / "objects" / rejected["original"]).read_bytes(), raw.encode())
        self.assertEqual(self.ok("check", "--record", record)["integrity"], "verified")

    def test_packet_reference_must_match_the_registered_output(self):
        record, host, output, _ = self.launched("wrong-packet-reference")
        dispatch = self.ok("freehand-dispatch", "--record", record, "--assignment", "review-1")
        self.complete(record)
        expected = dispatch["final_output"]["template"]["packet"]
        wrong = expected[:-1] + ("0" if expected[-1] != "0" else "1")
        raw = self.review(dispatch, packet=wrong)
        output.write_text(raw)
        events = host / "freehand-events.ndjson"
        events.write_bytes(stream(raw))
        code, out, err = self.invoke(*self.import_argv(record, output, events))
        self.assertEqual(code, 1, err)
        result = json.loads(out)["result"]["result"]
        self.assertEqual(result["reason"], "review packet mismatch")
        self.assertEqual((Path(record) / "objects" / result["original"]).read_bytes(), raw.encode())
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

    def test_finding_material_requires_an_explicit_boolean_and_replays(self):
        cases = (
            ("missing", {}, "missing field `material`"),
            ("null", {"material": None}, "expected a boolean"),
            ("string", {"material": "true"}, "expected a boolean"),
            ("number", {"material": 1}, "expected a boolean"),
            ("true", {"material": True}, None),
            ("false", {"material": False}, None),
        )
        for name, fields, reason in cases:
            with self.subTest(material=name):
                record, host, output, _ = self.launched("material-" + name)
                dispatch = self.ok("freehand-dispatch", "--record", record, "--assignment", "review-1")
                self.complete(record)
                finding = {"id": "F1", "location": "source.txt:1", "scenario": "Synthetic",
                           "evidence": "Synthetic", "uncertainty": "None", "recommendation": "Synthetic",
                           **fields}
                verdict = "pass" if fields.get("material") is False else "changes_required"
                raw = self.review(dispatch, verdict=verdict, findings=[finding])
                output.write_bytes(raw.encode())
                events = host / "review.ndjson"
                events.write_bytes(stream(raw))
                code, out, err = self.invoke(*self.import_argv(record, output, events))
                self.assertEqual(code, 0 if reason is None else 1, err)
                value = json.loads(out)
                self.assertIs(value["valid_review"], reason is None)
                result = value["result"]["result"]
                saved = self.show(record)["record"]
                if reason is None:
                    self.assertIs(saved["findings"][0]["spec"]["material"], fields["material"])
                    terminal = result["review"]
                else:
                    self.assertEqual(result["validation"], "rejected")
                    self.assertIn(reason, result["reason"])
                    self.assertEqual(saved["reviews"], [])
                    self.assertEqual(saved["findings"], [])
                    terminal = result["original"]
                objects = Path(record) / "objects"
                self.assertEqual((objects / terminal).read_bytes(), raw.encode())
                self.assertEqual((objects / result["freehand_evidence"]["events_object"]).read_bytes(), stream(raw))
                self.assertEqual(self.ok("check", "--record", record)["integrity"], "verified")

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

    def assert_review_without_verification_is_rejected(self, verdict):
        """Workflow control with normal commands only; the record verifies after each outcome."""
        record, host, output, _ = self.launched("freehand-structure-" + verdict)
        dispatch = self.ok("freehand-dispatch", "--record", record, "--assignment", "review-1")
        self.complete(record)
        # Live validation requires verification evidence before it accepts or blocks a review,
        # so the result is rejected: no review is added and the reviewer stays completed.
        bare = self.review(dispatch, verdict=verdict, verification=[])
        output.write_text(bare)
        events = host / "bare.ndjson"
        events.write_bytes(stream(bare))
        code, out, err = self.invoke(*self.import_argv(record, output, events))
        self.assertEqual(code, 1, err)
        result = json.loads(out)["result"]["result"]
        self.assertEqual(result["validation"], "rejected")
        self.assertIn("verification evidence required", result["reason"])
        saved = self.show(record)["record"]
        self.assertEqual((saved["assignments"][0]["state"], saved["reviews"]), ("completed", []))
        self.assertEqual(self.ok("check", "--record", record)["integrity"], "verified")
        # Control: a reconciled retry whose review carries verification evidence is accepted.
        self.assert_retry_imports(record, host, output, self.review(dispatch), result)
        self.assertEqual(self.ok("check", "--record", record)["integrity"], "verified")

    def test_passing_review_without_verification_is_rejected_and_verifies(self):
        self.assert_review_without_verification_is_rejected("pass")

    def test_blocked_review_without_verification_is_rejected_and_verifies(self):
        self.assert_review_without_verification_is_rejected("blocked")

    def test_repeated_stream_stays_importable_and_the_committed_evidence_fixes_it(self):
        """Workflow control with normal commands only; the record verifies after each outcome."""
        record, host, output, _ = self.launched("freehand-stream-continuity")
        dispatch = self.ok("freehand-dispatch", "--record", record, "--assignment", "review-1")
        self.complete(record)

        def verified():
            self.assertEqual(self.ok("check", "--record", record)["integrity"], "verified")

        # A passing verdict cannot carry a material finding, so the review is rejected. Its
        # transport verified, and the committed result names the stream evidence.
        finding = {"id": "review-1-F1", "location": "source.txt:1", "scenario": "Synthetic",
                   "evidence": "Synthetic", "uncertainty": "None", "material": True,
                   "recommendation": "Synthetic"}
        conflicting = self.review(dispatch, findings=[finding])
        output.write_text(conflicting)
        events = host / "conflicting.ndjson"
        events.write_bytes(stream(conflicting))
        digest = hashlib.sha256(stream(conflicting)).hexdigest()
        # A genuine repeat of the same result and stream is recorded again and verifies.
        for attempt in ("first", "repeat"):
            with self.subTest(attempt=attempt):
                code, out, err = self.invoke(*self.import_argv(record, output, events))
                self.assertEqual(code, 1, err)
                result = json.loads(out)["result"]["result"]
                self.assertEqual(result["validation"], "rejected")
                self.assertIn("pass conflicts with material findings", result["reason"])
                evidence = result["freehand_evidence"]
                self.assertEqual((evidence["assignment"], evidence["invocation"], evidence["events_sha256"]),
                                 ("review-1", SESSION, digest))
                self.assertIn(result["freehand_evidence_object"], self.show(record)["record"]["objects"])
                verified()
        self.assertEqual(self.show(record)["record"]["reviews"], [])

        # A different stream for the same assignment and invocation is refused before
        # anything commits, and the record still verifies.
        good = self.review(dispatch)
        output.write_text(good)
        replacement = host / "replacement.ndjson"
        replacement.write_bytes(stream(good))
        revision = self.show(record)["revision"]
        self.refused("already retained a different terminal stream",
                     *self.import_argv(record, output, replacement))
        self.assertEqual(self.show(record)["revision"], revision)
        verified()

        # The supported retry: a reconciled new session imports its own stream.
        self.assert_retry_imports(record, host, output, good, result)
        verified()

    def test_stream_first_retained_under_another_kind_binds_each_later_disposition(self):
        """Workflow control with normal commands only; the record verifies after each outcome."""
        record, host, output, _ = self.launched("freehand-stream-kind")
        dispatch = self.ok("freehand-dispatch", "--record", record, "--assignment", "review-1")
        self.complete(record)

        def verified():
            self.assertEqual(self.ok("check", "--record", record)["integrity"], "verified")

        def kind(object_id):
            return self.show(record)["record"]["objects"][object_id]

        blocked = self.review(dispatch, verdict="blocked")
        raw = stream(blocked)
        digest = hashlib.sha256(raw).hexdigest()
        # A mistaken plain import of the stream file retains its bytes as a rejected original,
        # and the registry keeps that first kind for the digest.
        mistaken = self.engine(record, host, "review", "import", raw, succeeds=True)["result"]
        self.assertEqual((mistaken["validation"], mistaken["original"]), ("rejected", digest))
        self.assertEqual(kind(digest), "review/raw-original")
        verified()

        # The incomplete FreeHand import names that same object as its stream: the evidence
        # is bound through the committed result, the object ID and the digest, not the kind.
        output.write_text(blocked)
        events = host / "blocked.ndjson"
        events.write_bytes(raw)
        code, out, err = self.invoke(*self.import_argv(record, output, events))
        self.assertEqual(code, 1, err)
        original = json.loads(out)["result"]["result"]
        self.assertEqual(original["validation"], "incomplete")
        evidence = original["freehand_evidence"]
        self.assertEqual((evidence["assignment"], evidence["invocation"], evidence["events_object"],
                          evidence["events_sha256"]), ("review-1", SESSION, digest, digest))
        self.assertEqual(kind(digest), "review/raw-original")
        self.assertEqual(kind(original["freehand_evidence_object"]), "review/freehand-evidence")
        self.assertEqual(self.show(record)["record"]["assignments"][0]["state"], "blocked")
        verified()

        # The reconciled retry is accepted with its own session and stream, and the earlier
        # incomplete import still replays beside it.
        self.assert_retry_imports(record, host, output, self.review(dispatch), original)
        verified()

    def test_accepted_disposition_cannot_retain_a_blocked_freehand_original(self):
        record, host, output, _ = self.launched("freehand-blocked-accepted")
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
        self.assertEqual(self.ok("check", "--record", record)["integrity"], "verified")
        error = "verdict"
        # Stored history only: the committed import result classifies the retained blocked
        # original as accepted, and the cached reviewer and review list agree with it. Live
        # import records a blocked verdict as incomplete, so no command commits this shape.
        with contextlib.closing(sqlite3.connect(Path(record) / "state.sqlite3")) as db:
            body = db.execute("SELECT body FROM state WHERE singleton=1").fetchone()[0]
            state = json.loads(body)
            key = next(e for e in state["events"] if e["command"] == "review import-freehand")["operation"]
            response = db.execute("SELECT response FROM operations WHERE key=?", (key,)).fetchone()[0]
            accepted = json.loads(response)
            result = accepted["result"]
            del result["reason"]
            result.update(validation="valid_structure_only", review=result.pop("original"),
                          truth_and_authority="not_attested")
            state["assignments"][0]["state"] = "completed"
            state["invalid_results"] = []
            state["reviews"] = [{"id": original["original"], "at": state["created_at"], "actor": "lead",
                                 "spec": json.loads(blocked)}]
            db.execute("UPDATE state SET body=? WHERE singleton=1", (json.dumps(state),))
            db.execute("UPDATE operations SET response=? WHERE key=?", (json.dumps(accepted), key))
            db.commit()
            self.refused(error, "check", "--record", record)
            self.assertIn(error, self.engine(record, host, "task", "reconcile",
                                             b'{"reason":"Synthetic reconciliation"}'))
            db.execute("UPDATE state SET body=? WHERE singleton=1", (body,))
            db.execute("UPDATE operations SET response=? WHERE key=?", (response, key))
            db.commit()
        # Controls: the incomplete import verifies again and permits a reconciled retry,
        # whose passing review is accepted.
        self.assertEqual(self.ok("check", "--record", record)["integrity"], "verified")
        self.assert_retry_imports(record, host, output, self.review(dispatch), original)
        self.assertEqual(self.ok("check", "--record", record)["integrity"], "verified")


@unittest.skipUnless(os.environ.get("AGENTS_COLLAB_TEST_BINARY"), "set explicit real CLI for offline engine tests")
class FreeHandWriterEngineTests(FreeHandEngineCase):
    """Writer routing and atomic stream-checked completion."""

    def setUp(self):
        super().setUp()
        data = profile_with({"model": "synthetic-native", "transport": "codex-native", "reasoning": "medium"},
                            writer=freehand("auto"))
        data["agents"]["backup"] = {"model": "synthetic-native", "transport": "claude-cli", "reasoning": "high"}
        data["routing"]["writer_recipes"] = {"chain": ["writer", "backup"]}
        data["records_root"] = str(self.root / "records")
        self.profile.write_text(json.dumps(data))

    def start_writer(self, task, *writer):
        started = self.ok("start", "--repository", str(self.repo), "--project", "fixture", "--task", task,
                          *(writer or ("--writer", "writer")), "--reviewer", "reviewer", "--scope", "source.txt",
                          "--criterion", "C1=Change the synthetic source", "--boundary", "No model invocation")
        return started["record"], Path(started["host"])

    def test_record_fence_follows_reachable_freehand_writers(self):
        record, _ = self.start_writer("fence-recipe", "--writer-recipe", "chain")
        self.assertEqual(self.show(record)["record"]["schema_version"], 9)
        reviewer_only = os.environ.get("AGENTS_COLLAB_FREEHAND_REVIEWER_ONLY_BINARY")
        if reviewer_only:
            old = subprocess.run([reviewer_only, "task", "show", "--json", "--record", record],
                                 capture_output=True, text=True)
            self.assertNotEqual(old.returncode, 0)
            self.assertIn("unsupported schema", json.loads(old.stdout)["error"]["message"])
        record, _ = self.start_writer("fence-skipped", "--writer-recipe", "chain",
                                      "--writer-unavailable", "writer=Synthetic preflight")
        self.assertEqual(self.show(record)["record"]["schema_version"], 1)
        self.assertEqual(self.ok("check", "--record", record)["integrity"], "verified")

    # The default suite covers this refusal in FreeHandWriterCapabilityTests.
    if os.environ.get("AGENTS_COLLAB_FREEHAND_REVIEWER_ONLY_BINARY"):
        def test_real_reviewer_only_backend_refuses_skipped_writer_before_traces(self):
            reviewer_only = Path(os.environ["AGENTS_COLLAB_FREEHAND_REVIEWER_ONLY_BINARY"]).resolve()
            self.config.write_text(json.dumps({"version": 1, "mode": "cli", "binary": str(reviewer_only)}))
            self.refused("FreeHand writer support", "start", "--repository", str(self.repo),
                         "--project", "fixture", "--task", "old-backend", "--writer-recipe", "chain",
                         "--writer-unavailable", "writer=Synthetic preflight",
                         "--reviewer", "reviewer", "--scope", "source.txt",
                         "--criterion", "C1=Check", "--boundary", "Offline")
            self.assertEqual(list((self.root / "records").iterdir()), [])

    def receipt(self, **changes):
        value = {"schema_version": 1, "assignment": "write-1", "state": "completed", "invocation": SESSION,
                 "process_start": None, "interface_model": MODEL, "interface_effort": "medium",
                 "observed_model": None, "observed_effort": None,
                 "boundary_observations": "Synthetic host-supplied process", "exit_code": 0,
                 "reason": "Synthetic completion", "reconciled": False, "absence_established": False}
        value.update(changes)
        return value

    def complete_argv(self, record, events, *extra, assignment="write-1", invocation=SESSION):
        return ("observe", "--record", record, "--assignment", assignment, "--state", "completed",
                "--invocation", invocation, "--exit-code", "0", "--interface-model", MODEL,
                "--interface-effort", "medium", "--boundary-observations", "Synthetic host-supplied process",
                *(("--freehand-events", str(events)) if events else ()), *extra)

    def test_writer_dispatch_and_completion_accept_only_the_exact_terminal_stream(self):
        record, host = self.start_writer("freehand-writer")
        self.assertEqual(self.show(record)["record"]["schema_version"], 9)
        instructions = host / "instructions.txt"
        instructions.write_text("Synthetic writer instructions; no model is called.")
        packet = self.ok("context", "--record", record, "--purpose", "writer_context", "--paths", "source.txt",
                         "--omit-other-paths", "Clean inventory", "--quiescence", "Synthetic lead stopped",
                         "--instructions", str(instructions), "--output", str(host / "writer-context.txt"))
        output = host / "writer-report.txt"
        prepared = self.ok("assignment", "--record", record, "--id", "write-1", "--packet", packet["packet"],
                           "--agent", "writer", "--role", "writer", "--output-destination", str(output))
        self.assertEqual(prepared["effort_resolution"]["resolved"], "medium")
        dispatch = self.ok("freehand-dispatch", "--record", record, "--assignment", "write-1")
        self.assertEqual((dispatch["role"], dispatch["argv"]),
                         ("writer", ["freehand", "--model", MODEL, "--effort", "medium", "--json", "-p", "-"]))
        header = (f"Assignment: write-1\nPacket-SHA256: {dispatch['packet']}\n"
                  f"Artifact-SHA256: {dispatch['artifact']}\n")
        self.assertIn("\n" + header, dispatch["message"])
        self.assertIn("source.txt. Leave every other file unchanged", dispatch["message"])
        self.assertIn("--freehand-events", dispatch["limits"])
        self.assertIn("Wait for the process to exit and capture its actual exit code", dispatch["limits"])
        self.assertIn("Only after an observed zero exit", dispatch["limits"])
        self.assertIn("interrupted observation with the actual code", dispatch["limits"])

        report = header + "Changed source.txt.\nChecks: none stated; none run.\n"
        tools = [{"type": "tool_start", "name": "edit_file"}, {"type": "tool_end", "name": "edit_file"}]
        output.write_text(report)
        revision = self.show(record)["revision"]
        self.refused("requires --freehand-events", *self.complete_argv(record, None))
        self.assertIn("requires writer complete-freehand",
                      self.engine(record, host, "assignment", "observe", json.dumps(self.receipt()).encode()))
        self.refused("records only a FreeHand writer completion", "observe", "--record", record, "--assignment",
                     "write-1", "--state", "running", "--invocation", SESSION, "--interface-model", MODEL,
                     "--interface-effort", "medium", "--boundary-observations", "Synthetic",
                     "--freehand-events", str(host / "absent.ndjson"))
        other = header.replace("write-1", "write-2", 1)
        cases = {
            "no-header": ("Changed source.txt.\n", None, "exact assignment, packet and artifact lines"),
            "other-assignment": (other + "Changed source.txt.\n", None, "exact assignment, packet and artifact"),
            "empty-report": (header + " \n", None, "empty after its identity lines"),
            "uncounted-tool": (report, stream(report, middle=tools), "reported tool call count"),
            "contradictory-intermediate-count": (
                report, stream(report, middle=[{"type": "text", "usage": {"tool_calls": 1}}]),
                "intermediate tool count contradicts"),
            "unbalanced-tool": (report, stream(report, middle=tools[:1], result={"usage": {"tool_calls": 1}}),
                                "reported tool call count"),
            "modified-terminal": (report, stream(report + " "), "do not match the terminal result summary"),
            "wrong-model": (report, stream(report, result={"model": "synthetic-other-model"}),
                            "exact requested model"),
        }
        for name, (summary, raw, needle) in cases.items():
            with self.subTest(case=name):
                output.write_text(summary)
                events = host / f"{name}.ndjson"
                events.write_bytes(raw or stream(summary))
                self.refused(needle, *self.complete_argv(record, events))
        unchanged = self.show(record)
        self.assertEqual((unchanged["revision"], unchanged["record"]["assignments"][0]["state"]),
                         (revision, "launching"))

        with contextlib.closing(sqlite3.connect(Path(record) / "state.sqlite3")) as db:
            saved = db.execute("SELECT body FROM state WHERE singleton=1").fetchone()[0]
            drift = json.loads(saved)
            wrong_artifact = "0" * 64
            drift["packets"][-1]["spec"]["artifact"] = wrong_artifact
            db.execute("UPDATE state SET body=? WHERE singleton=1", (json.dumps(drift),))
            db.commit()
            forged = report.replace(dispatch["artifact"], wrong_artifact)
            events = host / "cached-artifact.ndjson"
            events.write_bytes(stream(forged))
            output.write_text(forged)
            self.assertIn("packet differs from its sealed source", self.engine(
                record, host, "writer", "complete-freehand",
                json.dumps({"result": str(output), "events": str(events), "receipt": self.receipt()}).encode()))
            denied = self.show(record)
            self.assertEqual((denied["revision"], denied["record"]["assignments"][0]["state"]),
                             (revision, "launching"))
            db.execute("UPDATE state SET body=? WHERE singleton=1", (saved,))
            db.commit()

        output.write_text(report)
        original = stream(report, middle=tools, result={"usage": {"tool_calls": 1}})
        events = host / "freehand-writer.ndjson"
        events.write_bytes(original)
        self.refused("requires --invocation SESSION and --exit-code 0",
                     *self.complete_argv(record, events, "--exit-code", "7"))
        self.assertIn("completed receipt with exit code 0", self.engine(
            record, host, "writer", "complete-freehand",
            json.dumps({"result": str(output), "events": str(events),
                        "receipt": self.receipt(exit_code=7)}).encode()))
        completed = self.ok(*self.complete_argv(record, events))
        evidence = completed["result"]["freehand_writer_evidence"]
        self.assertEqual((evidence["mode"], evidence["invocation"], evidence["tool_calls"], evidence["packet"],
                          evidence["artifact"]),
                         ("freehand-writer-terminal-v1", SESSION, 1, dispatch["packet"], dispatch["artifact"]))
        self.assertIn("host verifies source changes separately", evidence["evidence_limit"])
        objects = Path(record) / "objects"
        self.assertEqual((objects / evidence["result_object"]).read_bytes(), report.encode())
        self.assertEqual((objects / evidence["events_object"]).read_bytes(), original)
        saved = self.show(record)["record"]
        assignment = saved["assignments"][0]
        evidence_object = completed["result"]["freehand_writer_evidence_object"]
        self.assertEqual((assignment["state"], assignment["observations"][-1]["freehand_evidence"],
                          assignment["observations"][-1]["raw"]),
                         ("completed", evidence_object, evidence["receipt_object"]))
        self.assertEqual(json.loads((objects / evidence_object).read_bytes()), evidence)
        self.assertEqual({saved["objects"][evidence[key]] for key in ("result_object", "events_object")},
                         {"writer/freehand-result", "writer/freehand-events"})
        workflow = json.loads(Path(completed["workflow"]).read_bytes())
        self.assertEqual(workflow["freehand_writer_evidence"], evidence)
        self.assertEqual(self.ok("check", "--record", record)["integrity"], "verified")

    def test_prepared_and_launching_writer_selections_are_checked_before_dispatch(self):
        profile = json.loads(self.profile.read_text())
        profile["routing"]["writer_recipes"]["chain"] = ["backup", "writer"]
        self.profile.write_text(json.dumps(profile))
        for recipe in (False, True):
            with self.subTest(recipe=recipe):
                writer = ("--writer-recipe", "chain", "--writer-effort", "medium") if recipe else ()
                record, host = self.start_writer("selection-recipe" if recipe else "selection-direct", *writer)
                if recipe:
                    self.ok("writer-next", "--record", record, "--unavailable", "backup", "--reason", "Synthetic fallback")
                instructions = host / "instructions.txt"
                instructions.write_text("Synthetic writer context")
                context = self.ok("context", "--record", record, "--purpose", "writer_context", "--paths", "source.txt",
                                  "--omit-other-paths", "Fixture", "--quiescence", "No worker launched",
                                  "--instructions", str(instructions), "--output", str(host / "writer-context.txt"))
                spec = dict(id="write-1", packet=context["packet"], agent="backup" if recipe else "writer",
                            role="writer", editable_scope=["source.txt"], output_destination=str(host / "report.txt"))
                self.engine(record, host, "assignment", "prepare", json.dumps(spec).encode(), succeeds=True)
                launch = ("observe", "--record", record, "--assignment", "write-1", "--state", "launching",
                          "--boundary-observations", "Synthetic launch intent")
                check = ("check", "--record", record)
                error = "FreeHand writer assignment differs from its frozen selection"
                with contextlib.closing(sqlite3.connect(Path(record) / "state.sqlite3")) as db:
                    def body():
                        return db.execute("SELECT body FROM state WHERE singleton=1").fetchone()[0]

                    def save(data):
                        db.execute("UPDATE state SET schema_version=?, body=? WHERE singleton=1",
                                   (json.loads(data)["schema_version"], data))
                        db.commit()

                    def substitute_scope(raw_state):
                        state = json.loads(raw_state)
                        changed = {**spec, "editable_scope": ["other.txt"]}
                        raw = json.dumps(changed).encode()
                        object_id = hashlib.sha256(raw).hexdigest()
                        path = Path(record) / "objects" / object_id
                        path.write_bytes(raw)
                        path.chmod(0o600)
                        state["objects"][object_id] = "operation/input-original"
                        state["assignments"][0]["spec"] = changed
                        event = next(e for e in state["events"] if e["command"] == "assignment prepare")
                        event["input_hash"] = object_id
                        save(json.dumps(state))

                    prepared = body()
                    altered = json.loads(prepared)
                    altered["assignments"][0]["requested"]["transport"] = "codex-native"
                    save(json.dumps(altered))
                    self.refused(error, *check)
                    self.assertIn(error, self.engine(record, host, "assignment", "observe",
                        json.dumps(self.receipt(state="launching", invocation=None, exit_code=None)).encode()))
                    scope_error = "retained assignment prepare request differs from its committed operation"
                    substitute_scope(prepared)
                    self.refused(scope_error, *check)
                    self.refused(scope_error, *launch)
                    save(prepared)
                    self.ok(*launch)

                    launching = body()
                    substitute_scope(launching)
                    self.refused(scope_error, "freehand-dispatch", "--record", record, "--assignment", "write-1")
                    for field, value, renderer in (("transport", "codex-native", "native-dispatch"),
                                                   ("model", "other-model", "freehand-dispatch")):
                        altered = json.loads(launching)
                        altered["assignments"][0]["requested"][field] = value
                        save(json.dumps(altered))
                        self.refused(error, *check)
                        self.refused(error, renderer, "--record", record, "--assignment", "write-1")
                    altered = json.loads(launching)
                    altered["assignments"][0]["observations"] = []
                    save(json.dumps(altered))
                    self.refused("assignment state or observations differ", "freehand-dispatch",
                                 "--record", record, "--assignment", "write-1")
                    downgraded = json.loads(launching)
                    downgraded["schema_version"] = 1
                    downgraded["assignments"][0]["requested"]["transport"] = "codex-native"
                    downgraded["spec"]["writer"] = "backup"
                    downgraded["spec"]["writer_recipe"] = None
                    downgraded["profile"]["agents"]["writer"]["transport"] = "codex-native"
                    save(json.dumps(downgraded))
                    self.refused("missing its compatibility fence", "native-dispatch",
                                 "--record", record, "--assignment", "write-1")
                    self.assertIn("missing its compatibility fence", self.engine(
                        record, host, "assignment", "observe", json.dumps(self.receipt()).encode()))
                    if recipe:
                        events = downgraded["events"]
                        advance = next(e for e in events if e["command"] == "task advance-writer")
                        events.remove(advance)
                        events.append(advance)
                        for index, event in enumerate(events):
                            event.update(previous_revision=index, revision=index + 1)
                        save(json.dumps(downgraded))
                        self.refused("missing its compatibility fence", *check)
                    save(launching)
                self.assertEqual(self.ok("freehand-dispatch", "--record", record, "--assignment", "write-1")
                                 ["requested"]["transport"], "freehand-cli")

    def cached_body(self, record):
        with contextlib.closing(sqlite3.connect(Path(record) / "state.sqlite3")) as db:
            return db.execute("SELECT body FROM state WHERE singleton=1").fetchone()[0]

    def save_body(self, record, body):
        with contextlib.closing(sqlite3.connect(Path(record) / "state.sqlite3")) as db:
            db.execute("UPDATE state SET body=? WHERE singleton=1", (body,))
            db.commit()

    def blocked_launch(self, task, writer="writer"):
        """Commit a task block while a writer assignment retains launch intent."""
        record, host = self.start_writer(task, "--writer", writer)
        instructions = host / "instructions.txt"
        instructions.write_text("Synthetic writer instructions; no model is called.")
        packet = self.ok("context", "--record", record, "--purpose", "writer_context", "--paths", "source.txt",
                         "--omit-other-paths", "Clean inventory", "--quiescence", "Synthetic lead stopped",
                         "--instructions", str(instructions), "--output", str(host / "writer-context.txt"))
        self.ok("assignment", "--record", record, "--id", "write-1", "--packet", packet["packet"],
                "--agent", writer, "--role", "writer", "--output-destination", str(host / "writer-report.txt"))
        self.engine(record, host, "task", "block", json.dumps({"reason": "Synthetic blocker"}).encode(),
                    succeeds=True)
        saved = self.show(record)["record"]
        self.assertEqual((saved["state"], saved["assignments"][0]["state"]), ("blocked", "launching"))
        self.assertEqual(self.ok("check", "--record", record)["integrity"], "verified")
        return record, host, saved

    def refuse_status_neutral_mutations(self, record, host, error):
        """Unguarded and guarded status-neutral mutations refuse before committing."""
        revision = self.show(record)["revision"]
        observe = json.dumps(self.receipt(state="running")).encode()
        for entity, action, payload in (("review", "import", b"{}"),
                                        ("task", "reconcile", b'{"reason":"Synthetic reconciliation"}'),
                                        ("assignment", "observe", observe)):
            with self.subTest(command=f"{entity} {action}"):
                self.assertIn(error, self.engine(record, host, entity, action, payload))
        self.assertEqual(self.show(record)["revision"], revision)

    def test_blocked_launch_intent_rejects_a_reactivated_cached_status(self):
        record, host, saved = self.blocked_launch("blocked-launch")
        self.assertEqual(saved["schema_version"], 9)
        revision = self.show(record)["revision"]
        error = "task state differs from its final committed operation"
        blocked = self.cached_body(record)
        reactivated = json.loads(blocked)
        reactivated["state"] = "active"
        self.save_body(record, json.dumps(reactivated))
        # Show still displays the bad record. Checks and every mutation refuse,
        # including a review import the engine would otherwise record as rejected.
        self.assertEqual(self.show(record)["record"]["state"], "active")
        self.refused(error, "check", "--record", record)
        self.refused(error, "freehand-dispatch", "--record", record, "--assignment", "write-1")
        self.refuse_status_neutral_mutations(record, host, error)
        self.refused(error, "freehand-dispatch", "--record", record, "--assignment", "write-1")
        self.save_body(record, blocked)
        self.assertEqual(self.ok("check", "--record", record)["integrity"], "verified")
        # A committed reactivation remains legitimate; its retry returns the prior response.
        reason = json.dumps({"reason": "Synthetic blocker cleared"}).encode()
        activated = self.engine(record, host, "task", "activate", reason, succeeds=True)
        self.assertEqual((activated["revision"], activated["state"]), (revision + 1, "active"))
        self.assertEqual(self.engine(record, host, "task", "activate", reason, succeeds=True, expect=revision),
                         activated)
        self.assertEqual(self.ok("check", "--record", record)["integrity"], "verified")
        self.assertEqual(self.ok("freehand-dispatch", "--record", record, "--assignment", "write-1")
                         ["requested"]["transport"], "freehand-cli")

    def test_committed_history_refuses_a_status_carried_by_a_neutral_operation(self):
        record, host, _ = self.blocked_launch("carried-status")
        reconciled = self.engine(record, host, "task", "reconcile",
                                 json.dumps({"reason": "Synthetic reconciliation"}).encode(), succeeds=True)
        self.assertEqual(reconciled["state"], "blocked")
        self.assertEqual(self.ok("check", "--record", record)["integrity"], "verified")
        # Persist what an engine without the pre-mutation check could commit: a
        # status-neutral response carrying a rewritten active status, so the
        # cached body and the final committed response agree.
        with contextlib.closing(sqlite3.connect(Path(record) / "state.sqlite3")) as db:
            body = json.loads(db.execute("SELECT body FROM state WHERE singleton=1").fetchone()[0])
            key = body["events"][-1]["operation"]
            response = json.loads(db.execute("SELECT response FROM operations WHERE key=?", (key,)).fetchone()[0])
            body["state"] = response["state"] = "active"
            db.execute("UPDATE state SET body=? WHERE singleton=1", (json.dumps(body),))
            db.execute("UPDATE operations SET response=? WHERE key=?", (json.dumps(response), key))
            db.commit()
        error = "committed task reconcile cannot change task state from blocked to active"
        self.refused(error, "check", "--record", record)
        self.refuse_status_neutral_mutations(record, host, error)

    def test_legacy_native_writer_refuses_a_cached_status_mismatch(self):
        profile = json.loads(self.profile.read_bytes())
        profile["agents"]["backup"] = {"model": "synthetic-legacy-native",
                                        "transport": "codex-native", "reasoning": "medium"}
        self.profile.write_text(json.dumps(profile))
        record, host, saved = self.blocked_launch("legacy-blocked", writer="backup")
        self.assertLess(saved["schema_version"], 9)
        self.assertEqual(self.ok("check", "--record", record)["record_sha256"], saved["record_sha256"])
        error = "task state differs from its final committed operation"
        blocked = self.cached_body(record)
        reactivated = json.loads(blocked)
        reactivated["state"] = "active"
        self.save_body(record, json.dumps(reactivated))
        self.assertEqual(self.show(record)["record"]["state"], "active")
        self.refused(error, "check", "--record", record)
        self.refused(error, "native-dispatch", "--record", record, "--assignment", "write-1")
        self.refuse_status_neutral_mutations(record, host, error)
        # An edited event label cannot authorize the change either.
        reactivated["events"][-1]["command"] = "task activate"
        self.save_body(record, json.dumps(reactivated))
        self.refused("retained task activate request differs from its committed operation",
                     "check", "--record", record)
        self.save_body(record, blocked)
        checked = self.ok("check", "--record", record)
        self.assertEqual(checked["integrity"], "verified")
        self.assertEqual(checked["record_sha256"], self.show(record)["record"]["record_sha256"])
        self.engine(record, host, "task", "activate", b'{"reason":"Synthetic blocker cleared"}', succeeds=True)
        # The intact older-format record renders through the current CLI, whose
        # check supplies the committed status signal and the record digest.
        self.assertEqual(self.ok("native-dispatch", "--record", record, "--assignment", "write-1")
                         ["requested"]["transport"], "codex-native")

    def rewrite_last_advance(self, record, state, agent, requested):
        """Persist a different committed advance claim with a matching cached status; return the originals."""
        with contextlib.closing(sqlite3.connect(Path(record) / "state.sqlite3")) as db:
            body = db.execute("SELECT body FROM state WHERE singleton=1").fetchone()[0]
            changed = json.loads(body)
            key = next(e for e in reversed(changed["events"]) if e["command"] == "task advance-writer")["operation"]
            response = db.execute("SELECT response FROM operations WHERE key=?", (key,)).fetchone()[0]
            claimed = json.loads(response)
            claimed["result"].update(execution_agent=agent, requested=requested, state=state)
            changed["state"] = claimed["state"] = state
            db.execute("UPDATE state SET body=? WHERE singleton=1", (json.dumps(changed),))
            db.execute("UPDATE operations SET response=? WHERE key=?", (json.dumps(claimed), key))
            db.commit()
        return body, key, response

    def restore_advance(self, record, body, key, response):
        with contextlib.closing(sqlite3.connect(Path(record) / "state.sqlite3")) as db:
            db.execute("UPDATE state SET body=? WHERE singleton=1", (body,))
            db.execute("UPDATE operations SET response=? WHERE key=?", (response, key))
            db.commit()

    def assert_checked(self, record):
        self.assertEqual(self.ok("check", "--record", record)["integrity"], "verified")

    def test_writer_advance_replay_derives_each_outcome_from_the_frozen_recipe(self):
        error = "committed task advance-writer differs from the outcome derived from its frozen recipe"
        reopen = json.dumps({"reason": "Synthetic reactivation"}).encode()
        exhaust = json.dumps({"agent": "backup", "reason": "Synthetic fallback"}).encode()
        # Format 9: a candidate remains, so a claimed exhaustion cannot replace it.
        record, host = self.start_writer("advance-remaining", "--writer-recipe", "chain")
        self.ok("writer-next", "--record", record, "--unavailable", "writer", "--reason", "Synthetic fallback")
        saved = self.show(record)["record"]
        self.assertEqual((saved["schema_version"], saved["state"]), (9, "active"))
        self.assert_checked(record)
        original = self.rewrite_last_advance(record, "blocked", None, None)
        self.refused(error, "check", "--record", record)
        self.assertIn(error, self.engine(record, host, "task", "activate", reopen))
        self.restore_advance(record, *original)
        self.assert_checked(record)
        # Genuine exhaustion blocks the task, and activation cannot reopen it.
        exhausted = self.engine(record, host, "task", "advance-writer", exhaust, succeeds=True)
        self.assertEqual((exhausted["state"], exhausted["result"]["execution_agent"]), ("blocked", None))
        self.assert_checked(record)
        self.assertIn("writer recipe exhausted", self.engine(record, host, "task", "activate", reopen))
        self.assert_checked(record)
        # Before format 9: a claimed candidate cannot replace the derived exhaustion.
        record, host = self.start_writer("advance-legacy", "--writer-recipe", "chain",
                                         "--writer-unavailable", "writer=Synthetic preflight")
        exhausted = self.engine(record, host, "task", "advance-writer", exhaust, succeeds=True)
        self.assertEqual((exhausted["state"], exhausted["result"]["execution_agent"]), ("blocked", None))
        self.assertLess(self.show(record)["record"]["schema_version"], 9)
        self.assert_checked(record)
        requested = {"model": "synthetic-native", "transport": "claude-cli", "reasoning": "high"}
        original = self.rewrite_last_advance(record, "active", "backup", requested)
        self.refused(error, "check", "--record", record)
        self.restore_advance(record, *original)
        self.assert_checked(record)
        self.assertIn("writer recipe exhausted", self.engine(record, host, "task", "activate", reopen))
        self.assert_checked(record)

    def test_terminal_lifecycle_commits_only_what_check_accepts(self):
        profile = json.loads(self.profile.read_bytes())
        profile["agents"]["backup"] = {"model": "synthetic-legacy-native",
                                        "transport": "codex-native", "reasoning": "medium"}
        self.profile.write_text(json.dumps(profile))
        for writer in ("writer", "backup"):
            with self.subTest(writer=writer):
                record, host, saved = self.blocked_launch(f"terminal-{writer}", writer=writer)
                self.assertEqual(saved["schema_version"] >= 9, writer == "writer")
                cancelled = self.engine(record, host, "task", "cancel", b'{"reason":"Synthetic cancel"}',
                                        succeeds=True)
                self.assertEqual(cancelled["state"], "cancelled")
                self.assert_checked(record)
                reconciled = self.engine(record, host, "task", "reconcile",
                                         b'{"reason":"Synthetic reconciliation"}', succeeds=True)
                self.assertEqual(reconciled["state"], "cancelled")
                self.assert_checked(record)
                self.assertIn("terminal task is immutable",
                              self.engine(record, host, "task", "activate", b'{"reason":"Synthetic reopen"}'))
                self.assert_checked(record)

    def test_interrupted_writer_returns_to_flight_only_alone(self):
        record, host = self.start_writer("writer-reattach")
        instructions = host / "instructions.txt"
        first, second = SESSION[:-1] + "1", SESSION[:-1] + "2"
        running = ("--interface-model", MODEL, "--interface-effort", "medium")

        def launch(assignment):
            instructions.write_text(f"Synthetic writer context for {assignment}")
            context = self.ok("context", "--record", record, "--purpose", "writer_context", "--paths", "source.txt",
                              "--omit-other-paths", "Fixture", "--quiescence", "Writer stopped",
                              "--instructions", str(instructions), "--output", str(host / f"{assignment}-context.txt"))
            self.ok("assignment", "--record", record, "--id", assignment, "--packet", context["packet"],
                    "--agent", "writer", "--role", "writer", "--output-destination", str(host / f"{assignment}.txt"))

        def observe(assignment, state, invocation, *extra):
            return ("observe", "--record", record, "--assignment", assignment, "--state", state,
                    "--invocation", invocation, "--reconciled", "--reason", f"Synthetic {state} reconciliation",
                    "--boundary-observations", "Offline receipt", *extra)

        launch("write-1")
        self.ok(*observe("write-1", "interrupted", first))
        launch("write-2")
        # Reattaching the interrupted writer would overlap the second launch intent.
        self.refused("writer launch blocked", *observe("write-1", "running", first, *running))
        self.ok(*observe("write-2", "interrupted", second))
        # Alone, the original writer may resume.
        self.ok(*observe("write-1", "running", first, *running))
        self.assert_checked(record)
        # Replay applies the same check to a history in which the original
        # writer resumed while the second writer still held launch intent.
        body = json.loads(self.cached_body(record))
        events = body["events"]
        resumed = next(e for e in events if e["input_hash"] == body["assignments"][0]["observations"][-1]["raw"])
        stopped = next(e for e in events if e["input_hash"] == body["assignments"][1]["observations"][-1]["raw"])
        events.remove(resumed)
        events.insert(events.index(stopped), resumed)
        for index, event in enumerate(events):
            event.update(previous_revision=index, revision=index + 1)
        self.save_body(record, json.dumps(body))
        self.refused("retained writer launch overlaps another writer", "check", "--record", record)

    def test_legacy_native_writer_replay_checks_overlap_hidden_by_final_states(self):
        profile = json.loads(self.profile.read_text())
        profile["review"]["on_consequential_work"] = "none"
        self.profile.write_text(json.dumps(profile))
        task = self.ok("start", "--repository", str(self.repo), "--project", "fixture",
                       "--task", "legacy-native-writers", "--writer", "reviewer", "--scope", "source.txt",
                       "--criterion", "C1=Accept the synthetic source", "--boundary", "Offline")
        record, host = task["record"], Path(task["host"])
        instructions = host / "instructions.txt"
        first, second = "synthetic-native-writer-1", "synthetic-native-writer-2"
        running = ("--interface-model", "synthetic-native", "--interface-effort", "medium")

        def launch(assignment):
            instructions.write_text(f"Synthetic writer context for {assignment}")
            context = self.ok("context", "--record", record, "--purpose", "writer_context", "--paths", "source.txt",
                              "--omit-other-paths", "Fixture", "--quiescence", "Writer stopped",
                              "--instructions", str(instructions), "--output", str(host / f"{assignment}-context.txt"))
            self.ok("assignment", "--record", record, "--id", assignment, "--packet", context["packet"],
                    "--agent", "reviewer", "--role", "writer", "--output-destination", str(host / f"{assignment}.txt"))

        def observe(assignment, state, invocation, reason, *extra):
            return ("observe", "--record", record, "--assignment", assignment, "--state", state,
                    "--invocation", invocation, "--reconciled", "--reason", reason,
                    "--boundary-observations", "Offline receipt", *extra)

        launch("write-1")
        self.ok(*observe("write-1", "interrupted", first, "Synthetic first interruption"))
        launch("write-2")
        self.ok(*observe("write-2", "interrupted", second, "Synthetic second interruption"))
        # Valid reattachment: the first writer resumes after the second stopped.
        self.ok(*observe("write-1", "running", first, "Synthetic reattachment", *running))
        self.ok(*observe("write-1", "interrupted", first, "Synthetic final interruption"))
        body = json.loads(self.cached_body(record))
        self.assertEqual([a["state"] for a in body["assignments"]], ["interrupted", "interrupted"])
        self.assertLess(body["schema_version"], 9)
        self.assertEqual(self.ok("check", "--record", record)["integrity"], "verified")
        # An older binary could record the resume while the second writer still
        # held launch intent. Both writers stop later, so final states hide it.
        events = body["events"]
        resumed = next(e for e in events if e["input_hash"] == body["assignments"][0]["observations"][-2]["raw"])
        stopped = next(e for e in events if e["input_hash"] == body["assignments"][1]["observations"][-1]["raw"])
        events.remove(resumed)
        events.insert(events.index(stopped), resumed)
        for index, event in enumerate(events):
            event.update(previous_revision=index, revision=index + 1)
        self.save_body(record, json.dumps(body))
        self.refused("retained writer launch overlaps another writer", "check", "--record", record)

    def start_legacy_native_writers(self, name):
        profile = json.loads(self.profile.read_text())
        profile["review"]["on_consequential_work"] = "none"
        self.profile.write_text(json.dumps(profile))
        task = self.ok("start", "--repository", str(self.repo), "--project", "fixture",
                       "--task", name, "--writer", "reviewer", "--scope", "source.txt",
                       "--criterion", "C1=Accept the synthetic source", "--boundary", "Offline")
        record, host = task["record"], Path(task["host"])
        instructions = host / "instructions.txt"

        def launch(assignment, *, prepared=False):
            instructions.write_text(f"Synthetic writer context for {assignment}")
            context = self.ok("context", "--record", record, "--purpose", "writer_context", "--paths", "source.txt",
                              "--omit-other-paths", "Fixture", "--quiescence", "Writer stopped",
                              "--instructions", str(instructions), "--output", str(host / f"{assignment}-context.txt"))
            output = host / f"{assignment}.txt"
            if prepared:
                spec = dict(id=assignment, packet=context["packet"], agent="reviewer", role="writer",
                            editable_scope=["source.txt"], output_destination=str(output))
                self.engine(record, host, "assignment", "prepare", json.dumps(spec).encode(), succeeds=True)
            else:
                self.ok("assignment", "--record", record, "--id", assignment, "--packet", context["packet"],
                        "--agent", "reviewer", "--role", "writer", "--output-destination", str(output))

        def observe(assignment, state, invocation, reason, *extra):
            return ("observe", "--record", record, "--assignment", assignment, "--state", state,
                    "--invocation", invocation, "--reconciled", "--reason", reason,
                    "--boundary-observations", "Offline receipt", *extra)

        return record, host, launch, observe

    def test_legacy_native_writer_resume_beside_prepared_replacement_verifies(self):
        record, host, launch, observe = self.start_legacy_native_writers("legacy-native-prepared-replacement")
        first, second = "synthetic-native-writer-1", "synthetic-native-writer-2"
        running = ("--interface-model", "synthetic-native", "--interface-effort", "medium")
        # Base-engine sequence: W1 interrupted, W2 prepared, W1 running,
        # W1 completed, W2 launching. No two writers hold launch intent together.
        launch("write-1")
        self.ok(*observe("write-1", "interrupted", first, "Synthetic first interruption"))
        launch("write-2", prepared=True)
        self.ok(*observe("write-1", "running", first, "Synthetic truthful reattachment", *running))
        launch_replacement = ("observe", "--record", record, "--assignment", "write-2", "--state", "launching",
                              "--boundary-observations", "Offline launch intent")
        self.refused("writer launch blocked", *launch_replacement)
        (host / "write-1.txt").write_text("Synthetic first writer output")
        self.ok(*observe("write-1", "completed", first, "Synthetic completion", *running))
        self.ok(*launch_replacement)
        self.assert_checked(record)
        self.ok(*observe("write-2", "interrupted", second, "Synthetic replacement interruption"))
        body = json.loads(self.cached_body(record))
        self.assertLess(body["schema_version"], 9)
        self.assertEqual([a["state"] for a in body["assignments"]], ["completed", "interrupted"])
        self.assertEqual(self.ok("check", "--record", record)["integrity"], "verified")

    def test_legacy_native_writer_stale_cached_state_fails_closed(self):
        record, _, launch, observe = self.start_legacy_native_writers("legacy-native-stale-writer-cache")
        first, second = "synthetic-native-writer-1", "synthetic-native-writer-2"
        running = ("--interface-model", "synthetic-native", "--interface-effort", "medium")
        launch("write-1")
        self.ok(*observe("write-1", "interrupted", first, "Synthetic first interruption"))
        launch("write-2")
        self.ok(*observe("write-2", "running", second, "Synthetic replacement launch", *running))
        intact = self.cached_body(record)
        body = json.loads(intact)
        self.assertLess(body["schema_version"], 9)
        self.assertEqual([a["state"] for a in body["assignments"]], ["interrupted", "running"])
        # Committed receipts stay intact; only the cached writer state is stale.
        body["assignments"][1]["state"] = "interrupted"
        stale = json.dumps(body)
        self.save_body(record, stale)
        self.refused("cached writer state differs", "check", "--record", record)
        self.refused("cached writer state differs",
                     *observe("write-1", "running", first, "Synthetic stale reattachment", *running))
        # Nothing committed: the cache is untouched and the intact record still verifies.
        self.assertEqual(self.cached_body(record), stale)
        body = json.loads(intact)
        body["assignments"][1]["launch_at"] = None
        self.save_body(record, json.dumps(body))
        self.refused("cached writer state differs", "check", "--record", record)
        self.save_body(record, intact)
        self.assertEqual(self.ok("check", "--record", record)["integrity"], "verified")
        # Legitimate reattachment after a committed interruption still succeeds.
        self.ok(*observe("write-2", "interrupted", second, "Synthetic replacement interruption"))
        self.ok(*observe("write-1", "running", first, "Synthetic reattachment", *running))
        self.assertEqual(self.ok("check", "--record", record)["integrity"], "verified")

    def test_legacy_native_writer_cached_receipts_bind_live_invocation(self):
        record, host, launch, observe = self.start_legacy_native_writers("legacy-native-stale-invocation")
        first = "synthetic-native-writer-1"
        running = ("--interface-model", "synthetic-native", "--interface-effort", "medium")
        launch("write-1")
        self.ok(*observe("write-1", "running", first, "Synthetic first launch", *running))
        (host / "write-1.txt").write_text("Synthetic first writer output")
        intact = self.cached_body(record)
        revision = self.show(record)["revision"]
        body = json.loads(intact)
        self.assertLess(body["schema_version"], 9)
        self.assertEqual(body["assignments"][0]["state"], "running")
        # The writer tuple still matches replay; only the cached receipt names
        # a different invocation from the retained one.
        body["assignments"][0]["observations"][-1]["receipt"]["invocation"] = "synthetic-stale-invocation"
        stale = json.dumps(body)
        self.save_body(record, stale)
        self.refused("cached writer observations differ", "check", "--record", record)
        self.refused("cached writer observations differ",
                     *observe("write-1", "completed", "synthetic-stale-invocation", "Synthetic stale completion",
                              *running))
        self.assertEqual(self.cached_body(record), stale)
        self.assertEqual(self.show(record)["revision"], revision)
        # A cached observation that names another retained receipt also fails.
        body = json.loads(intact)
        observations = body["assignments"][0]["observations"]
        observations[-1]["raw"] = observations[0]["raw"]
        self.save_body(record, json.dumps(body))
        self.refused("cached writer observations differ", "check", "--record", record)
        self.assertEqual(self.show(record)["revision"], revision)
        self.save_body(record, intact)
        self.assertEqual(self.ok("check", "--record", record)["integrity"], "verified")
        # A terminal receipt for a mismatched invocation leaves the revision and slot intact.
        self.refused("invocation identity mismatch",
                     *observe("write-1", "completed", "synthetic-other-invocation", "Synthetic mismatched completion",
                              *running))
        self.assertEqual(self.cached_body(record), intact)
        self.assertEqual(self.show(record)["revision"], revision)
        self.assertEqual(json.loads(self.cached_body(record))["assignments"][0]["state"], "running")
        # The exact retained invocation still completes and verifies.
        self.ok(*observe("write-1", "completed", first, "Synthetic completion", *running))
        self.assertEqual(json.loads(self.cached_body(record))["assignments"][0]["state"], "completed")
        self.assertEqual(self.ok("check", "--record", record)["integrity"], "verified")

    def test_legacy_writer_id_shared_with_cached_reviewer_fails_closed(self):
        record, host, launch, observe = self.start_legacy_native_writers("legacy-native-reviewer-alias")
        first = "synthetic-native-writer-1"
        running = ("--interface-model", "synthetic-native", "--interface-effort", "medium")
        launch("write-1")
        self.ok(*observe("write-1", "running", first, "Synthetic first launch", *running))
        (host / "write-1.txt").write_text("Synthetic first writer output")
        intact = self.cached_body(record)
        revision = self.show(record)["revision"]
        body = json.loads(intact)
        self.assertLess(body["schema_version"], 9)
        # A reviewer entry with the writer's ID ahead of the genuine writer. The
        # writer tuple still matches replay.
        alias = json.loads(json.dumps(body["assignments"][0]))
        alias["spec"]["role"] = "reviewer"
        alias["state"] = "completed"
        alias["observations"] = []
        body["assignments"].insert(0, alias)
        aliased = json.dumps(body)
        self.save_body(record, aliased)
        self.refused("cached assignment IDs are not unique", "check", "--record", record)
        self.refused("cached assignment IDs are not unique",
                     *observe("write-1", "completed", first, "Synthetic aliased completion", *running))
        self.assertEqual(self.cached_body(record), aliased)
        self.assertEqual(self.show(record)["revision"], revision)
        self.save_body(record, intact)
        self.assertEqual(self.ok("check", "--record", record)["integrity"], "verified")
        self.ok(*observe("write-1", "completed", first, "Synthetic completion", *running))
        self.assertEqual(self.ok("check", "--record", record)["integrity"], "verified")

    def test_legacy_reviewer_identity_must_match_its_retained_preparation(self):
        profile = json.loads(self.profile.read_text())
        profile["agents"]["backup"] = {"model": "synthetic-legacy-native",
                                        "transport": "codex-native", "reasoning": "medium"}
        self.profile.write_text(json.dumps(profile))
        record, host = self.start_writer("legacy-reviewer-identity", "--writer", "backup")
        self.assertLess(self.show(record)["record"]["schema_version"], 9)
        instructions = host / "instructions.txt"
        instructions.write_text("Synthetic review instructions. No model is called.")
        packet = self.ok("context", "--record", record, "--purpose", "review", "--paths", "source.txt",
                         "--omit-other-paths", "Fixture", "--quiescence", "No writer started",
                         "--instructions", str(instructions), "--output", str(host / "context.txt"))
        output = host / "review.json"
        self.ok("assignment", "--record", record, "--id", "review-1", "--packet", packet["packet"],
                "--agent", "reviewer", "--role", "reviewer", "--output-destination", str(output))
        running = ("--interface-model", "synthetic-native", "--interface-effort", "medium")
        intact = self.cached_body(record)
        revision = self.show(record)["revision"]
        # A unique new ID passes the duplicate guard and the writer comparison,
        # but an observation recorded for it could never replay against the
        # retained preparation.
        body = json.loads(intact)
        body["assignments"][0]["spec"]["id"] = "review-2"
        renamed = json.dumps(body)
        self.save_body(record, renamed)
        error = "cached assignment identities differ from their retained history"
        self.refused(error, "check", "--record", record)
        self.refused(error, "observe", "--record", record, "--assignment", "review-2", "--state", "running",
                     "--invocation", "synthetic-renamed-session", *running,
                     "--boundary-observations", "Offline fixture")
        self.assertEqual(self.cached_body(record), renamed)
        self.assertEqual(self.show(record)["revision"], revision)
        self.save_body(record, intact)
        self.assert_checked(record)
        # Valid control: the original reviewer completes and a blocked import
        # leaves it blocked in the cache while its last observation is completed.
        dispatch = self.ok("native-dispatch", "--record", record, "--assignment", "review-1")
        self.ok("observe", "--record", record, "--assignment", "review-1", "--state", "completed",
                "--invocation", "synthetic-native-session", *running,
                "--boundary-observations", "Offline fixture")
        report = dispatch["final_output"]["template"]
        report.update(verdict="blocked", limits="Offline sample", fresh_session="Synthetic session",
                      automatic_context="None", tool_boundary="No tools")
        report["verification"][0]["description"] = "Reviewed the frozen fixture."
        output.write_text(json.dumps(report))
        status, result, err = self.invoke("import-review", "--record", record, "--input", str(output))
        self.assertEqual(status, 1, err)
        self.assertEqual(json.loads(result)["result"]["result"]["validation"], "incomplete")
        saved = self.show(record)["record"]
        self.assertLess(saved["schema_version"], 9)
        reviewer = saved["assignments"][0]
        self.assertEqual((reviewer["state"], reviewer["observations"][-1]["receipt"]["state"]),
                         ("blocked", "completed"))
        self.assert_checked(record)
        self.ok("observe", "--record", record, "--assignment", "review-1", "--state", "running",
                "--invocation", "synthetic-native-retry", *running,
                "--boundary-observations", "Offline retry",
                "--reconciled", "--absence-established", "--reason", "Synthetic prior session closed")
        self.assert_checked(record)

    def direct(self, record, host, command, value, actor=None):
        """Run one engine mutation with a unique key; nothing launches a worker.

        Bytes are written as the exact request; any other value is encoded as JSON.
        """
        self.direct_count = getattr(self, "direct_count", 0) + 1
        path = host / f"regression-{self.direct_count}.json"
        path.write_bytes(value if isinstance(value, bytes) else json.dumps(value).encode())
        if actor is None:
            actor = json.loads(self.cached_body(record))["spec"]["decision_authorities"][0]
        return subprocess.run([self.binary, *command.split(" "), "--record", record, "--input", str(path),
                               "--actor", actor, "--expect", str(self.show(record)["revision"]),
                               "--key", f"regression-{self.direct_count}", "--json"],
                              capture_output=True, text=True, env=fixture_git_env())

    def direct_ok(self, record, host, command, value):
        result = self.direct(record, host, command, value)
        self.assertEqual(result.returncode, 0, result.stdout + result.stderr)
        return json.loads(result.stdout)["data"]["result"]

    def refused_everywhere(self, record, host, error, tampered, command, value):
        """A tampered cache fails check and one mutation; nothing commits."""
        self.save_body(record, tampered)
        revision = self.show(record)["revision"]
        self.refused(error, "check", "--record", record)
        result = self.direct(record, host, command, value)
        self.assertNotEqual(result.returncode, 0)
        self.assertIn(error, json.loads(result.stdout)["error"]["message"])
        self.assertEqual(self.cached_body(record), tampered)
        self.assertEqual(self.show(record)["revision"], revision)

    def launch_receipt(self, assignment):
        return self.receipt(assignment=assignment, state="launching", invocation=None,
                            interface_model=None, interface_effort=None, exit_code=None)

    def prepare_recipe_writer(self, record, host):
        """Prepare write-1 on a writer context through the engine only."""
        spec = json.loads(self.cached_body(record))["spec"]
        listed = subprocess.run(["git", "-C", str(self.repo), "ls-files", "--cached", "--others",
                                 "--exclude-standard"], capture_output=True, text=True, check=True,
                                env=fixture_git_env())
        paths = sorted(set(listed.stdout.splitlines()))
        artifact = self.direct_ok(record, host, "artifact freeze", {
            "paths": paths, "omissions": {}, "acknowledged_sensitive": [],
            "quiescence": "Synthetic source quiescent", "atomic_required": False, "base": "HEAD"})["artifact"]
        packet = self.direct_ok(record, host, "packet seal", {
            "purpose": "writer_context", "artifact": artifact, "round": 0,
            "instructions": "Synthetic writer context; no model is called.",
            "access_policy": "Synthetic offline host; no sandbox claim",
            "coverage": {requirement["id"]: [artifact] for requirement in spec["requirements"]},
            "evidence": [{"category": "source_claim", "description": "Synthetic frozen source", "object": artifact}],
            "neutral_initial": False})["packet"]
        self.direct_ok(record, host, "assignment prepare", {
            "id": "write-1", "packet": packet, "agent": spec["writer"], "role": "writer",
            "editable_scope": spec["editable_scope"], "output_destination": str(host / "write-1.txt")})

    def test_legacy_recipe_selection_binds_the_direct_candidate(self):
        error = "cached assignment selection differs from its retained creation"
        # The FreeHand candidate is skipped at creation, so the record stays before format 9.
        record, host = self.start_writer("legacy-recipe-direct", "--writer-recipe", "chain",
                                         "--writer-unavailable", "writer=Synthetic preflight")
        self.assertLess(self.show(record)["record"]["schema_version"], 9)
        self.prepare_recipe_writer(record, host)
        self.assert_checked(record)
        intact = self.cached_body(record)
        body = json.loads(intact)
        self.assertEqual(body["assignments"][0]["requested"]["transport"], "claude-cli")
        # A cached effort that the frozen recipe candidate does not select.
        body["assignments"][0]["requested"]["reasoning"] = "low"
        self.refused_everywhere(record, host, error, json.dumps(body), "assignment observe",
                                self.launch_receipt("write-1"))
        self.save_body(record, intact)
        self.assert_checked(record)
        self.direct_ok(record, host, "assignment observe", self.launch_receipt("write-1"))
        self.assert_checked(record)

    def test_legacy_recipe_selection_follows_preflight_advance(self):
        error = "cached assignment selection differs from its retained creation"
        profile = json.loads(self.profile.read_text())
        profile["agents"]["relief"] = {"model": "synthetic-relief", "transport": "codex-native",
                                       "reasoning": "medium"}
        profile["routing"]["writer_recipes"]["relay"] = ["backup", "relief"]
        self.profile.write_text(json.dumps(profile))
        record, host = self.start_writer("legacy-recipe-advance", "--writer-recipe", "relay")
        self.assertLess(self.show(record)["record"]["schema_version"], 9)
        self.ok("writer-next", "--record", record, "--unavailable", "backup", "--reason", "Synthetic fallback")
        self.prepare_recipe_writer(record, host)
        self.assert_checked(record)
        intact = self.cached_body(record)
        body = json.loads(intact)
        self.assertEqual(body["assignments"][0]["requested"]["model"], "synthetic-relief")
        # The candidate in effect before the advance cannot return through the cache.
        body["assignments"][0]["requested"] = profile["agents"]["backup"]
        self.refused_everywhere(record, host, error, json.dumps(body), "assignment observe",
                                self.launch_receipt("write-1"))
        self.save_body(record, intact)
        self.direct_ok(record, host, "assignment observe", self.launch_receipt("write-1"))
        self.assert_checked(record)

    def test_format9_reviewer_continuation_binds_authority_and_committed_handoff(self):
        profile = json.loads(self.profile.read_text())
        profile["agents"]["reviewer"]["transport"] = "claude-cli"
        self.profile.write_text(json.dumps(profile))
        record, host = self.start_writer("format9-continuation", "--writer-recipe", "chain")
        self.assertEqual(self.show(record)["record"]["schema_version"], 9)
        instructions = host / "instructions.txt"
        instructions.write_text("Synthetic review instructions. No model is called.")
        packet = self.ok("context", "--record", record, "--purpose", "review", "--paths", "source.txt",
                         "--omit-other-paths", "Fixture", "--quiescence", "No writer started",
                         "--instructions", str(instructions), "--output", str(host / "context.txt"))["packet"]
        self.ok("assignment", "--record", record, "--id", "review-1", "--packet", packet,
                "--agent", "reviewer", "--role", "reviewer", "--output-destination", str(host / "review.json"))
        self.assertEqual(self.show(record)["record"]["assignments"][0]["state"], "launching")
        self.direct_ok(record, host, "assignment observe", self.receipt(
            assignment="review-1", state="interrupted", invocation="synthetic-claude-session",
            interface_model=None, interface_effort=None, exit_code=None, reconciled=True,
            absence_established=True, reason="Synthetic quota interruption; host reconciled absence"))
        body = json.loads(self.cached_body(record))
        authority = body["spec"]["decision_authorities"][0]
        handoff = {"assignment": "review-1", "replacement": "review-codex", "packet": packet,
                   "agent": "continuation-codex",
                   "selection": {"model": "synthetic-codex", "transport": "codex-native", "reasoning": "medium"},
                   "output_destination": str(host / "review-codex.json"), "decision": "continue_with_codex",
                   "authority": authority, "decision_evidence": [body["current_artifact"]],
                   "reason": "Synthetic quota receipt; the owner chose an available Codex model",
                   "previous_invocation": "synthetic-claude-session", "timing": "preserve_deadline",
                   "instructions": "Continue the unfinished review on the sealed packet only.",
                   "partial_work": None}
        # An actor outside the creation authorization list cannot hand off.
        refused = self.direct(record, host, "assignment handoff", dict(handoff, authority="intruder"),
                              actor="intruder")
        self.assertNotEqual(refused.returncode, 0)
        self.assertIn("authority/actor", json.loads(refused.stdout)["error"]["message"])
        # Valid control: the creation-authorized handoff inherits the original deadline.
        committed = self.direct_ok(record, host, "assignment handoff", handoff)
        self.assertEqual(committed["deadline"], body["assignments"][0]["deadline"])
        self.assert_checked(record)
        intact = self.cached_body(record)
        deadline = json.loads(intact)["assignments"][1]["deadline"]
        index = next(i for i, e in enumerate(json.loads(intact)["events"])
                     if e["command"] == "assignment handoff")
        metadata = "cached continuation deadline or preserved work differs from its committed handoff"
        actor = json.loads(intact)
        actor["events"][index]["actor"] = "intruder"
        later = json.loads(intact)
        later["assignments"][1]["deadline"] = deadline + 60
        both = json.loads(intact)
        both["assignments"][0]["deadline"] = both["assignments"][1]["deadline"] = deadline + 60
        preserved = json.loads(intact)
        preserved["assignments"][1]["continuation"]["preserved_work"] = body["current_artifact"]
        requested = json.loads(intact)
        requested["assignments"][1]["continuation"]["original_requested"]["model"] = "synthetic-other"
        for tampered, error in [(actor, "retained handoff authority differs from its creation authorization"),
                                (later, metadata), (both, metadata), (preserved, metadata),
                                (requested, metadata)]:
            self.refused_everywhere(record, host, error, json.dumps(tampered), "assignment observe",
                                    self.launch_receipt("review-codex"))
        self.save_body(record, intact)
        self.direct_ok(record, host, "assignment observe", self.launch_receipt("review-codex"))
        self.assert_checked(record)

    def test_format9_handoff_binds_committed_launch_and_latest_interruption(self):
        profile = json.loads(self.profile.read_text())
        profile["agents"]["reviewer"]["transport"] = "claude-cli"
        self.profile.write_text(json.dumps(profile))
        record, host = self.start_writer("format9-latest-interruption", "--writer-recipe", "chain")
        self.assertEqual(self.show(record)["record"]["schema_version"], 9)
        instructions = host / "instructions.txt"
        instructions.write_text("Synthetic review instructions. No model is called.")
        packet = self.ok("context", "--record", record, "--purpose", "review", "--paths", "source.txt",
                         "--omit-other-paths", "Fixture", "--quiescence", "No writer started",
                         "--instructions", str(instructions), "--output", str(host / "context.txt"))["packet"]
        self.ok("assignment", "--record", record, "--id", "review-1", "--packet", packet,
                "--agent", "reviewer", "--role", "reviewer", "--output-destination", str(host / "review.json"))
        launched = json.loads(self.cached_body(record))["assignments"][0]
        self.assertEqual(launched["state"], "launching")
        self.direct_ok(record, host, "assignment observe", self.receipt(
            assignment="review-1", state="interrupted", invocation="synthetic-claude-session",
            interface_model=None, interface_effort=None, exit_code=None, reconciled=True,
            absence_established=True, reason="Synthetic quota interruption; host reconciled absence"))
        self.assert_checked(record)
        body = json.loads(self.cached_body(record))
        handoff = {"assignment": "review-1", "replacement": "review-codex", "packet": packet,
                   "agent": "continuation-codex",
                   "selection": {"model": "synthetic-codex", "transport": "codex-native", "reasoning": "medium"},
                   "output_destination": str(host / "review-codex.json"), "decision": "continue_with_codex",
                   "authority": body["spec"]["decision_authorities"][0],
                   "decision_evidence": [body["current_artifact"]],
                   "reason": "Synthetic quota receipt; the owner chose an available Codex model",
                   "previous_invocation": "synthetic-claude-session", "timing": "preserve_deadline",
                   "instructions": "Continue the unfinished review on the sealed packet only.",
                   "partial_work": None}
        # The cached original deadline drifts later before the first handoff.
        interrupted = self.cached_body(record)
        drifted = json.loads(interrupted)
        drifted["assignments"][0]["deadline"] += 3600
        self.refused_everywhere(record, host, "cached launch time or deadline differs from its committed launch",
                                json.dumps(drifted), "assignment handoff", handoff)
        # Valid continuation: the replacement inherits the committed deadline.
        self.save_body(record, interrupted)
        committed = self.direct_ok(record, host, "assignment handoff", handoff)
        self.assertEqual((committed["deadline"], committed["deadline_basis"]),
                         (launched["deadline"], "committed-launch"))
        self.assert_checked(record)
        # A retained history whose latest interruption did not establish
        # absence: the stored receipt, its event and the cached observation
        # agree with one another, and the handoff stays committed.
        intact = self.cached_body(record)
        inconsistent = json.loads(intact)
        observation = inconsistent["assignments"][0]["observations"][-1]
        receipt_id = observation["raw"]
        changed = dict(observation["receipt"], absence_established=False)
        raw = json.dumps(changed).encode()
        changed_id = hashlib.sha256(raw).hexdigest()
        path = Path(record) / "objects" / changed_id
        path.write_bytes(raw)
        path.chmod(0o600)
        inconsistent["objects"][changed_id] = "invocation-receipt"
        observation.update(raw=changed_id, receipt=changed)
        next(e for e in inconsistent["events"] if e["input_hash"] == receipt_id)["input_hash"] = changed_id
        self.refused_everywhere(record, host, "latest interruption must explicitly reconcile original invocation absence",
                                json.dumps(inconsistent), "assignment observe", self.launch_receipt("review-codex"))
        self.save_body(record, intact)
        self.direct_ok(record, host, "assignment observe", self.launch_receipt("review-codex"))
        self.assert_checked(record)

    def test_legacy_recipe_fallback_after_launch_is_refused_from_retained_history(self):
        profile = json.loads(self.profile.read_text())
        profile["agents"]["relief"] = {"model": "synthetic-relief", "transport": "codex-native",
                                       "reasoning": "medium"}
        profile["routing"]["writer_recipes"]["relay"] = ["backup", "relief"]
        self.profile.write_text(json.dumps(profile))
        record, host = self.start_writer("legacy-late-advance", "--writer-recipe", "relay")
        self.assertLess(self.show(record)["record"]["schema_version"], 9)
        # Valid control: a preflight advance before any launch intent.
        self.ok("writer-next", "--record", record, "--unavailable", "backup", "--reason", "Synthetic fallback")
        self.prepare_recipe_writer(record, host)
        self.direct_ok(record, host, "assignment observe", self.launch_receipt("write-1"))
        self.assert_checked(record)
        intact = self.cached_body(record)
        # An older binary could place the advance after the launch intent.
        # The retained receipts and inputs are unchanged; only history order
        # moves, and no worker runs.
        body = json.loads(intact)
        self.assertLess(body["schema_version"], 9)
        events = body["events"]
        advance = next(e for e in events if e["command"] == "task advance-writer")
        launch = next(e for e in events if e["input_hash"] == body["assignments"][0]["observations"][0]["raw"])
        events.remove(advance)
        events.insert(events.index(launch) + 1, advance)
        for index, event in enumerate(events):
            event.update(previous_revision=index, revision=index + 1)
        self.refused_everywhere(record, host, "retained writer fallback is only allowed before launch intent",
                                json.dumps(body), "task reconcile", {"reason": "Synthetic reconciliation"})
        self.save_body(record, intact)
        self.assert_checked(record)

    def test_fixed_freehand_reviewer_is_not_a_reachable_writer(self):
        profile = json.loads(self.profile.read_text())
        profile["agents"]["backup"] = {"model": "synthetic-legacy-native",
                                        "transport": "codex-native", "reasoning": "medium"}
        profile["routing"]["writer_recipes"]["mixed"] = ["backup", "writer"]
        self.profile.write_text(json.dumps(profile))

        def begin(task, reviewer, effort):
            return ("start", "--repository", str(self.repo), "--project", "fixture", "--task", task,
                    "--writer-recipe", "mixed", "--writer-effort", effort, "--reviewer", reviewer,
                    "--scope", "source.txt", "--criterion", "C1=Change the synthetic source",
                    "--boundary", "No model invocation")

        # The later FreeHand member is the fixed reviewer, which fallback skips:
        # only the native writer is reachable. The record carries the FreeHand
        # reviewer fence (format 8), not the writer fence (format 9).
        record = self.ok(*begin("fixed-freehand-reviewer", "writer", "minimal"))["record"]
        saved = self.show(record)["record"]
        self.assertEqual((saved["schema_version"], saved["spec"]["writer"]), (8, "backup"))
        self.assert_checked(record)
        exhausted = self.ok("writer-next", "--record", record, "--unavailable", "backup",
                            "--reason", "Synthetic fallback")
        self.assertEqual((exhausted["state"], exhausted["result"]["execution_agent"]), ("blocked", None))
        saved = self.show(record)["record"]
        self.assertEqual(saved["schema_version"], 8)
        self.assertEqual([(row["agent"], row["reason"]) for row in saved["writer_preflight_unavailable"]],
                         [("backup", "Synthetic fallback"),
                          ("writer", "candidate is a fixed independent reviewer")])
        self.assert_checked(record)
        # Positive control: a reachable FreeHand candidate keeps its effort rule
        # and the writer fence.
        self.refused("writer recipe effort must be one of", *begin("reachable-minimal", "reviewer", "minimal"))
        record = self.ok(*begin("reachable-freehand", "reviewer", "medium"))["record"]
        self.assertEqual(self.show(record)["record"]["schema_version"], 9)
        self.assert_checked(record)

    def test_retained_blocked_review_allows_reconciliation_in_a_writer_record(self):
        record, host = self.start_writer("blocked-native-review")
        instructions = host / "instructions.txt"
        instructions.write_text("Synthetic review instructions. No model is called.")
        packet = self.ok("context", "--record", record, "--purpose", "review", "--paths", "source.txt",
                         "--omit-other-paths", "Fixture", "--quiescence", "No writer started",
                         "--instructions", str(instructions), "--output", str(host / "context.txt"))
        output = host / "review.json"
        self.ok("assignment", "--record", record, "--id", "review-1", "--packet", packet["packet"],
                "--agent", "reviewer", "--role", "reviewer", "--output-destination", str(output))
        dispatch = self.ok("native-dispatch", "--record", record, "--assignment", "review-1")
        self.ok("observe", "--record", record, "--assignment", "review-1", "--state", "completed",
                "--invocation", "synthetic-native-session", "--interface-model", "synthetic-native",
                "--interface-effort", "medium", "--boundary-observations", "Offline fixture")
        report = dispatch["final_output"]["template"]
        report.update(verdict="blocked", limits="Offline sample", fresh_session="Synthetic session",
                      automatic_context="None", tool_boundary="No tools")
        report["verification"][0]["description"] = "Reviewed the frozen fixture."
        output.write_text(json.dumps(report))
        status, result, err = self.invoke("import-review", "--record", record, "--input", str(output))
        self.assertEqual(status, 1, err)
        self.assertEqual(json.loads(result)["result"]["result"]["validation"], "incomplete")
        self.assertEqual(self.show(record)["record"]["assignments"][0]["state"], "blocked")
        self.assertEqual(self.ok("check", "--record", record)["integrity"], "verified")
        self.ok("observe", "--record", record, "--assignment", "review-1", "--state", "running",
                "--invocation", "synthetic-native-retry", "--interface-model", "synthetic-native",
                "--interface-effort", "medium", "--boundary-observations", "Offline retry",
                "--reconciled", "--absence-established", "--reason", "Synthetic prior session closed")
        self.assertEqual(self.ok("check", "--record", record)["integrity"], "verified")

    def test_bytes_first_registered_under_another_kind_stay_usable_for_a_committed_writer(self):
        record, host = self.start_writer("shared-writer-bytes")
        self.assertEqual(self.show(record)["record"]["schema_version"], 9)
        output, events = host / "writer-report.txt", host / "freehand-writer.ndjson"

        def compact(value, **options):
            # The engine stores a JSON value compactly; values built here sort their keys.
            return json.dumps(value, separators=(",", ":"), ensure_ascii=False, **options).encode()

        def digest(raw):
            return hashlib.sha256(raw).hexdigest()

        def kinds():
            return self.show(record)["record"]["objects"]

        def mistaken_import(raw):
            """Retain bytes as a rejected review result; the registry keeps that first kind."""
            self.assertEqual(self.direct_ok(record, host, "review import", raw)["validation"], "rejected")
            self.assertEqual(kinds()[digest(raw)], "review/raw-original")

        def completion(receipt):
            return compact({"result": str(output), "events": str(events), "receipt": receipt}, sort_keys=True)

        # The frozen source holds the exact receipt bytes that the completion retains later.
        receipt = self.receipt()
        retained_receipt = compact(receipt, sort_keys=True)
        (self.repo / "source.txt").write_bytes(retained_receipt)
        spec = json.loads(self.cached_body(record))["spec"]
        listed = subprocess.run(["git", "-C", str(self.repo), "ls-files", "--cached", "--others",
                                 "--exclude-standard"], capture_output=True, text=True, check=True,
                                env=fixture_git_env())
        artifact = self.direct_ok(record, host, "artifact freeze", {
            "paths": sorted(set(listed.stdout.splitlines())), "omissions": {}, "acknowledged_sensitive": [],
            "quiescence": "Synthetic source quiescent", "atomic_required": False, "base": "HEAD"})["artifact"]
        self.assertEqual(kinds()[digest(retained_receipt)], "artifact/source")

        # The sealed writer packet body is first retained by a mistaken import of the same bytes.
        packet_spec = {"purpose": "writer_context", "artifact": artifact, "round": 0,
                       "instructions": "Synthetic writer context; no model is called.",
                       "access_policy": "Synthetic offline host; no sandbox claim",
                       "coverage": {requirement["id"]: [artifact] for requirement in spec["requirements"]},
                       "evidence": [{"category": "source_claim", "description": "Synthetic frozen source",
                                     "object": artifact}],
                       "neutral_initial": False}
        preview_input = host / "packet-preview.json"
        preview_input.write_text(json.dumps(packet_spec))
        preview = subprocess.run([self.binary, "packet", "preview", "--record", record, "--input",
                                  str(preview_input), "--json"], capture_output=True, text=True,
                                 env=fixture_git_env())
        self.assertEqual(preview.returncode, 0, preview.stdout + preview.stderr)
        body = json.loads(preview.stdout)["data"]
        self.assertIs(body.pop("sealed"), False)
        sealed = compact(body)
        mistaken_import(sealed)
        packet = self.direct_ok(record, host, "packet seal", packet_spec)["packet"]
        self.assertEqual((packet, kinds()[packet]), (digest(sealed), "review/raw-original"))
        self.direct_ok(record, host, "assignment prepare", {
            "id": "write-1", "packet": packet, "agent": spec["writer"], "role": "writer",
            "editable_scope": spec["editable_scope"], "output_destination": str(output)})
        # The committed seal names that body, so check, launch intent and dispatch accept it.
        self.assert_checked(record)
        self.ok("observe", "--record", record, "--assignment", "write-1", "--state", "launching",
                "--boundary-observations", "Synthetic launch intent")
        dispatch = self.ok("freehand-dispatch", "--record", record, "--assignment", "write-1")
        self.assertEqual((dispatch["role"], dispatch["packet"], dispatch["artifact"]),
                         ("writer", packet, artifact))

        # A host that mistakenly imports the report, the stream and the completion request
        # as reviews leaves each registered as a rejected review result.
        report = (f"Assignment: write-1\nPacket-SHA256: {packet}\nArtifact-SHA256: {artifact}\n"
                  "Changed source.txt.\nChecks: none stated; none run.\n")
        original = stream(report)
        output.write_text(report)
        events.write_bytes(original)
        for raw in (report.encode(), original, completion(receipt)):
            mistaken_import(raw)
        completed = self.direct_ok(record, host, "writer complete-freehand", completion(receipt))
        evidence = completed["freehand_writer_evidence"]
        self.assertEqual((evidence["receipt_object"], evidence["result_object"], evidence["events_object"]),
                         (digest(retained_receipt), digest(report.encode()), digest(original)))
        saved = kinds()
        self.assertEqual([saved[evidence[key]] for key in ("receipt_object", "result_object", "events_object")],
                         ["artifact/source", "review/raw-original", "review/raw-original"])
        self.assertEqual((saved[digest(completion(receipt))], saved[completed["freehand_writer_evidence_object"]]),
                         ("review/raw-original", "writer/freehand-evidence"))
        self.assertEqual(self.show(record)["record"]["assignments"][0]["state"], "completed")
        # The committed completion names those objects, so check and the next mutation accept them.
        self.assert_checked(record)
        self.direct_ok(record, host, "task reconcile", {"reason": "Synthetic reconciliation"})
        self.assert_checked(record)

        # An ordinary repeat completion still records and verifies.
        later = self.receipt(reconciled=True, reason="Synthetic second reconciliation")
        self.direct_ok(record, host, "writer complete-freehand", completion(later))
        self.assert_checked(record)

    def test_task_acceptance_rechecks_freehand_completion_links(self):
        self.check_completion_history(recipe=False)

    def test_task_acceptance_rechecks_replayed_freehand_recipe_fallback(self):
        self.check_completion_history(recipe=True)

    def test_writer_session_cannot_be_shared_with_a_native_reviewer(self):
        conflict = "FreeHand writer session is already bound to another assignment"
        for reviewer_first in (False, True):
            with self.subTest(reviewer_first=reviewer_first):
                (self.repo / "source.txt").write_text("original source\n")
                record, host = self.start_writer("review-first" if reviewer_first else "writer-first")
                instructions = host / "instructions.txt"
                instructions.write_text("Synthetic offline context.")

                def prepare(role, name, round_number=0):
                    purpose = "writer_context" if role == "writer" else "review"
                    context = self.ok(
                        "context", "--record", record, "--purpose", purpose, "--round", str(round_number),
                        "--paths", "source.txt", "--omit-other-paths", "Fixture", "--quiescence", "No workers",
                        "--instructions", str(instructions), "--output", str(host / f"{name}-context.txt"),
                    )
                    output = host / f"{name}.txt"
                    self.ok("assignment", "--record", record, "--id", name, "--packet", context["packet"],
                            "--agent", role, "--role", role, "--output-destination", str(output))
                    return context, output

                def review_receipt(invocation):
                    return ("observe", "--record", record, "--assignment", "review-1", "--state", "completed",
                            "--invocation", invocation, "--interface-model", "synthetic-native",
                            "--interface-effort", "medium", "--boundary-observations", "Offline fixture")

                if reviewer_first:
                    _, output = prepare("reviewer", "review-1")
                    dispatch = self.ok("native-dispatch", "--record", record, "--assignment", "review-1")
                    self.ok(*review_receipt(SESSION))
                    review = dispatch["final_output"]["template"]
                    review.update(verdict="pass", limits="Offline fixture", fresh_session="Fresh synthetic session",
                                  automatic_context="None", tool_boundary="Review only")
                    review["verification"][0]["description"] = "Read the synthetic frozen source."
                    output.write_text(json.dumps(review))
                    self.assertTrue(self.ok("import-review", "--record", record, "--input", str(output))["valid_review"])
                    (self.repo / "source.txt").write_text("changed synthetic source\n")

                context, output = prepare("writer", "write-1", int(reviewer_first))
                if reviewer_first:
                    self.refused(
                        conflict, "observe", "--record", record, "--assignment", "write-1", "--state", "running",
                        "--invocation", SESSION, "--interface-model", MODEL, "--interface-effort", "medium",
                        "--boundary-observations", "Offline fixture",
                    )
                    continue

                report = (f"Assignment: write-1\nPacket-SHA256: {context['packet']}\n"
                          f"Artifact-SHA256: {context['artifact']}\nSynthetic report.")
                output.write_text(report)
                events = host / "write-1.ndjson"
                events.write_bytes(stream(report))
                self.ok(*self.complete_argv(record, events))
                prepare("reviewer", "review-1")
                self.refused(conflict, *review_receipt(SESSION))
                self.ok(*review_receipt("native-session"))
                self.assertEqual(self.ok("check", "--record", record)["integrity"], "verified")

                # Keep the native receipt and its retained event consistent with
                # one another, while changing the claimed session owner.
                with contextlib.closing(sqlite3.connect(Path(record) / "state.sqlite3")) as db:
                    original = db.execute("SELECT body FROM state WHERE singleton=1").fetchone()[0]
                    state = json.loads(original)
                    observation = state["assignments"][1]["observations"][-1]
                    receipt_id = observation["raw"]
                    observation["receipt"]["invocation"] = SESSION
                    raw = json.dumps(observation["receipt"]).encode()
                    changed_id = hashlib.sha256(raw).hexdigest()
                    path = Path(record) / "objects" / changed_id
                    path.write_bytes(raw)
                    path.chmod(0o600)
                    state["objects"][changed_id] = "invocation-receipt"
                    observation["raw"] = changed_id
                    event = next(event for event in state["events"] if event["input_hash"] == receipt_id)
                    event["input_hash"] = changed_id
                    db.execute("UPDATE state SET body=? WHERE singleton=1", (json.dumps(state),))
                    db.commit()
                    self.refused(conflict, "check", "--record", record)

    def check_completion_history(self, *, recipe):
        profile = json.loads(self.profile.read_text())
        profile["review"]["on_consequential_work"] = "none"
        profile["routing"]["writer_recipes"]["chain"] = ["backup", "writer"]
        self.profile.write_text(json.dumps(profile))
        writer = ("--writer-recipe", "chain", "--writer-effort", "medium") if recipe else ("--writer", "writer")
        task = self.ok("start", "--repository", str(self.repo), "--project", "fixture", "--task", "linked-completions",
                       *writer, "--scope", "source.txt",
                       "--criterion", "C1=Accept the synthetic source", "--boundary", "Offline")
        record, host = task["record"], Path(task["host"])
        if recipe:
            self.ok("writer-next", "--record", record, "--unavailable", "backup", "--reason", "Synthetic fallback")
        instructions = host / "instructions.txt"
        for number in (1, 2):
            assignment = f"write-{number}"
            invocation = SESSION[:-1] + str(number)
            session_path = "/state/sessions/" + invocation
            instructions.write_text(f"Synthetic writer context {number}")
            context = self.ok("context", "--record", record, "--purpose", "writer_context", "--paths", "source.txt",
                              "--omit-other-paths", "Fixture", "--quiescence", "Writer stopped",
                              "--instructions", str(instructions), "--output", str(host / f"{assignment}-context.txt"))
            output = host / f"{assignment}.txt"
            self.ok("assignment", "--record", record, "--id", assignment, "--packet", context["packet"],
                    "--agent", "backup" if recipe else "writer", "--role", "writer", "--output-destination", str(output))
            report = (f"Assignment: {assignment}\nPacket-SHA256: {context['packet']}\n"
                      f"Artifact-SHA256: {context['artifact']}\nSynthetic report.")
            output.write_text(report)
            events = host / f"{assignment}.ndjson"
            if number == 2:
                other_invocation = SESSION[:-1] + "1"
                other_path = "/state/sessions/" + other_invocation
                events.write_bytes(stream(report, session={"id": other_invocation, "path": other_path},
                                          result={"session": other_path}))
                self.refused("session is already bound to another assignment",
                             *self.complete_argv(record, events, assignment=assignment, invocation=other_invocation))
            events.write_bytes(stream(report, session={"id": invocation, "path": session_path},
                                      result={"session": session_path}))
            self.ok(*self.complete_argv(record, events, assignment=assignment, invocation=invocation))
            if number == 1:
                self.ok("observe", "--record", record, "--assignment", assignment, "--state", "interrupted",
                        "--invocation", invocation, "--reconciled", "--reason", "Synthetic interruption",
                        "--boundary-observations", "Offline receipt")
                self.refused("requires explicit host reconciliation",
                             *self.complete_argv(record, events, assignment=assignment, invocation=invocation))
                self.ok(*self.complete_argv(record, events, "--reconciled", "--reason", "Synthetic reconciliation",
                                            assignment=assignment, invocation=invocation))

        (self.repo / "source.txt").write_text("accepted source\n")
        context = self.ok("context", "--record", record, "--purpose", "review", "--paths", "source.txt",
                          "--omit-other-paths", "Fixture", "--quiescence", "Writers stopped",
                          "--instructions", str(instructions), "--output", str(host / "acceptance-context.txt"))
        complete = ("complete", "--record", record, "--evidence", context["artifact"],
                    "--reason", "Synthetic acceptance")
        acceptance = {"artifact": context["artifact"], "authority": "lead",
                      "reason": "Synthetic acceptance", "decision_evidence": [context["artifact"]]}
        with contextlib.closing(sqlite3.connect(Path(record) / "state.sqlite3")) as db:
            original = db.execute("SELECT body FROM state WHERE singleton=1").fetchone()[0]

            def rejected(state, error):
                db.execute("UPDATE state SET schema_version=?, body=? WHERE singleton=1",
                           (state["schema_version"], json.dumps(state)))
                db.commit()
                self.refused(error, "check", "--record", record)
                self.refused(error, *complete)
                self.assertIn(error, self.engine(
                    record, host, "task", "accept-commit", json.dumps(acceptance).encode()))

            baseline = json.loads(original)
            other_witness = baseline["assignments"][1]["observations"][-1]["freehand_evidence"]
            events = baseline["events"]
            first_completion = next(e for e in events if e["command"] == "writer complete-freehand")
            operation = first_completion["operation"]
            committed = db.execute("SELECT response FROM operations WHERE key=?", (operation,)).fetchone()[0]
            replacement = json.loads(committed)
            replacement["result"]["freehand_writer_evidence_object"] = other_witness
            replacement["result"]["freehand_writer_evidence"] = json.loads(
                (Path(record) / "objects" / other_witness).read_bytes())
            db.execute("UPDATE operations SET response=? WHERE key=?", (json.dumps(replacement), operation))
            rejected(baseline, "FreeHand writer completion witness differs from its committed operation")
            db.execute("UPDATE operations SET response=? WHERE key=?", (committed, operation))
            db.commit()

            state = copy.deepcopy(baseline)
            # Remove the earlier observation and witness from all replayed
            # state, but leave the successful operation and its revision intact.
            first = next(event for event in state["events"] if event["command"] == "writer complete-freehand")
            first["command"] = "evidence add"
            observations = state["assignments"][0]["observations"]
            first_observation = next(o for o in observations if o["receipt"]["state"] == "completed")
            observations.remove(first_observation)
            del state["objects"][first_observation["freehand_evidence"]]
            rejected(state, "retained evidence add request differs from its committed operation")

            db.execute("INSERT INTO operations VALUES(?,?,?,?)",
                       ("unrepresented-test-row", "unused", "{}", baseline["revision"] + 1))
            rejected(baseline, "a committed operation is missing from retained history")
            db.execute("DELETE FROM operations WHERE key=?", ("unrepresented-test-row",))
            db.commit()

            state = copy.deepcopy(baseline)
            events = state["events"]
            second_preparation = [e for e in events if e["command"] == "assignment prepare"][1]
            launch_id = state["assignments"][1]["observations"][0]["raw"]
            second_launch = next(e for e in events if e["input_hash"] == launch_id)
            events.remove(second_preparation)
            events.remove(second_launch)
            at = next(i for i, e in enumerate(events) if e["command"] == "writer complete-freehand")
            events[at:at] = [second_preparation, second_launch]
            for index, event in enumerate(events):
                event.update(previous_revision=index, revision=index + 1)
            rejected(state, "retained writer preparation overlaps another writer")

            for link, error in [(None, "lacks its evidence link"),
                                (other_witness, "different assignment or receipt")]:
                with self.subTest(link=link):
                    state = copy.deepcopy(baseline)
                    state["assignments"][0]["observations"][-1]["freehand_evidence"] = link
                    rejected(state, error)

            state = copy.deepcopy(baseline)
            del state["assignments"][0]
            rejected(state, "retained FreeHand writer completion event lacks a matching assignment observation")

            state = copy.deepcopy(baseline)
            state["assignments"][0]["requested"]["transport"] = "codex-native"
            del state["assignments"][0]["observations"][-1]["freehand_evidence"]
            rejected(state, "FreeHand writer assignment differs from its frozen selection")
            if recipe:
                state["writer_preflight_unavailable"] = []
                rejected(state, "FreeHand writer recipe preflight differs from its retained history")

                state = copy.deepcopy(baseline)
                events = state["events"]
                advance = next(event for event in events if event["command"] == "task advance-writer")
                events.remove(advance)
                launch = next(index for index, event in enumerate(events)
                              if event["command"] == "assignment observe")
                events.insert(launch + 1, advance)
                # Keep a contiguous revision chain so the fallback timing check, not
                # a generic ordering error, rejects the moved event.
                for index, event in enumerate(events):
                    event.update(previous_revision=index, revision=index + 1)
                rejected(state, "retained writer fallback is only allowed before launch intent")
            else:
                state["spec"]["writer"] = "backup"
                rejected(state, "FreeHand writer task routing differs from its retained creation")

            state = copy.deepcopy(baseline)
            observations = state["assignments"][0]["observations"]
            completed = next(o for o in observations if o["receipt"]["state"] == "completed")
            interrupted = next(o for o in observations if o["receipt"]["state"] == "interrupted")
            observations.remove(interrupted)
            observations.insert(observations.index(completed), interrupted)
            events = state["events"]
            interruption = next(e for e in events if e["input_hash"] == interrupted["raw"])
            events.remove(interruption)
            first_completion = next(i for i, e in enumerate(events) if e["command"] == "writer complete-freehand")
            events.insert(first_completion, interruption)
            for index, event in enumerate(events):
                event.update(previous_revision=index, revision=index + 1)
            rejected(state, "requires explicit host reconciliation")

            state = copy.deepcopy(baseline)
            state["events"] = [e for e in state["events"] if e["command"] != "writer complete-freehand"]
            rejected(state, "assignment state or observations differ from its retained launch history")
            state["schema_version"] = 8
            state["spec"]["writer"] = "backup"
            state["spec"]["writer_recipe"] = None
            state["profile"]["agents"]["writer"]["transport"] = "codex-native"
            state["objects"] = {key: kind for key, kind in state["objects"].items()
                                if kind != "writer/freehand-evidence"}
            for assignment in state["assignments"]:
                assignment["requested"]["transport"] = "codex-native"
                for observation in assignment["observations"]:
                    observation.pop("freehand_evidence", None)
            rejected(state, "missing its compatibility fence")

            db.execute("UPDATE state SET schema_version=9, body=? WHERE singleton=1", (original,))
            db.commit()
        self.assertEqual(self.ok(*complete)["state"], "completed")


if __name__ == "__main__":
    unittest.main()
