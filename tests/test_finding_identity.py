"""Finding identity in the skill helper: rendering, version agreement and a real-engine round trip.

Synthetic inputs only; no model is called. The real-engine class needs AGENTS_COLLAB_TEST_BINARY.
"""
import argparse
import contextlib
import io
import json
import os
from pathlib import Path
import re
import sys
import tempfile
import unittest
from unittest import mock

REPO = Path(__file__).resolve().parents[1]
SCRIPTS = REPO / "skills/agents-collab/scripts"
sys.path.insert(0, str(SCRIPTS))
import backend
from test_review_integration import inventory, make_repo

PACKET, ARTIFACT = "p" * 64, "a" * 64

FAKE_CLI = """#!/bin/sh
echo "$*" >> '{log}'
if [ "$1 $2" = "backend capabilities" ]; then
  echo '{capabilities}'; exit 0
fi
exit 9
"""


def capabilities(**extra):
    data = {"capabilities": 1, "version": "0.0.0", "writes": False, "transports": ["host", "codex-native"], **extra}
    return json.dumps({"schema_version": 1, "ok": True, "data": data})


class FindingKeyTests(unittest.TestCase):
    def test_keys_match_the_record_cli_vectors(self):
        # The same vectors as the unit test in cli/src/finding_identity.rs.
        for assignment, local, expected in (("review-1", "F1", "review-1/F1"),
                                            ("a.b_c~d", "F-2", "a.b_c~d/F-2"),
                                            ("a/b", "50%", "a%2Fb/50%25"),
                                            ("r 1", "é", "r%201/%C3%A9")):
            self.assertEqual(backend.finding_key(assignment, local), expected)

    def test_prior_keys_come_from_accepted_reviews_of_earlier_packets(self):
        state = {"reviews": [{"id": "r1", "spec": {"assignment": "review-1", "packet": "P0"}},
                             {"id": "r2", "spec": {"assignment": "review-2", "packet": "P0"}},
                             {"id": "r3", "spec": {"assignment": "review-1-r2", "packet": "P1"}}],
                 "findings": [{"review": "r1", "spec": {"id": "F1"}}, {"review": "r2", "spec": {"id": "F1"}},
                              {"review": "r2", "spec": {"id": "F2"}}, {"review": "r3", "spec": {"id": "F1"}}]}
        # An initial reviewer never sees the other initial result; a follow-up sees every earlier one.
        self.assertEqual(backend.prior_finding_keys(state, "P0"), ["review-1-r2/F1"])
        self.assertEqual(backend.prior_finding_keys(state, "P1"), ["review-1/F1", "review-2/F1", "review-2/F2"])
        self.assertEqual(backend.prior_finding_keys(state, "P2"),
                         ["review-1/F1", "review-2/F1", "review-2/F2", "review-1-r2/F1"])
        self.assertEqual(backend.prior_finding_keys({}, "P0"), [])


