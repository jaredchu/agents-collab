import json
import unittest

from test_acp_callbacks import AFTER, BEFORE, FIRST, SECOND, SESSION, approval
from acp_callbacks import ScopedFileCallbacks
from writer_record import digest, encode
from writer_recovery import recovery


def frame(**message):
    return json.dumps({"jsonrpc": "2.0", **message}).encode() + b"\n"


def interrupted_receipts():
    setup = [("initialize", {"protocolVersion": 1}, {"protocolVersion": 1}),
             ("session/new", {}, {"sessionId": SESSION})]
    sent = [frame(id=number, method=method, params=params)
            for number, (method, params, _) in enumerate(setup, 1)]
    received = [frame(id=number, result=result) for number, (_, _, result) in enumerate(setup, 1)]
    sent.append(frame(id=3, method="session/prompt", params={"sessionId": SESSION}))
    granted = {"outcome": {"outcome": "selected", "optionId": "once"}}
    callbacks = [
        ("session/request_permission", approval(), granted),
        ("fs/write_text_file", {"sessionId": SESSION, "path": FIRST, "content": AFTER}, {}),
        ("session/request_permission", approval(path=SECOND, call_id="edit-2"), granted),
    ]
    for number, (method, params, result) in enumerate(callbacks, 1):
        received.append(frame(id=number, method=method, params=params))
        sent.append(frame(id=number, result=result))
    return {
        "baseline.json": encode({FIRST: BEFORE, SECOND: BEFORE}),
        "requests.ndjson": b"".join(sent),
        "events.ndjson": b"".join(received),
        "exit.json": encode({"status": "interrupted", "reaped": True, "returncode": -9, "session": SESSION}),
    }


class WriterRecoveryTests(unittest.TestCase):
    def test_recovers_only_acknowledged_edits_and_revokes_unused_approval(self):
        raw = interrupted_receipts()
        record, buffers = recovery(raw)
        self.assertEqual(buffers, {FIRST: AFTER, SECOND: BEFORE})
        self.assertEqual(record["status"], "interrupted")
        self.assertEqual(record["tests"], "not_run")
        self.assertEqual(record["revoked_unused_approvals"], [3])
        self.assertEqual(record["acknowledged_writes"], [{
            "id": 2, "approval_id": 1, "path": FIRST, "content_sha256": digest(AFTER.encode()),
        }])
        self.assertEqual(record["receipt_sha256"], {name: digest(data) for name, data in raw.items()})

        fresh = ScopedFileCallbacks("fresh-session", buffers)
        write = {"sessionId": "fresh-session", "path": SECOND, "content": AFTER}
        with self.assertRaisesRegex(PermissionError, "outside the active session"):
            fresh.handle("fs/write_text_file", {**write, "sessionId": SESSION})
        with self.assertRaisesRegex(PermissionError, "No unused approval"):
            fresh.handle("fs/write_text_file", write)
        fresh.handle("session/request_permission", {**approval(path=SECOND), "sessionId": "fresh-session"})
        self.assertEqual(fresh.handle("fs/write_text_file", write), {})
        self.assertEqual(fresh.close(), {FIRST: AFTER, SECOND: AFTER})

    def test_excludes_unacknowledged_write_and_keeps_torn_frame_in_receipt_hash(self):
        raw = interrupted_receipts()
        trailing = b'{"jsonrpc":"2.0","id":'
        raw["events.ndjson"] += frame(id=4, method="fs/write_text_file", params={
            "sessionId": SESSION, "path": SECOND, "content": AFTER,
        }) + trailing
        record, buffers = recovery(raw)
        self.assertEqual(buffers, {FIRST: AFTER, SECOND: BEFORE})
        self.assertEqual(record["unacknowledged_callbacks"], 1)
        self.assertEqual(record["unparsed_trailing_bytes"]["events.ndjson"], len(trailing))
        self.assertEqual(record["receipt_sha256"]["events.ndjson"], digest(raw["events.ndjson"]))

    def test_refuses_terminal_prompt_or_unreaped_writer(self):
        raw = interrupted_receipts()
        raw["events.ndjson"] += frame(id=3, result={"stopReason": "end_turn"})
        with self.assertRaisesRegex(ValueError, "prompt already terminal"):
            recovery(raw)

        raw = interrupted_receipts()
        exit_receipt = json.loads(raw["exit.json"])
        raw["exit.json"] = encode({**exit_receipt, "reaped": False})
        with self.assertRaisesRegex(ValueError, "requires a reaped, interrupted writer"):
            recovery(raw)

    def test_refuses_nonmatching_callback_id_or_success_reply(self):
        raw = interrupted_receipts()
        replies = raw["requests.ndjson"].splitlines(keepends=True)
        replies[-2] = frame(id=True, result={})
        with self.assertRaisesRegex(ValueError, "Invalid or unmatched ACP callback replies"):
            recovery({**raw, "requests.ndjson": b"".join(replies)})

        replies[-2] = frame(id=2, result={"different": "text"})
        with self.assertRaisesRegex(ValueError, "ACP callback response differs from replay"):
            recovery({**raw, "requests.ndjson": b"".join(replies)})
