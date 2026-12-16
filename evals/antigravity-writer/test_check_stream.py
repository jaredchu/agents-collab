import hashlib
import json
from pathlib import Path
import subprocess
import sys
import tempfile
import unittest

import check_stream

INVOCATION = "0b7c6a52-3f1d-4e8a-9c2b-5d4e3f2a1b0c"
OTHER = "8087b730-5aa3-4455-9e19-0299453b90e6"
HOST = dict(invocation=INVOCATION, model="synthetic-writer", exit_code=0,
            assignment="writer-1", packet="a" * 64, artifact="b" * 64)
MARKER = "SYNTHETIC-PRIVATE-REPORT"
REPORT = ("Assignment: writer-1\nPacket-SHA256: " + HOST["packet"]
          + "\nArtifact-SHA256: " + HOST["artifact"] + "\nUpdated fixture – " + MARKER)


def step(kind, **fields):
    return {"event": "step_update", "step_update": {
        "step_type": kind, "conversation_id": INVOCATION, **fields,
    }}


def tool(name, index, *, state="DONE", **details):
    info = dict(name=name, parameters={"fixture": True}, output="synthetic output", **details)
    return step("tool", step_index=index, tool_name=name, state=state, tool_info=info)


def fixture():
    return [
        {"event": "init", "conversation_id": INVOCATION,
         "init": {"model": HOST["model"], "permission_mode": "strict"}},
        step("user_input"),
        tool("view_file", 1),
        step("tool", step_index=2, tool_name="replace_file_content", state="ACTIVE"),
        tool("replace_file_content", 2),
        step("agent_response"),
        {"event": "result", "result": {"conversation_id": INVOCATION, "num_turns": 1,
                                      "status": "SUCCESS", "response": REPORT}},
    ]


def encode(events):
    return b"".join(json.dumps(event).encode() + b"\n" for event in events)