class ContractTests(unittest.TestCase):
    def test_identity_contract_adds_prior_refs_and_states_the_rule(self):
        args = ("reviewer", "review-2", PACKET, ARTIFACT)
        _, legacy, legacy_text = backend.output_contract(*args)
        _, template, text = backend.output_contract(*args, finding_identity=True,
                                                    prior_keys=["review-1/F1", "review-1/F2"])
        # The earlier contract keeps its exact fields: no prior_refs and schema_version 1.
        self.assertEqual(legacy["schema_version"], 1)
        self.assertNotIn("prior_refs", legacy)
        self.assertNotIn("prior_refs", legacy_text)
        self.assertEqual(template, {**legacy, "schema_version": 2, "prior_refs": []})
        self.assertEqual(list(template)[-1], "prior_refs")
        embedded, _ = json.JSONDecoder().raw_decode(text[text.index("{"):])
        self.assertEqual(embedded, template)
        for phrase in ("Finding identity 1", "unique within this review only", "here review-2/F1.",
                       "put its full key in prior_refs", "never repeat it in findings",
                       "Earlier findings you may cite: review-1/F1, review-1/F2."):
            self.assertIn(phrase, text)
        _, _, first = backend.output_contract(*args, finding_identity=True)
        self.assertIn("no earlier finding to cite", first)
        self.assertNotIn("Earlier findings you may cite", first)

    def test_writer_contract_is_unchanged(self):
        args = ("writer", "write-1", PACKET, ARTIFACT)
        self.assertEqual(backend.output_contract(*args, finding_identity=True, prior_keys=["review-1/F1"]),
                         backend.output_contract(*args))

    def test_freehand_example_uses_a_local_id_under_identity(self):
        args = ("reviewer", "review-1", PACKET, ARTIFACT)
        _, _, text = backend.output_contract(*args, transport="freehand-cli", finding_identity=True)
        _, _, plain = backend.output_contract(*args, finding_identity=True)
        extra = text[len(plain):]
        example = json.loads(extra[extra.index("{"):extra.index("}") + 1])
        self.assertEqual(example["id"], "F1")
        self.assertIs(example["material"], True)
        self.assertIn("no assignment prefix", extra)
        self.assertNotIn(backend.freehand_finding_namespace("review-1") + "-F", extra)

    def test_freehand_writer_dispatch_accepts_the_fenced_writer_format(self):
        digest = "c" * 64
        for version in (9, 11):
            backend.require_freehand_writer_record({"schema_version": version, "record_sha256": digest}, digest)
        for version in (8, 10, 12):
            with self.subTest(version=version), self.assertRaisesRegex(ValueError, "format 9 record"):
                backend.require_freehand_writer_record({"schema_version": version, "record_sha256": digest}, digest)


