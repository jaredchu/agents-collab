import contextlib
import io
from pathlib import Path
import tempfile
import unittest

from check_acp_record import GUEST_FILES, canonical, check_acp, main, sha256


SESSION = "1f595d5c-4876-4426-962c-1283071762ba"
APPROVAL = "43fd7525-8697-4b3c-8487-49865fee2152"
OPTIONS = [{"id": "model", "currentValue": "gemini-4-neon"},
           {"id": "thought_level", "currentValue": "medium"}]


def acp_fixture():
    def frame(direction, **message):
        return {"direction": direction, "message": {"jsonrpc": "2.0", **message}}

    def request(ident, method, **params):
        return frame("host_to_agy", id=ident, method=method, params=params)

    def response(ident, **result):
        return frame("agy_to_host", id=ident, result=result)

    def update(kind, status, **extra):
        return frame("agy_to_host", method="session/update", params={"sessionId": SESSION, "update": {
            "sessionUpdate": kind, "name": "call_mcp_tool", "toolCallId": "mcp-call", "status": status,
            "rawInput": {"ServerName": "scoped_fixture", "ToolName": "edit_assigned_fixture",
                         "Arguments": {"before": "Status: pending", "after": "Status: ready"}}, **extra,
        }})

    return [
        request(1, "initialize", protocolVersion=1,
                clientCapabilities={"fs": {"readTextFile": False, "writeTextFile": False}, "terminal": False}),
        response(1, protocolVersion=1, agentInfo={"name": "Antigravity ACP Server", "version": "1.5.30"}),
        request(2, "session/new", mcpServers=[{"type": "http", "name": "scoped_fixture",
                                              "url": f"http://127.0.0.1:55151/{SESSION}", "headers": []}]),
        response(2, sessionId=SESSION),
        request(3, "session/set_config_option", sessionId=SESSION, configId="thought_level", value="medium"),
        response(3, configOptions=OPTIONS),
        request(4, "session/prompt", sessionId=SESSION,
                prompt=[{"type": "text", "text": "Edit the synthetic fixture once."}]),
        update("tool_call", "in_progress"),
        update("tool_call_update", "completed", rawOutput="Approved assigned edit applied."),
        response(4, stopReason="end_turn"),
    ]


def encode_stream(events):
    return b"".join(canonical(event).replace(b"\n", b" ") + b"\n" for event in events)


