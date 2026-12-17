from concurrent.futures import ThreadPoolExecutor
from copy import deepcopy
from threading import Barrier
import unittest

from acp_callbacks import ScopedFileCallbacks

FIRST = "/checkout/normalize.py"
SECOND = "/checkout/summary.py"
SESSION = "synthetic-session"
BEFORE = "return value.lstrip()\n"
AFTER = "return value.strip()\n"


def approval(path=FIRST, call_id="edit-1", old="lstrip", new="strip"):
    return {
        "sessionId": SESSION,
        "toolCall": {
            "toolCallId": call_id,
            "kind": "edit",
            "_meta": {"x.ai/tool": {"name": "search_replace"}},
            "rawInput": {
                "variant": "SearchReplace",
                "file_path": path,
                "old_string": old,
                "new_string": new,
                "replace_all": False,
            },
        },
        "options": [
            {"optionId": "always", "kind": "allow_always"},
            {"optionId": "once", "kind": "allow_once"},
        ],
    }


class ScopedFileCallbackTests(unittest.TestCase):
    def setUp(self):
        self.files = ScopedFileCallbacks(SESSION, {FIRST: BEFORE, SECOND: "keep\n"})

    def permit(self, params):
        return self.files.handle("session/request_permission", params)

    def write(self, content=AFTER, **overrides):
        params = {"sessionId": SESSION, "path": FIRST, "content": content, **overrides}
        return self.files.handle("fs/write_text_file", params)

    def read(self, **overrides):
        params = {"sessionId": SESSION, "path": FIRST, **overrides}
        return self.files.handle("fs/read_text_file", params)["content"]

    def test_matching_write_consumes_the_approval(self):
        request = approval()
        self.assertEqual(self.permit(request), {"outcome": {"outcome": "selected", "optionId": "once"}})
        self.assertEqual(self.read(), BEFORE)
        self.assertEqual(self.write(), {})
        with self.assertRaisesRegex(PermissionError, "No unused approval"):
            self.write()
        with self.assertRaisesRegex(PermissionError, "already approved"):
            self.permit(request)
        self.assertEqual(self.read(), AFTER)

    def test_write_without_approval_leaves_the_file_untouched(self):
        with self.assertRaisesRegex(PermissionError, "No unused approval"):
            self.write()
        self.assertEqual(self.read(), BEFORE)

    def test_mismatch_does_not_modify_buffer_or_consume_approval(self):
        self.permit(approval())
        for changes in (
            {"content": "different replacement\n"},
            {"content": AFTER + "\n"},
            {"sessionId": "foreign-session"},
            {"path": SECOND},
            {"path": "/checkout/protected.txt"},
        ):
            with self.subTest(changes=changes), self.assertRaises(PermissionError):
                self.write(**changes)
        self.assertEqual(self.read(), BEFORE)
        self.assertEqual(self.read(path=SECOND), "keep\n")
        self.assertEqual(self.write(), {})

    def test_pending_approval_cannot_be_replayed_or_replaced(self):
        self.permit(approval())
        with self.assertRaisesRegex(PermissionError, "already approved"):
            self.permit(approval())
        with self.assertRaisesRegex(PermissionError, "already pending"):
            self.permit(approval(call_id="edit-2", new="rstrip"))
        self.assertEqual(self.write(), {})

    def test_new_approval_uses_current_contents(self):
        self.permit(approval())
        self.write()
        self.permit(approval(call_id="edit-2", old="strip", new="rstrip"))
        with self.assertRaisesRegex(PermissionError, "differs from"):
            self.write()
        self.assertEqual(self.write("return value.rstrip()\n"), {})
        self.assertEqual(self.read(), "return value.rstrip()\n")

    def test_delayed_write_cannot_use_a_new_approval_for_the_same_result(self):
        self.permit(approval())
        self.write()
        self.permit(approval(call_id="edit-2", old="strip", new="lstrip"))
        self.write(BEFORE)

        with self.subTest(step="renewed approval"):
            with self.assertRaisesRegex(PermissionError, "already written in this session"):
                self.permit(approval(call_id="edit-3"))
        with self.subTest(step="delayed original write"):
            with self.assertRaisesRegex(PermissionError, "No unused approval"):
                self.write()
        self.assertEqual(self.read(), BEFORE)

        self.permit(approval(call_id="edit-4", new="rstrip"))
        with self.assertRaisesRegex(PermissionError, "differs from"):
            self.write()
        self.assertEqual(self.write("return value.rstrip()\n"), {})

    def test_written_text_is_tracked_per_path_and_session(self):
        self.permit(approval())
        self.write()
        self.permit(approval(path=SECOND, call_id="edit-2", old="keep", new=AFTER.rstrip("\n")))
        self.assertEqual(self.write(path=SECOND), {})

        fresh_session = "next-session"
        self.files = ScopedFileCallbacks(fresh_session, {FIRST: BEFORE})
        self.permit({**approval(), "sessionId": fresh_session})
        with self.assertRaisesRegex(PermissionError, "outside the active session"):
            self.write()
        self.assertEqual(self.write(sessionId=fresh_session), {})

    def test_close_discards_unused_approvals(self):
        self.permit(approval())
        snapshot = self.files.close()
        snapshot[FIRST] = "local mutation"
        self.assertEqual(self.files.close()[FIRST], BEFORE)
        with self.assertRaisesRegex(PermissionError, "closed"):
            self.write()
        with self.assertRaisesRegex(PermissionError, "closed"):
            self.permit(approval(call_id="edit-2"))

    def test_concurrent_duplicates_cannot_both_succeed(self):
        self.permit(approval())
        ready = Barrier(2)

        def deliver():
            ready.wait(timeout=5)
            try:
                self.write()
            except PermissionError:
                return False
            return True

        with ThreadPoolExecutor(2) as workers:
            replies = [workers.submit(deliver), workers.submit(deliver)]
            self.assertCountEqual([reply.result(timeout=5) for reply in replies], [True, False])
        self.assertEqual(self.read(), AFTER)

    def test_refuses_ambiguous_approval_options(self):
        request = approval()
        for options in (
            [],
            [{"optionId": "once", "kind": "allow_always"}, {"optionId": "once", "kind": "allow_once"}],
            [{"optionId": "first", "kind": "allow_once"}, {"optionId": "second", "kind": "allow_once"}],
        ):
            attempt = deepcopy(request)
            attempt["options"] = options
            with self.subTest(options=options), self.assertRaises(PermissionError):
                self.permit(attempt)
        self.permit(request)
        self.assertEqual(self.write(), {})
