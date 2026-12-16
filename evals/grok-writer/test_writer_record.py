import json
import unittest

from writer_record import BASELINE, RECEIPTS, TURNS, encode, replay


def host_exchange(request_ids, response_ids=None, *, callback=None):
    session_id = "synthetic"
    session = {"sessionId": session_id, "models": {"currentModelId": "local-acp-fixture"}}
    init = {"protocolVersion": 1}
    exchange = [
        ("initialize", {**init, "clientCapabilities": {
            "fs": {"readTextFile": True, "writeTextFile": True}, "terminal": False}}, init),
        ("session/new", {"cwd": "/synthetic/checkout", "mcpServers": []}, session),
    ]
    raw = {
        RECEIPTS + "init.json": encode(init),
        RECEIPTS + "session.json": encode(session),
        "checkout/normalize.py": BASELINE.encode(),
    }
    for phase, name, stop in TURNS:
        terminal = {"stopReason": stop, "_meta": {"sessionId": session_id}}
        prompt = [{"type": "text", "text": f"Run the synthetic {phase}."}]
        exchange.append(("session/prompt", {"sessionId": session_id, "prompt": prompt}, terminal))
        raw[RECEIPTS + name] = encode(terminal)
    requests = [{"id": request_id, "method": method, "params": params}
                for request_id, (method, params, _) in zip(request_ids, exchange)]
    ids = request_ids if response_ids is None else response_ids
    responses = [{"id": request_id, "result": result} for request_id, (_, _, result) in zip(ids, exchange)]
    if callback is not None:
        callback_id, reply_id = callback
        responses.insert(2, {"id": callback_id, "method": "fs/read_text_file",
                             "params": {"sessionId": session_id, "path": "/synthetic/checkout/normalize.py"}})
        requests.insert(3, {"id": reply_id, "result": {"content": BASELINE}})
    for filename, messages in (("requests.ndjson", requests), ("events.ndjson", responses)):
        raw[RECEIPTS + filename] = "\n".join(
            json.dumps({"jsonrpc": "2.0", **message}) for message in messages
        ).encode()
    return raw


class WriterRecordTests(unittest.TestCase):
    def test_duplicate_prompt_ids_are_refused(self):
        raw = host_exchange([1, 2, 3, 3, 5, 6])
        with self.assertRaisesRegex(ValueError, "ACP host request IDs must be unique"):
            replay(raw, {})

    def test_invalid_host_request_ids_are_refused(self):
        for invalid in (None, True, 3.0, []):
            with self.subTest(request_id=invalid):
                raw = host_exchange([1, 2, invalid, 4, 5, 6])
                with self.assertRaisesRegex(ValueError, "Invalid ACP host request ID"):
                    replay(raw, {})

    def test_terminal_id_type_must_match_the_request(self):
        raw = host_exchange([1, 2, 3, 4, 5, 6], [1, 2, 3.0, 4, 5, 6])
        with self.assertRaisesRegex(ValueError, "ACP request sequence differs"):
            replay(raw, {})

    def test_callback_request_and_reply_reject_invalid_id_types(self):
        for callback_ids in ((1, True), (True, 1), (1, 1.0), (None, None), ([], [])):
            with self.subTest(callback_ids=callback_ids):
                raw = host_exchange([1, 2, 3, 4, 5, 6], callback=callback_ids)
                with self.assertRaisesRegex(ValueError, "Invalid ACP callback request or reply ID"):
                    replay(raw, {})

    def test_callback_reply_id_must_match_the_request(self):
        for reply_id in ("1", 2):
            with self.subTest(reply_id=reply_id):
                raw = host_exchange([1, 2, 3, 4, 5, 6], callback=(1, reply_id))
                with self.assertRaisesRegex(ValueError, "ACP callback replies are missing, delayed or duplicated"):
                    replay(raw, {})