class AgreementTests(unittest.TestCase):
    """The skill renders and imports the identity contract only with a CLI that reports the same version."""

    def setUp(self):
        temp = tempfile.TemporaryDirectory()
        self.addCleanup(temp.cleanup)
        tools = Path(temp.name).resolve()
        self.root = tools / "record"
        (self.root / "objects").mkdir(parents=True)
        # The fake CLI and its call log sit outside the record that the inventories cover.
        self.log = tools / "calls.log"
        self.engine = backend.Backend.__new__(backend.Backend)
        self.engine.claude_quota_snapshot = None
        self.engine.binary = tools / "fake-cli"
        self.engine.record = self.engine.host = self.root
        self.engine.call = mock.Mock(return_value={"integrity": "verified", "committed_status": "verified",
                                                   "revision": 7, "state": "active", "record_sha256": "e" * 64})
        self.engine.mutation = mock.Mock(return_value={"result": {"validation": "valid_structure_only"}})
        self.engine.workflow = self.root / "workflow.json"
        self.engine.workflow_data = {"steps": []}
        source = self.store(b"frozen synthetic source\n")
        self.artifact = self.store({"entries": [{"path": "source.txt", "kind": "file", "object": source}]})
        packet = {"purpose": "review", "artifact": self.artifact, "instructions": "Neutral review"}
        self.packet = self.store({"packet": packet})
        self.state = {"state": "active", "revision": 7, "record_sha256": "e" * 64,
                      "current_artifact": self.artifact, "packets": [{"id": self.packet, "spec": packet}],
                      "assignments": [{"spec": {"id": "review-1", "packet": self.packet, "role": "reviewer",
                                                "output_destination": str(self.root / "result.json")},
                                       "state": "launching", "observations": [{"receipt": {"invocation": None}}],
                                       "requested": {"transport": "codex-native", "model": "synthetic",
                                                     "reasoning": "medium"}}]}

    def store(self, value):
        raw = backend.encoded(value) if isinstance(value, dict) else value
        key = backend.safe.digest(raw)
        (self.root / "objects" / key).write_bytes(raw)
        return key

    def cli(self, **extra):
        self.engine.binary.write_text(FAKE_CLI.format(log=self.log, capabilities=capabilities(**extra)))
        self.engine.binary.chmod(0o755)
        self.log.write_text("")

    def calls(self):
        return self.log.read_text().splitlines()

    def dispatch(self):
        return backend.native_dispatch(self.engine, argparse.Namespace(assignment="review-1"), self.state)

    def import_review(self, review):
        path = self.root / "result.json"
        path.write_bytes(review if isinstance(review, bytes) else json.dumps(review).encode())
        args = argparse.Namespace(command="import-review", input=str(path))
        return backend.run_bound(self.engine, args, self.state)

    def test_version_agreement_is_exact(self):
        backend.require_finding_identity(None, {"finding_identity": 1})
        for data in ({}, {"finding_identity": 0}, {"finding_identity": True}, {"finding_identity": "1"},
                     {"finding_identity": None}, {"finding_identity": 1.0}):
            with self.subTest(data=data), self.assertRaises(ValueError) as refused:
                backend.require_finding_identity(None, data)
            self.assertEqual(str(refused.exception), backend.FINDING_IDENTITY_UPGRADE)
        # The other direction: a CLI ahead of this skill asks for a skill update instead.
        with self.assertRaises(ValueError) as refused:
            backend.require_finding_identity(None, {"finding_identity": 2})
        self.assertEqual(str(refused.exception), backend.FINDING_IDENTITY_SKILL_UPGRADE)
        for text in (backend.FINDING_IDENTITY_UPGRADE, backend.FINDING_IDENTITY_SKILL_UPGRADE):
            self.assertIn("Nothing was dispatched, imported or changed", text)

    def test_agreeing_cli_renders_the_identity_contract(self):
        self.cli(finding_identity=1)
        self.state["reviews"] = [{"id": "earlier", "spec": {"assignment": "review-0", "packet": "0" * 64}}]
        self.state["findings"] = [{"review": "earlier", "spec": {"id": "F1"}}]
        before = inventory(self.root)
        result = self.dispatch()
        template = result["final_output"]["template"]
        self.assertEqual((template["schema_version"], template["prior_refs"]), (2, []))
        self.assertIn("Earlier findings you may cite: review-0/F1.", result["message"])
        self.assertEqual(self.calls(), ["backend capabilities --json"])
        self.assertEqual(before, inventory(self.root))
        self.engine.mutation.assert_not_called()

    def test_cli_without_the_capability_stops_dispatch_and_import_with_an_upgrade_instruction(self):
        review = {**backend.review_output_template("review-1", self.packet, self.artifact),
                  "schema_version": 2, "prior_refs": []}
        for name, extra, instruction in (("absent", {}, backend.FINDING_IDENTITY_UPGRADE),
                                         ("older", {"finding_identity": 0}, backend.FINDING_IDENTITY_UPGRADE),
                                         ("newer", {"finding_identity": 2},
                                          backend.FINDING_IDENTITY_SKILL_UPGRADE)):
            with self.subTest(cli=name):
                self.cli(**extra)
                before = inventory(self.root)
                with self.assertRaises(ValueError) as refused:
                    self.dispatch()
                self.assertEqual(str(refused.exception), instruction)
                self.assertEqual(before, inventory(self.root))
                # A result that declares the contract by either field is not handed to that CLI.
                for raw in (review, {**review, "schema_version": 1}):
                    with self.assertRaises(ValueError) as refused:
                        self.import_review(raw)
                    self.assertEqual(str(refused.exception), instruction)
                # Only the read-only probe ran: nothing was imported or recorded.
                self.assertEqual(set(self.calls()), {"backend capabilities --json"})
                self.engine.mutation.assert_not_called()
                self.assertFalse(self.engine.workflow.exists())

    def test_an_earlier_contract_result_imports_without_the_capability(self):
        # A result an older skill requested keeps importing; the CLI still validates and retains it.
        self.cli()
        legacy = backend.review_output_template("review-1", self.packet, self.artifact)
        self.assertTrue(self.import_review(legacy)["valid_review"])
        self.engine.mutation.assert_called_once()
        self.assertEqual(self.calls(), [])

    def test_missing_cli_is_refused_like_an_older_one(self):
        self.engine.binary = self.root.parent / "absent-cli"
        with self.assertRaises(ValueError) as refused:
            self.dispatch()
        self.assertEqual(str(refused.exception), backend.FINDING_IDENTITY_UPGRADE)

    def test_older_cli_on_an_identity_record_gets_the_upgrade_instruction(self):
        # What a CLI without finding identity answers for a record in format 10 or 11, and for a
        # format 9 record that retains a blocked review under the contract.
        del self.engine.call  # Use the real CLI call instead of the fixture's stub.
        for answer in ("unsupported schema; explicit migration required",
                       "unknown field `prior_refs`, expected one of `schema_version`, `assignment`"):
            refusal = json.dumps({"schema_version": 1, "ok": False, "error": {
                "kind": "operation_rejected", "message": answer}})
            for agreed in (False, True):
                with self.subTest(answer=answer, agreed=agreed):
                    extra = {"finding_identity": 1} if agreed else {}
                    self.engine.binary.write_text(
                        "#!/bin/sh\nif [ \"$1 $2\" = \"backend capabilities\" ]; then\n"
                        f"  echo '{capabilities(**extra)}'; exit 0\nfi\ncat <<'EOF'\n{refusal}\nEOF\nexit 1\n")
                    self.engine.binary.chmod(0o755)
                    before = inventory(self.root)
                    with self.assertRaises(ValueError) as refused:
                        self.engine.bind(self.root)
                    message = str(refused.exception)
                    self.assertIn(answer, message)
                    # Any other refusal keeps the CLI's own message.
                    self.assertEqual(backend.FINDING_IDENTITY_RECORD_UPGRADE in message, not agreed)
                    self.assertEqual(before, inventory(self.root))

    def test_older_cli_that_opens_the_record_gets_the_upgrade_instruction_from_check_and_mutation(self):
        # A format 9 record that retains a blocked review under the contract stores only the
        # original's hash in its cache, so an older CLI shows it. Task check and every mutation
        # replay that original first and fail reading prior_refs.
        del self.engine.call, self.engine.mutation  # Use the real CLI calls, not the fixture's stubs.
        host = self.root.parent / "host"
        self.engine.args = argparse.Namespace(actor="owner")
        self.engine.host, self.engine.workflow = host, host / "workflow.json"
        self.engine.steps = []
        self.engine.workflow_data = {"steps": self.engine.steps}
        shown = json.dumps({"schema_version": 1, "ok": True, "data": {"revision": 7, "record": self.state}})
        for answer, translated in (
                ("unknown field `prior_refs`, expected one of `schema_version`, `assignment`", True),
                # Unrelated refusals keep the CLI's own message.
                ("unsupported review schema", False),
                ("unsupported state schema", False)):
            refusal = json.dumps({"schema_version": 1, "ok": False, "error": {
                "kind": "operation_rejected", "message": answer}})
            for agreed in (False, True):
                with self.subTest(answer=answer, agreed=agreed):
                    extra = {"finding_identity": 1} if agreed else {}
                    self.engine.binary.write_text(
                        "#!/bin/sh\nif [ \"$1 $2\" = \"backend capabilities\" ]; then\n"
                        f"  echo '{capabilities(**extra)}'; exit 0\nfi\n"
                        f"if [ \"$1 $2\" = \"task show\" ]; then\ncat <<'EOF'\n{shown}\nEOF\nexit 0\nfi\n"
                        f"cat <<'EOF'\n{refusal}\nEOF\nexit 1\n")
                    self.engine.binary.chmod(0o755)
                    before = inventory(self.root)
                    self.assertEqual(self.engine.call("task", "show")["revision"], 7)
                    for name, attempt in (
                            ("check", lambda: self.engine.call("task", "check")),
                            ("dispatch", lambda: backend.verify_dispatch_snapshot(self.engine, self.state)),
                            ("mutation", lambda: self.engine.mutation("task", "block", {"reason": "synthetic"}))):
                        with self.assertRaises(ValueError, msg=name) as refused:
                            attempt()
                        message = str(refused.exception)
                        self.assertIn(answer, message, name)
                        self.assertEqual(backend.FINDING_IDENTITY_RECORD_UPGRADE in message,
                                         translated and not agreed, name)
                    self.assertEqual(before, inventory(self.root))

    def test_reviewer_replacement_preflight_needs_the_agreement(self):
        # The lead writes a quota replacement's review contract by hand after this check.
        self.state["assignments"][0]["continuation"] = {"partial_work": "none"}
        self.state["reviews"] = [{"id": "earlier", "spec": {"assignment": "review-0", "packet": "0" * 64}}]
        self.state["findings"] = [{"review": "earlier", "spec": {"id": "F1"}}]
        args = argparse.Namespace(assignment="review-1")
        for name, extra, instruction in (("absent", {}, backend.FINDING_IDENTITY_UPGRADE),
                                         ("older", {"finding_identity": 0}, backend.FINDING_IDENTITY_UPGRADE),
                                         ("newer", {"finding_identity": 2},
                                          backend.FINDING_IDENTITY_SKILL_UPGRADE)):
            with self.subTest(cli=name):
                self.cli(**extra)
                before = inventory(self.root)
                with self.assertRaises(ValueError) as refused:
                    backend.check_replacement_output(self.engine, args, self.state)
                self.assertEqual(str(refused.exception), instruction)
                self.assertEqual(self.calls(), ["backend capabilities --json"])
                self.assertEqual(before, inventory(self.root))
        self.cli(finding_identity=1)
        before = inventory(self.root)
        checked = backend.check_replacement_output(self.engine, args, self.state)
        # The check reports the contract version and the keys the replacement may cite.
        self.assertEqual((checked["finding_identity"], checked["prior_finding_keys"]), (1, ["review-0/F1"]))
        self.assertEqual((checked["writes"], checked["dispatch"]), (False, "none"))
        self.assertEqual(before, inventory(self.root))

    def test_writer_replacement_preflight_needs_no_agreement(self):
        self.cli()
        packet = {"purpose": "writer_context", "artifact": self.artifact, "instructions": "Neutral change"}
        self.state["packets"] = [{"id": self.store({"packet": packet}), "spec": packet}]
        assignment = self.state["assignments"][0]
        assignment["spec"].update(role="writer", packet=self.state["packets"][0]["id"])
        assignment["continuation"] = {"partial_work": "none"}
        checked = backend.check_replacement_output(self.engine, argparse.Namespace(assignment="review-1"),
                                                   self.state)
        self.assertNotIn("finding_identity", checked)
        self.assertNotIn("prior_finding_keys", checked)
        self.assertEqual(self.calls(), [])

    def test_writer_dispatch_needs_no_agreement(self):
        self.cli()
        packet = {"purpose": "writer_context", "artifact": self.artifact, "instructions": "Neutral change"}
        self.state["packets"] = [{"id": self.store({"packet": packet}), "spec": packet}]
        self.state["assignments"][0]["spec"].update(role="writer", packet=self.state["packets"][0]["id"])
        self.assertIsNone(self.dispatch()["final_output"]["template"])
        self.assertEqual(self.calls(), [])


