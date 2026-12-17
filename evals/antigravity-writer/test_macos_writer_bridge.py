"""Offline transcript and child-lifecycle tests for the macOS Agy bridge."""

import hashlib
import json
import os
from pathlib import Path
import shutil
import signal
import subprocess
import sys
import tempfile
import time
import unittest


FAKE_CLIENT = r'''
import json
from pathlib import Path
import sys
import time

case = Path.cwd().parent.name
session = "aaaaaaaa-bbbb-cccc-dddd-eeeeeeeeeeee"
if case == "uppercase-session":
    session = session.upper()
options = [
    {"id":"model","currentValue":"gemini-4-neon","options":[{"value":"gemini-4-neon"}]},
    {"id":"thought_level","currentValue":"medium","options":[{"options":[{"value":"medium"}]}]},
]

def read():
    return json.loads(sys.stdin.readline())

def send(**message):
    print(json.dumps({"jsonrpc":"2.0", **message}), flush=True)

def answer(request, result):
    send(id=request["id"], result=result)

def note(update, **fields):
    send(method="session/update", params={"sessionId":session,"update":update}, **fields)

def idle():
    while True:
        time.sleep(.1)

initialize = read()
if case == "cancel-initialize":
    idle()
answer(initialize, {"protocolVersion":1,"agentInfo":{"name":"Antigravity ACP Server",
    "version":"0.0.0" if case == "unqualified-agent" else "1.5.30"}})
initial_options = options
if case.startswith("model-"):
    initial_options = [{**options[0], "currentValue":"other"}, options[1]]
if case == "unavailable-model":
    initial_options = [{**options[0], "options":[]}, options[1]]
if case == "unavailable-effort":
    initial_options = [options[0], {**options[1], "options":[]}]
creation = read()
setup = {"sessionId":session, "configOptions":initial_options}
commands = {"sessionUpdate":"available_commands_update",
            "availableCommands":[{"name":"example", "description":"Synthetic listing only"}]}
if case == "commands-before-creation-reply":
    note(commands)
if case == "commands-buffered-with-creation":
    # One write places the notification behind the reply, before the next request.
    reply = {"jsonrpc":"2.0", "id":creation["id"], "result":setup}
    event = {"jsonrpc":"2.0", "method":"session/update",
             "params":{"sessionId":session, "update":commands}}
    sys.stdout.write(json.dumps(reply) + "\n" + json.dumps(event) + "\n")
    sys.stdout.flush()
else:
    answer(creation, setup)
if case.startswith("model-"):
    selected_options = {
        "model-missing": options[1:],
        "model-different": initial_options,
        "model-duplicate": [*options, options[0]],
    }.get(case, options)
    answer(read(), {"configOptions":selected_options})
configuration = read()
if case == "pre-prompt-update":
    note({"sessionUpdate":"config_option_update","configOptions":options})
if case == "buffered-pre-prompt-update":
    messages = [
        {"jsonrpc":"2.0","id":configuration["id"],"result":{"configOptions":options}},
        {"jsonrpc":"2.0","method":"session/update","params":{"sessionId":session,
            "update":{"sessionUpdate":"usage_update"}}},
    ]
    sys.stdout.write("".join(json.dumps(message) + "\n" for message in messages))
    sys.stdout.flush()
else:
    answer(configuration, {"configOptions":options})
prompt = read()
if case == "commands-after-prompt":
    note(commands)
if case.startswith("sequence-"):
    # Synthetic payloads, not a captured provider transcript.
    model, effort = options
    reported = {
        "sequence-match": options,
        "sequence-reordered": [effort, model],
        "sequence-model": [{**model, "currentValue":"other"}, effort],
        "sequence-effort": [model, {**effort, "currentValue":"high"}],
        "sequence-missing": [model],
        "sequence-duplicate": [model, effort, effort],
    }[case]
    note({"sessionUpdate":"config_option_update", "configOptions":reported})
    note(commands)
    note({"sessionUpdate":"usage_update", "used":2, "size":100})
    note(commands)

before = "original\n"
after = "ready\n"
if case == "unicode-normalization":
    before, after = "é\n", "e\u0301\n"
if case == "different-before-bytes":
    before = "e\u0301\n"
params = {"name":"call_mcp_tool","toolCallId":"tool-fixture",
          "rawInput":{"ServerName":"scoped_fixture","ToolName":"edit_assigned_fixture",
                      "Arguments":{"before":before,"after":after}}}
if case.startswith("pair-"):
    params["rawInput"]["Arguments"] = {"edits": [
        {"path":"file.txt", "before":"original\n", "after":"ready\n"},
        {"path":"deleted.txt", "before":"old\n", "after":"fixed\n"},
    ]}

def change_pair(phase):
    if not case.startswith(f"pair-{phase}-"):
        return
    fault = case.split("-", 2)[2]
    raw = params["rawInput"]
    if fault == "direct":
        params["name"] = "edit_assigned_fixture"
    elif fault == "server":
        raw["ServerName"] = "other_fixture"
    elif fault == "tool":
        raw["ToolName"] = "other_tool"
    elif fault == "flat":
        params["rawInput"] = raw["Arguments"]
    elif fault == "reverse":
        raw["Arguments"]["edits"].reverse()
    elif fault == "drift":
        raw["Arguments"]["edits"][1]["after"] = "changed\n"
    else:
        raise ValueError(fault)

change_pair("start")
if case == "invalid-tool-id":
    params["toolCallId"] = "tool-fixture\x7f"
if case == "permission-callback":
    send(id="permission",method="session/request_permission",params={"sessionId":session,"toolCall":params})
    idle()
if case == "error-informational-update":
    note({"sessionUpdate":"usage_update"}, error={"code":-1})
note({"sessionUpdate":"tool_call","status":"in_progress",**params})
if case == "cancel-approval":
    idle()
change_pair("finish")
if case == "different-completed-arguments":
    params["rawInput"]["Arguments"]["after"] = "different\n"
extra = {"error":{"code":-1}} if case == "error-completion-update" else {}
note({"sessionUpdate":"tool_call_update","status":"completed","rawOutput":"Approved assigned edit applied.", **params}, **extra)
answer(prompt, {"stopReason":"end_turn"})
sys.stdin.read()
if case == "trailing-frame":
    note({"sessionUpdate":"usage_update"})
if case == "trailing-partial":
    sys.stdout.write('{"jsonrpc":')
    sys.stdout.flush()
if case == "cancel-shutdown":
    idle()
'''