class WriterStreamTests(unittest.TestCase):
    def test_success_binds_exact_bytes_and_suppresses_private_data(self):
        for separator in (b"\n", b"\r\n"):
            with self.subTest(separator=separator):
                raw = encode(fixture()).replace(b"\n", separator)
                result = check_stream.check_stream(raw, **HOST)
                self.assertEqual(result, {
                    "status": "offline_stream_verified",
                    "stream_sha256": hashlib.sha256(raw).hexdigest(),
                    "report_sha256": hashlib.sha256(REPORT.encode()).hexdigest(),
                    "completed_tools": 2,
                })
                self.assertNotIn(MARKER, json.dumps(result))

    def test_replay_checks_original_bytes_and_revalidates_host_evidence(self):
        raw = encode(fixture())
        receipt = check_stream.check_stream(raw, **HOST)
        replay = dict(HOST, expected_stream_sha256=receipt["stream_sha256"])
        self.assertEqual(check_stream.check_stream(raw, **replay), receipt)
        for changed in (raw.replace(b"\n", b"\r\n"),
                        raw.replace(b"synthetic output", b"different output"),
                        raw.replace(b"Updated fixture", b"Revised fixture")):
            # Valid fresh captures are not interchangeable with the original.
            check_stream.check_stream(changed, **HOST)
            with self.assertRaisesRegex(ValueError, "retained SHA-256"):
                check_stream.check_stream(changed, **replay)
        for key, value in (("exit_code", 1), ("packet", "c" * 64)):
            with self.subTest(key=key), self.assertRaises(ValueError):
                check_stream.check_stream(raw, **{**replay, key: value})

    def test_rejects_malformed_expected_digest_before_reading_events(self):
        for digest in ("", "a" * 63, "A" * 64, "a" * 64 + " ", "g" * 64, 0):
            with self.subTest(digest=digest), self.assertRaisesRegex(ValueError, "Expected stream SHA-256"):
                check_stream.check_stream(b"invalid JSON\n", **HOST, expected_stream_sha256=digest)

    def test_rejects_conflicting_identity_on_envelopes_and_payloads(self):
        for index in (0, 1, 3, -1):
            for nested in (False, True):
                for field, value in (("model", "other"), ("subagent_info", {})):
                    candidate = fixture()
                    event = candidate[index]
                    target = event[event["event"]] if nested else event
                    target[field] = value
                    with self.subTest(index=index, nested=nested, field=field), self.assertRaises(ValueError):
                        check_stream.check_stream(encode(candidate), **HOST)

    def test_rejects_bad_host_receipts(self):
        cases = [
            ("exit_code", 1), ("exit_code", False), ("model", "other"),
            ("invocation", OTHER), ("invocation", "not-a-uuid"),
            ("assignment", "another"), ("assignment", "two lines\n"),
            ("packet", "b" * 64), ("artifact", "a" * 64),
        ]
        for key, value in cases:
            with self.subTest(key=key, value=value), self.assertRaises(ValueError):
                check_stream.check_stream(encode(fixture()), **{**HOST, key: value})

    def test_rejects_malformed_or_ambiguous_streams(self):
        raw = encode(fixture())
        cases = [b"", b"[]\n", b"\xff\n", b"\n" + raw, raw + b"\n", raw.removesuffix(b"\n"),
                 raw.replace(b'"model":', b'"model": 0, "model":', 1),
                 raw.replace(b'"num_turns": 1', b'"num_turns": NaN')]
        for candidate in cases:
            with self.subTest(candidate=candidate[:45]), self.assertRaises(ValueError):
                check_stream.check_stream(candidate, **HOST)

    def test_rejects_invalid_event_sequences(self):
        valid = fixture()
        conflicting_tool_name = tool("write_to_file", 9)
        conflicting_tool_name["step_update"]["tool_info"]["name"] = "view_file"
        cases = {
            "no init": valid[1:],
            "duplicate init": valid[:1] + valid,
            "no input": valid[:1] + valid[2:],
            "repeated input": valid[:2] + valid[1:],
            "foreign step": valid[:2] + [step("agent_response", conversation_id=OTHER)] + valid[2:],
            "foreign envelope": valid[:2] + [{**valid[2], "conversation_id": OTHER}] + valid[3:],
            "foreign result envelope": valid[:-1] + [{**valid[-1], "conversation_id": OTHER}],
            "unknown step": valid[:2] + [step("checkpoint")] + valid[2:],
            "no edit": valid[:3] + valid[5:],
            "pending edit": valid[:4] + valid[5:],
            "pending tool despite completed edit": valid[:5] + [
                step("tool", step_index=9, tool_name="view_file", state="ACTIVE")
            ] + valid[5:],
            "unexpected tool": valid[:2] + [tool("run_command", 9)] + valid[2:],
            "failed tool": valid[:2] + [tool("view_file", 8, error={"message": MARKER})] + valid[2:],
            "changed tool": valid[:4] + [tool("write_to_file", 2)] + valid[5:],
            "conflicting nested tool name": valid[:5] + [conflicting_tool_name] + valid[5:],
            "reused index": valid[:5] + valid[4:],
            "subagent metadata": valid[:4] + [step("agent_response", subagent_info={})] + valid[4:],
            "conflicting envelope": valid[:2] + [{**valid[2], "result": {}}] + valid[3:],
            "no result": valid[:-1],
            "duplicate result": valid + valid[-1:],
        }
        for name, candidate in cases.items():
            with self.subTest(name=name), self.assertRaises(ValueError):
                check_stream.check_stream(encode(candidate), **HOST)

    def test_rejects_bad_init_and_terminal_fields(self):
        for index, payload, field, value in [
            (0, "init", "model", "different"),
            (0, "init", "conversation_id", OTHER),
            (0, "init", "permission_mode", "default"),
            (-1, "result", "conversation_id", OTHER),
            (-1, "result", "status", "ERROR"),
            (-1, "result", "num_turns", 2),
            (-1, "result", "num_turns", True),
            (-1, "result", "error", MARKER),
            (-1, "result", "response", "Missing identity"),
            (-1, "result", "response", REPORT.split("Updated fixture")[0]),
            (-1, "result", "response", REPORT + "\ud800"),
        ]:
            with self.subTest(field=field, value=value), self.assertRaises(ValueError):
                candidate = fixture()
                candidate[index][payload][field] = value
                check_stream.check_stream(encode(candidate), **HOST)

    def test_rejects_incomplete_completed_tool_details(self):
        cases = [
            ("parameters", None), ("parameters", []), ("parameters", "fixture"),
            ("output", None), ("output", {}), ("output", 1),
        ]
        for key, value in cases:
            with self.subTest(key=key, value=value), self.assertRaises(ValueError):
                candidate = fixture()
                candidate[4]["step_update"]["tool_info"][key] = value
                check_stream.check_stream(encode(candidate), **HOST)
        for key in ("tool_info", "parameters", "output"):
            with self.subTest(missing=key), self.assertRaises(ValueError):
                candidate = fixture()
                update = candidate[4]["step_update"]
                details = update if key == "tool_info" else update["tool_info"]
                del details[key]
                check_stream.check_stream(encode(candidate), **HOST)

    def test_cli_accepts_valid_stream_and_errors_without_disclosing_output(self):
        command = [sys.executable, "-B", str(Path(check_stream.__file__)), "-"]
        for key, value in HOST.items():
            command += ["--" + key.replace("_", "-"), str(value)]
        raw = encode(fixture())
        good = subprocess.run(command, input=raw, capture_output=True, check=True)
        self.assertEqual(json.loads(good.stdout)["status"], "offline_stream_verified")
        replay = command + ["--expected-stream-sha256", json.loads(good.stdout)["stream_sha256"]]
        same = subprocess.run(replay, input=raw, capture_output=True, check=True)
        self.assertEqual(same.stdout, good.stdout)
        changed = subprocess.run(replay, input=raw.replace(b"\n", b"\r\n"), capture_output=True)
        self.assertEqual(changed.returncode, 1)
        self.assertEqual(changed.stdout, b"")
        self.assertNotIn(MARKER.encode(), changed.stderr)
        bad = subprocess.run(command, input=raw + raw, capture_output=True)
        self.assertEqual(bad.returncode, 1)
        self.assertEqual(bad.stdout, b"")
        self.assertNotIn(MARKER.encode(), good.stdout + bad.stderr)

    def test_cli_reads_file_within_size_limit(self):
        raw = encode(fixture())
        with tempfile.TemporaryDirectory() as scratch:
            path = Path(scratch) / "capture.ndjson"
            path.write_bytes(raw)
            command = [sys.executable, "-B", str(Path(check_stream.__file__)), str(path)]
            for key, value in HOST.items():
                command += ["--" + key.replace("_", "-"), str(value)]
            command += ["--expected-stream-sha256", hashlib.sha256(raw).hexdigest()]

            good = subprocess.run(command, capture_output=True, check=True)
            self.assertEqual(json.loads(good.stdout), check_stream.check_stream(raw, **HOST))

            with path.open("ab") as capture:
                capture.truncate(check_stream.MAX_STREAM_BYTES + 1)
            oversized = subprocess.run(command, capture_output=True)
            self.assertEqual(oversized.returncode, 1)
            self.assertEqual(oversized.stdout, b"")
            self.assertIn(b"exceeds the offline size limit", oversized.stderr)


if __name__ == "__main__":
    unittest.main()