@unittest.skipUnless(os.environ.get("AGENTS_COLLAB_TEST_BINARY"), "set explicit real CLI for offline engine tests")
class RealEngineIdentityTests(unittest.TestCase):
    """Current-client flow: two initial reviews and a follow-up round, with results used as returned."""

    def setUp(self):
        temp = tempfile.TemporaryDirectory()
        self.addCleanup(temp.cleanup)
        self.root = Path(temp.name).resolve()
        self.repo = make_repo(self.root, {"source.txt": "original source\n"})
        (self.root / "records").mkdir()
        self.config = self.root / "backend.json"
        self.config.write_text(json.dumps({"version": 1, "mode": "cli",
                                           "binary": str(Path(os.environ["AGENTS_COLLAB_TEST_BINARY"]).resolve())}))
        profile = json.loads((SCRIPTS.parent / "examples/profile.example.json").read_text())
        profile["records_root"] = str(self.root / "records")
        profile["agents"].update({name: {"model": "synthetic-native", "transport": "codex-native",
                                         "reasoning": "medium"} for name in ("writer", "first", "second")})
        profile["review"].update(candidates=["first", "second"], max_followup_rounds=1)
        self.profile = self.root / "profile.json"
        self.profile.write_text(json.dumps(profile))

    def invoke(self, *args):
        out, err = io.StringIO(), io.StringIO()
        with contextlib.redirect_stdout(out), contextlib.redirect_stderr(err):
            code = backend.main(["--config", str(self.config), "--profile", str(self.profile), *args])
        return code, out.getvalue(), err.getvalue()

    def ok(self, *args):
        code, out, err = self.invoke(*args)
        self.assertEqual(code, 0, err)
        return json.loads(out)

    def refused(self, *args):
        code, out, err = self.invoke(*args)
        self.assertEqual((code, out), (1, ""))
        return json.loads(err)["error"]

    def context(self, purpose, round_number, name):
        instructions = self.host / (name + "-instructions.txt")
        instructions.write_text("Synthetic neutral instructions; no model is called.")
        return self.ok("context", "--record", self.record, "--purpose", purpose, "--round", str(round_number),
                       "--paths", "source.txt", "--omit-other-paths", "Clean inventory",
                       "--quiescence", "Synthetic writer stopped", "--instructions", str(instructions),
                       "--output", str(self.host / (name + ".txt")))

    def assign(self, name, packet, agent, role="reviewer"):
        self.ok("assignment", "--record", self.record, "--id", name, "--packet", packet, "--agent", agent,
                "--role", role, "--output-destination", str(self.host / (name + ".json")))

    def observe(self, name):
        self.ok("observe", "--record", self.record, "--assignment", name, "--state", "completed",
                "--invocation", name + "-session", "--boundary-observations", "Synthetic; no worker launched")

    def answer(self, name, verdict, findings=(), prior_refs=()):
        """Return the dispatched template the way a reviewer would: placeholders filled, identities untouched."""
        dispatch = self.ok("native-dispatch", "--record", self.record, "--assignment", name)
        template = dispatch["final_output"]["template"]
        self.assertEqual((template["schema_version"], template["prior_refs"]), (2, []))
        text = json.dumps(template).replace("REPLACE: pass, changes_required or blocked", verdict)
        review = json.loads(re.sub(r'"REPLACE: [^"]*"', '"Synthetic stub; no model ran"', text))
        review["findings"] = [{"id": local, "location": "source.txt:1", "scenario": "Synthetic scenario",
                               "evidence": "Synthetic evidence", "uncertainty": "Low", "material": material,
                               "recommendation": "Synthetic recommendation"} for local, material in findings]
        review["prior_refs"] = list(prior_refs)
        self.observe(name)
        path = self.host / (name + ".json")
        path.write_text(json.dumps(review))
        return dispatch, path

    def keys(self):
        return [row["key"] for row in self.ok("show", "--record", self.record)["finding_keys"]]

    def resolve(self, finding, evidence):
        path = self.host / "disposition.json"
        path.write_text(json.dumps({"finding": finding, "decision": "addressed", "reason": "Follow-up passed",
                                    "evidence": [evidence], "authority": "lead", "criterion_compatible": True}))
        return self.invoke("command", "--record", self.record, "--entity", "finding", "--action", "resolve",
                           "--input", str(path))

    def test_initial_reviews_and_follow_up_keep_reused_local_ids_apart(self):
        started = self.ok("start", "--repository", str(self.repo), "--project", "fixture", "--task", "identity",
                          "--writer", "writer", "--reviewer", "first", "--reviewer", "second",
                          "--scope", "source.txt", "--criterion", "C1=Check", "--boundary", "No model invocation",
                          "--check", "offline")
        self.record, self.host = started["record"], Path(started["host"])
        initial = self.context("review", 0, "review-0")
        self.assign("review-1", initial["packet"], "first")
        self.assign("review-2", initial["packet"], "second")
        for name in ("review-1", "review-2"):
            dispatch, path = self.answer(name, "changes_required", findings=[("F1", True)])
            # Neither initial reviewer is shown the other's finding.
            self.assertIn("no earlier finding to cite", dispatch["message"])
            self.assertTrue(self.ok("import-review", "--record", self.record, "--input", str(path))["valid_review"])
        self.assertEqual(self.keys(), ["review-1/F1", "review-2/F1"])
        self.assertEqual(self.ok("show", "--record", self.record)["record"]["schema_version"], 10)

        fix = self.context("writer_context", 1, "fix-context")
        self.assign("fix-1", fix["packet"], "writer", role="writer")
        (self.repo / "source.txt").write_text("repaired source\n")
        self.observe("fix-1")
        followup = self.context("review", 1, "review-1-context")
        self.assertNotEqual(followup["artifact"], initial["artifact"])
        self.assign("review-1-r2", followup["packet"], "first")
        self.assign("review-2-r2", followup["packet"], "second")

        # A passing follow-up cites both earlier findings and reports nothing new.
        dispatch, path = self.answer("review-1-r2", "pass", prior_refs=["review-1/F1", "review-2/F1"])
        self.assertIn("Earlier findings you may cite: review-1/F1, review-2/F1.", dispatch["message"])
        self.assertTrue(self.ok("import-review", "--record", self.record, "--input", str(path))["valid_review"])
        self.assertEqual(self.keys(), ["review-1/F1", "review-2/F1"])
        # The other cites one earlier finding and reports its own new local F1.
        _, path = self.answer("review-2-r2", "pass", findings=[("F1", False)], prior_refs=["review-2/F1"])
        original = path.read_bytes()
        self.assertTrue(self.ok("import-review", "--record", self.record, "--input", str(path))["valid_review"])
        self.assertEqual(path.read_bytes(), original)
        self.assertEqual(self.keys(), ["review-1/F1", "review-2/F1", "review-2-r2/F1"])

        report = self.root / "check.txt"
        report.write_text("offline check: PASS\n")
        evidence = self.ok("evidence", "--record", self.record, "--input", str(report))["evidence"]
        before = self.ok("show", "--record", self.record)["revision"]
        code, out, err = self.resolve("F1", evidence)
        self.assertEqual((code, out), (1, ""))
        self.assertIn("review-1/F1, review-2/F1, review-2-r2/F1", err)
        self.assertEqual(self.ok("show", "--record", self.record)["revision"], before)
        for key in ("review-1/F1", "review-2/F1"):
            code, out, err = self.resolve(key, evidence)
            self.assertEqual(code, 0, err)
            self.assertEqual(json.loads(out)["result"]["finding"], key)
        shown = self.ok("show", "--record", self.record)
        self.assertEqual([(row["key"], row["decision"]) for row in shown["finding_keys"]],
                         [("review-1/F1", "addressed"), ("review-2/F1", "addressed"), ("review-2-r2/F1", None)])
        self.ok("check", "--record", self.record)
        done = self.ok("complete", "--record", self.record, "--evidence", evidence,
                       "--reason", "Follow-up passed and criteria covered")
        self.assertEqual(done["result"]["state"], "completed")
        self.ok("check", "--record", self.record)

    def test_rejected_identity_results_leave_the_record_and_assignment_usable(self):
        started = self.ok("start", "--repository", str(self.repo), "--project", "fixture", "--task", "rejected",
                          "--writer", "writer", "--reviewer", "first", "--reviewer", "second",
                          "--scope", "source.txt", "--criterion", "C1=Check", "--boundary", "No model invocation",
                          "--check", "offline")
        self.record, self.host = started["record"], Path(started["host"])
        initial = self.context("review", 0, "review-0")
        self.assign("review-1", initial["packet"], "first")
        _, path = self.answer("review-1", "changes_required", findings=[("F1", True)])
        valid = json.loads(path.read_text())
        finding = valid["findings"][0]
        for name, change in (("duplicate", {"findings": [finding, finding]}),
                             ("unknown", {"prior_refs": ["review-9/F1"]}),
                             ("own", {"prior_refs": ["review-1/F1"]}),
                             ("qualified", {"findings": [{**finding, "id": "review-0/F1"}]})):
            with self.subTest(defect=name):
                before = self.ok("show", "--record", self.record)
                path.write_text(json.dumps({**valid, **change}))
                code, out, err = self.invoke("import-review", "--record", self.record, "--input", str(path))
                self.assertEqual(code, 1)
                after = self.ok("show", "--record", self.record)
                self.assertEqual((after["record"]["reviews"], after["finding_keys"]), ([], []))
                self.assertEqual(after["record"]["assignments"][0]["spec"],
                                 before["record"]["assignments"][0]["spec"])
        # The corrected result for the same assignment is still accepted.
        path.write_text(json.dumps(valid))
        self.assertTrue(self.ok("import-review", "--record", self.record, "--input", str(path))["valid_review"])
        self.assertEqual(self.keys(), ["review-1/F1"])
        self.ok("check", "--record", self.record)


if __name__ == "__main__":
    unittest.main()