@unittest.skipUnless(sys.platform == "darwin" and shutil.which("xcrun"), "requires the macOS Swift toolchain")
class WriterBridgeTests(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        temporary = tempfile.TemporaryDirectory()
        cls.addClassCleanup(temporary.cleanup)
        cls.root = Path(temporary.name)
        cls.bridge = cls.root / "bridge"
        source = (Path(__file__).resolve().parents[2] /
                  "skills/agents-collab/scripts/agy_writer_macos/bridge.swift")
        subprocess.run(["xcrun", "swiftc", "-module-cache-path", str(cls.root / "swift-cache"),
                        str(source), "-o", str(cls.bridge)], check=True, timeout=30)
        cls.client = cls.root / "fake-agy"
        cls.client.write_text(f"#!{sys.executable}\n" + FAKE_CLIENT)
        cls.client.chmod(0o700)
        cls.sandbox = cls.root / "fixture.sb"
        cls.sandbox.write_text("(version 1)\n(allow default)\n")

    def launch(self, name):
        run = self.root / name
        for subdirectory in ("receipts", "runtime", "workspace"):
            (run / subdirectory).mkdir(parents=True)
        binding = run / "binding.json"
        before = "é\n" if name in ("unicode-normalization", "different-before-bytes") else "original\n"
        if name.startswith("pair-"):
            files = [{"path": "file.txt", "before": "original\n"},
                     {"path": "deleted.txt", "before": "old\n"}]
            for file in files:
                file["before_sha256"] = hashlib.sha256(file["before"].encode()).hexdigest()
            binding.write_text(json.dumps({"version": 3, "files": files, "prompt": "Synthetic pair"}))
        else:
            binding.write_text(json.dumps({"version": 2, "before": before, "prompt": "Synthetic requested edit"}))
        output = run / "bridge.log"
        with output.open("wb") as stream:
            process = subprocess.Popen([str(self.bridge), str(self.client), str(self.sandbox),
                                        str(run), "http://127.0.0.1:55123/example", str(binding)],
                                       stdout=stream, stderr=subprocess.STDOUT)
        self.addCleanup(self.reap, process)
        return run, process, output

    @staticmethod
    def reap(process):
        if process.poll() is None:
            process.terminate()
            try:
                process.wait(timeout=4)
            except subprocess.TimeoutExpired:
                process.kill()
                process.wait(timeout=4)

    def check_child_reaped(self, run):
        child = int((run / "receipts/child.pid").read_text())
        with self.assertRaises(ProcessLookupError):
            os.kill(child, 0)

    def test_normal_eof_and_normalization_only_edit(self):
        for case in ("normal", "unicode-normalization", "model-selected"):
            with self.subTest(case=case):
                run, process, output = self.launch(case)
                self.assertEqual(process.wait(timeout=8), 0, output.read_text())
                child = json.loads((run / "receipts/child.json").read_text())
                self.assertTrue(child["stdout_eof"])
                self.assertEqual(child["exit_code"], 0)
                self.check_child_reaped(run)

    def test_two_file_wrapper_identity_and_order(self):
        def proposals(log):
            return [line for line in log.splitlines() if line.startswith("ACP_PROPOSAL_SHA256=")]

        parts = [hashlib.sha256(value).hexdigest() for value in (b"ready\n", b"fixed\n")]
        digest = hashlib.sha256(("\n".join(parts) + "\n").encode()).hexdigest()
        run, process, output = self.launch("pair-valid")
        self.assertEqual(process.wait(timeout=10), 0, output.read_text())
        expected_proposal = [f"ACP_PROPOSAL_SHA256={digest}"]
        self.assertEqual(proposals(output.read_text()), expected_proposal)
        self.assertTrue(json.loads((run / "receipts/child.json").read_text())["stdout_eof"])
        self.check_child_reaped(run)

        for phase in ("start", "finish"):
            faults = ["direct", "server", "tool", "flat", "reverse"]
            if phase == "finish":
                faults.append("drift")
            for fault in faults:
                with self.subTest(phase=phase, fault=fault):
                    run, process, output = self.launch(f"pair-{phase}-{fault}")
                    self.assertNotEqual(process.wait(timeout=10), 0)
                    log = output.read_text()
                    expected = ("unexpected_tool_completion" if fault == "drift"
                                else "unexpected_tool_or_mcp_arguments")
                    self.assertIn(expected, log)
                    self.assertEqual(proposals(log), expected_proposal if phase == "finish" else [])
                    self.assertFalse((run / "receipts/child.json").exists())
                    self.check_child_reaped(run)

    def test_command_list_notifications_respect_setup_order(self):
        for case, refusal in (
            ("commands-before-creation-reply", "unexpected_pre_prompt_update"),
            ("commands-buffered-with-creation", "unexpected_input_before_request"),
            ("commands-after-prompt", None),
        ):
            with self.subTest(case=case):
                run, process, output = self.launch(case)
                code = process.wait(timeout=10)
                self.check_child_reaped(run)
                receipts = run / "receipts"
                frames = [json.loads(row) for row in (receipts / "acp.jsonl").read_text().splitlines()]
                methods = [row["message"]["method"] for row in frames if row["direction"] == "host_to_agy"]
                if refusal:
                    self.assertNotEqual(code, 0)
                    self.assertIn(refusal, output.read_text())
                    self.assertEqual(methods, ["initialize", "session/new"])
                    self.assertFalse((receipts / "child.json").exists())
                else:
                    self.assertEqual(code, 0, output.read_text())
                    self.assertEqual(methods, ["initialize", "session/new", "session/set_config_option",
                                               "session/prompt"])
                    updates = [row["message"]["params"]["update"]["sessionUpdate"] for row in frames
                               if row["message"].get("method") == "session/update"]
                    self.assertEqual(updates, ["available_commands_update", "tool_call", "tool_call_update"])
                    self.assertTrue(json.loads((receipts / "child.json").read_text())["stdout_eof"])

    def test_configuration_then_commands_usage_and_commands_during_prompt(self):
        for variant in ("match", "reordered", "model", "effort", "missing", "duplicate"):
            with self.subTest(variant=variant):
                run, process, output = self.launch("sequence-" + variant)
                code = process.wait(timeout=10)
                self.check_child_reaped(run)
                receipts = run / "receipts"
                frames = [json.loads(row) for row in (receipts / "acp.jsonl").read_text().splitlines()]
                messages = [row["message"] for row in frames]
                self.assertEqual(sum(m.get("method") == "session/prompt" for m in messages), 1)
                updates = [m["params"]["update"]["sessionUpdate"] for m in messages
                           if m.get("method") == "session/update"]
                if variant in ("match", "reordered"):
                    self.assertEqual(code, 0, output.read_text())
                    self.assertEqual(updates, ["config_option_update", "available_commands_update",
                                               "usage_update", "available_commands_update",
                                               "tool_call", "tool_call_update"])
                    self.assertTrue(json.loads((receipts / "child.json").read_text())["stdout_eof"])
                else:
                    self.assertNotEqual(code, 0)
                    self.assertIn("unexpected_model_or_effort", output.read_text())
                    self.assertEqual(updates, ["config_option_update"])
                    self.assertFalse((receipts / "child.json").exists())

    def test_continuation_bundle_checks_retained_bytes_and_original_deadline(self):
        run = self.root / "continuation-bundle"
        run.mkdir()
        before = run / "before.txt"
        retained = run / "preserved.txt"
        before.write_bytes(b"pending\n")
        retained.write_bytes(b"ready\n")
        digest = lambda data: hashlib.sha256(data).hexdigest()
        binding = {
            "version": 5,
            "before": "pending\n",
            "before_sha256": digest(before.read_bytes()),
            "remaining_after_sha256": digest(b"fixed\n"),
            "preserved_sha256": digest(retained.read_bytes()),
            "checks": ["sandbox-boundary"],
            "deadline": int(time.time()) + 30,
        }
        path = run / "binding.json"

        def verify():
            data = json.dumps(binding).encode()
            path.write_bytes(data)
            return subprocess.run([str(self.bridge), "verify-bundle", str(path), digest(data), str(before)],
                                  capture_output=True, text=True, timeout=5)

        admitted = verify()
        self.assertEqual(admitted.returncode, 0, admitted.stderr)
        self.assertEqual(admitted.stdout.strip(),
                         f"RESUME {binding['deadline']} {binding['preserved_sha256']}")
        retained.write_bytes(b"tampered\n")
        self.assertNotEqual(verify().returncode, 0)
        retained.write_bytes(b"ready\n")
        binding["deadline"] = int(time.time()) - 1
        expired = verify()
        self.assertNotEqual(expired.returncode, 0)
        self.assertIn("invalid_or_expired_continuation_bundle", expired.stdout)

    def test_incompatible_events_refuse_a_receipt(self):
        for case, error in (
            ("trailing-frame", "trailing_acp_output"), ("trailing-partial", "trailing_acp_output"),
            ("permission-callback", "unexpected_client_callback"),
            ("unqualified-agent", "unqualified_acp_initialization"),
            ("pre-prompt-update", "unexpected_pre_prompt_update"),
            ("buffered-pre-prompt-update", "unexpected_input_before_request"),
            ("model-missing", "model_not_applied"), ("model-different", "model_not_applied"),
            ("model-duplicate", "model_not_applied"), ("uppercase-session", "no_session_id"),
            ("unavailable-model", "neon_not_available"), ("unavailable-effort", "medium_effort_unavailable"),
            ("invalid-tool-id", "unexpected_tool_or_mcp_arguments"),
            ("error-informational-update", "invalid_rpc_envelope"),
            ("error-completion-update", "invalid_rpc_envelope"),
            ("different-before-bytes", "unexpected_tool_or_mcp_arguments"),
            ("different-completed-arguments", "unexpected_tool_completion"),
        ):
            with self.subTest(case=case):
                run, process, output = self.launch(case)
                self.assertNotEqual(process.wait(timeout=10), 0)
                self.assertIn(error, output.read_text())
                if case.startswith("model-") or "pre-prompt" in case:
                    self.assertNotIn("MODEL_PROMPTS_SENT=1", output.read_text())
                self.assertFalse((run / "receipts/child.json").exists())
                self.check_child_reaped(run)

    def test_interruption_reaps_the_child_during_each_phase(self):
        for case, condition in (
            ("cancel-initialize", "pid"), ("cancel-approval", "ACP_TOOL_CALL_ID="),
            ("cancel-shutdown", "TURN_COMPLETED=yes"),
        ):
            with self.subTest(case=case):
                run, process, output = self.launch(case)
                deadline = time.monotonic() + 7
                while time.monotonic() < deadline:
                    if condition == "pid":
                        if (run / "receipts/child.pid").exists():
                            break
                    elif condition in output.read_text():
                        break
                    time.sleep(.03)
                else:
                    self.fail(output.read_text())
                process.send_signal(signal.SIGTERM)
                self.assertNotEqual(process.wait(timeout=6), 0)
                self.assertFalse((run / "receipts/child.json").exists())
                self.check_child_reaped(run)


if __name__ == "__main__":
    unittest.main()