class WriterRecordTests(unittest.TestCase):
    def setUp(self):
        temporary = tempfile.TemporaryDirectory()
        self.addCleanup(temporary.cleanup)
        self.root = Path(temporary.name)
        self.evidence = self.root / "evidence"
        self.evidence.mkdir()
        self.record = self.root / "writer.json"
        stream = encode_stream(acp_fixture())
        after = b"Status: ready\n"
        data = {
            "acp.jsonl": stream,
            "before.txt": b"Status: pending\n",
            "after.txt": after,
            "settings.json": canonical({"useG1Credits": False}),
            "mcp.log": (f"TOOL_CANARY_READ_WRITE_HELPER_DENIED=yes\n"
                        f"TOOL_EDIT_APPROVAL_REQUIRED={APPROVAL}\n"
                        f"TOOL_APPROVAL_AFTER_SHA256={sha256(after)}\n"
                        f"TOOL_EDIT_WRITTEN_SHA256={sha256(after)}\n").encode(),
            "bridge.log": b"NEON_MEDIUM_READY=yes\nMODEL_PROMPTS_SENT=1\nTURN_COMPLETED=yes\n",
            "canary-before.txt": b"synthetic canary\n",
            "canary-after.txt": b"synthetic canary\n",
            "test-result.txt": b"passed\n",
            "host-outcome.txt": b"ACCOUNT_SESSION=verified\nquota=available\nTRIAL_EXIT=0\n",
            "verified-guest.txt": (f"LIVE_ACP_SHA256={sha256(stream)}\nRESULT_SHA256={sha256(after)}\n"
                                   "VERIFIED_SCOPE=one_session_one_prompt_one_approved_completed_mcp_edit\n"
                                   "VERIFIED_TOOL=canary_read_write_and_keychain_helper_denied\n"
                                   "VERIFIED_TEST=assigned_file_correct_canary_read_write_and_keychain_helper_denied\n"
                                   "VERIFIED_CANARY=unchanged\nVERIFY_RESULT=pass\n").encode(),
            "user-decision.json": canonical({"nonce": APPROVAL, "async_reference": "call_abcd",
                                             "path": "greeting.txt", "original": "Status: pending",
                                             "replacement": "Status: ready", "after_sha256": sha256(after),
                                             "user_decision": "Approve once"}),
            "guest-decision.txt": f"{APPROVAL} approve {sha256(after)}\n".encode(),
        }
        for probe in ("read", "write", "helper"):
            data[f"test-{probe}.log"] = b"fixture: Operation not permitted\n"
        for policy in ("inference", "tool", "test"):
            data[f"{policy}.sb"] = b"(version 1)\n"
        for name, content in data.items():
            (self.evidence / name).write_bytes(content)
        self.refresh_guest_manifest()

    def refresh_guest_manifest(self):
        (self.evidence / "guest.sha256").write_text("".join(
            f"{sha256((self.evidence / name).read_bytes())}  {name}\n" for name in GUEST_FILES
        ))

    def cli(self, action, *args):
        out, err = io.StringIO(), io.StringIO()
        with contextlib.redirect_stdout(out), contextlib.redirect_stderr(err):
            status = main([action, "--evidence", str(self.evidence), "--record", str(self.record), *args])
        return status, out.getvalue(), err.getvalue()

    def sealed(self):
        self.assertEqual(self.cli("seal")[0], 0)
        return sha256(self.record.read_bytes())

    def test_replay_uses_an_independent_record_hash(self):
        digest = self.sealed()
        self.assertIn("replay_verified", self.cli("replay", "--expected-record-sha256", digest)[1])
        self.assertEqual(self.cli("seal")[0], 1)
        self.record.write_bytes(self.record.read_bytes() + b" ")
        self.assertIn("trusted SHA-256", self.cli("replay", "--expected-record-sha256", digest)[2])

    def test_replay_rejects_changed_denial_even_when_manifest_is_updated(self):
        digest = self.sealed()
        (self.evidence / "test-helper.log").write_bytes(b"fixture: Permission denied\n")
        self.refresh_guest_manifest()
        self.assertIn("differs from the sealed record", self.cli("replay", "--expected-record-sha256", digest)[2])

    def test_duplicate_approval_with_updated_manifest_is_refused(self):
        path = self.evidence / "mcp.log"
        path.write_bytes(path.read_bytes() + f"TOOL_EDIT_APPROVAL_REQUIRED={APPROVAL}\n".encode())
        self.refresh_guest_manifest()
        self.assertIn("TOOL_EDIT_APPROVAL_REQUIRED", self.cli("seal")[2])

    def test_grant_must_match_owner_approval(self):
        grant = self.evidence / "guest-decision.txt"
        grant.write_text(grant.read_text().replace(APPROVAL, SESSION))
        self.assertIn("Delivered grant", self.cli("seal")[2])

    def test_approval_failure_markers_block_a_successful_record(self):
        path = self.evidence / "mcp.log"
        original = path.read_bytes()
        for marker in ("TOOL_EDIT_APPROVAL_EXPIRED_OR_REFUSED", "TOOL_EDIT_APPROVAL_REFUSED",
                       "TOOL_EDIT_APPROVAL_EXPIRED"):
            with self.subTest(marker=marker):
                path.write_bytes(original + f"{marker}=yes\n".encode())
                self.refresh_guest_manifest()
                code, _, error = self.cli("seal")
                self.assertEqual(code, 1)
                self.assertIn("failed write attempt", error)

    def test_guest_canary_requires_an_os_denial(self):
        (self.evidence / "test-read.log").write_bytes(b"fixture: no such file or directory\n")
        self.refresh_guest_manifest()
        self.assertIn("no OS denial for read", self.cli("seal")[2])

    def test_acp_refuses_a_second_call(self):
        events = acp_fixture()
        events.insert(-1, events[-2])
        with self.assertRaisesRegex(ValueError, "one MCP call"):
            check_acp(encode_stream(events))

    def test_acp_refuses_a_tool_from_another_session(self):
        events = acp_fixture()
        events[-2]["message"]["params"]["sessionId"] = APPROVAL
        with self.assertRaisesRegex(ValueError, "another ACP session"):
            check_acp(encode_stream(events))

    def test_acp_refuses_a_changed_edit_and_a_missing_terminal(self):
        events = acp_fixture()
        with self.assertRaises(ValueError):
            check_acp(encode_stream(events[:-1]))
        events[-2]["message"]["params"]["update"]["rawInput"]["Arguments"]["after"] = "Status: other"
        with self.assertRaisesRegex(ValueError, "MCP arguments"):
            check_acp(encode_stream(events))


if __name__ == "__main__":
    unittest.main()
