"""Exercise explicit refresh and account-bound snapshots without model calls."""

import json
import os
from pathlib import Path
import re
import subprocess
import sys
import tempfile
import time
import unittest

from test_subscription_watch import Terminal


BINARY = os.environ.get("AGENTS_COLLAB_TEST_BINARY")


@unittest.skipUnless(BINARY, "set the actual CLI path to test Claude refresh")
class ClaudeRefreshTests(unittest.TestCase):
    def setUp(self):
        folder = tempfile.TemporaryDirectory()
        self.addCleanup(folder.cleanup)
        self.root = Path(folder.name).resolve()
        self.snapshot = self.root / "quota.json"
        self.config = self.root / "fixture.json"
        self.env = {
            "PATH": str(self.root),
            "HOME": str(self.root),
            "AGENTS_COLLAB_CODEX_APPLICATIONS_DIR": str(self.root),
            "TERM": "xterm-256color",
            "CLAUDE_CODE_EFFORT_LEVEL": "max",
        }
        auth = {
            "loggedIn": True, "authMethod": "claude.ai", "apiProvider": "firstParty",
            "subscriptionType": "max", "email": "test@example.invalid", "orgId": "test-org",
        }
        self.reset = int(time.time()) + 600
        self.fixture = {
            "auth": auth, "switch_account": False, "model": "claude-haiku-5-5",
            "windows": {"five_hour": 0.25, "seven_day": 0.12}, "rejected": False,
        }
        provider = self.root / "claude"
        provider.write_text(f"#!{sys.executable}\n" + r"""import json
import os
from pathlib import Path
import sys
import time

root = Path(__file__).parent
data = json.loads((root / "fixture.json").read_text())
args = sys.argv[1:]
calls = root / "calls"
with calls.open("a") as f:
    f.write(json.dumps(args) + "\n")
if args == ["auth", "status", "--json"]:
    if data["switch_account"] and (root / "switched").exists():
        data["auth"]["email"] = "other@example.invalid"
    print(json.dumps(data["auth"]))
elif args == ["--version"]:
    print("2.1.335 (Claude Code)")
else:
    assert args[-2:] == ["--", "OK"]
    assert args[args.index("--max-turns") + 1] == "1"
    assert args[args.index("--tools") + 1] == ""
    assert args[args.index("--effort") + 1] == "low"
    assert os.environ["CLAUDE_CODE_EFFORT_LEVEL"] == "low"
    assert "--safe-mode" in args and "--no-session-persistence" in args
    (root / "switched").touch()
    if data.get("wait"):
        for _ in range(100):
            if (root / "release").exists():
                break
            time.sleep(0.05)
    def emit(kind, **fields):
        print(json.dumps(dict(type=kind, session_id="fixture", **fields)))
    emit("system", subtype="init", model=data["model"], tools=[], claude_code_version="2.1.335")
    if data["rejected"]:
        emit("rate_limit_event", rate_limit_info={
            "rateLimitType": "five_hour", "status": "rejected", "resetsAt": data["reset"]
        })
    else:
        emit("rate_limit_event", rate_limit_info={"isUsingOverage": data.get("credits", False), "unifiedWindows": {
            window: {"utilization": fraction, "resetsAt": data["reset"]}
            for window, fraction in data["windows"].items()
        }})
    emit("result", subtype="error" if data["rejected"] else "success",
         is_error=data["rejected"], num_turns=1, modelUsage={data["model"]: {}},
         result="private response sentinel")
    sys.exit(int(data["rejected"]))
""")
        provider.chmod(0o700)
        for other in ("codex", "agy", "grok"):
            stub = self.root / other
            stub.write_text("#!/bin/sh\nexit 1\n")
            stub.chmod(0o700)

    def call(self, *args):
        self.config.write_text(json.dumps(dict(self.fixture, reset=self.reset)))
        return subprocess.run(
            [BINARY, "subscription", *args, "--claude-quota-snapshot", str(self.snapshot)],
            env=self.env, capture_output=True, text=True, timeout=30,
        )

    def read(self):
        return json.loads(self.snapshot.read_text())["windows"]

    def watch(self, *args):
        self.config.write_text(json.dumps(dict(self.fixture, reset=self.reset)))
        return Terminal(self, [
            BINARY, "subscription", "watch", "--claude-quota-snapshot", str(self.snapshot),
            "--refresh-interval", "1", *args,
        ], self.env, rows=47, columns=140)

    def model_calls(self):
        return [json.loads(line) for line in (self.root / "calls").read_text().splitlines()
                if "--print" in line]

    def test_refresh_then_status_and_partial_update(self):
        result = self.call("refresh", "claude")
        self.assertEqual(result.returncode, 0, result.stderr)
        self.assertIn("claude-haiku-5-5: five_hour, seven_day", result.stdout)
        self.assertNotIn("private response sentinel", result.stdout + result.stderr)
        before = self.read()
        calls_before = (self.root / "calls").read_text().splitlines()
        self.assertEqual(len(calls_before), 3)
        self.assertEqual(json.loads(calls_before[1])[5:7], ["--model", "claude-haiku-5-5"])
        report = self.call("status", "--json")
        self.assertEqual(report.returncode, 0, report.stderr)
        claude = next(p for p in json.loads(report.stdout)["data"]["providers"] if p["provider"] == "claude")
        self.assertEqual({r["window"]: r["percentage"]["value"] for r in claude["quota"]["value"]},
                         {"five_hour": 75, "seven_day": 88})
        self.assertEqual([json.loads(line) for line in (self.root / "calls").read_text().splitlines()[3:]],
                         [["auth", "status", "--json"], ["--version"]])
        self.fixture["windows"] = {"five_hour": 0.40}
        self.assertEqual(self.call("refresh", "claude").returncode, 0)
        self.assertEqual(self.read()["seven_day"], before["seven_day"])
        self.assertEqual(self.read()["five_hour"]["used_percentage"], 40)

    def test_refresh_checks_account_again_and_preserves_snapshot(self):
        self.assertEqual(self.call("refresh", "claude").returncode, 0)
        before = self.snapshot.read_bytes()
        (self.root / "switched").unlink()
        self.fixture["switch_account"] = True
        result = self.call("refresh", "claude")
        self.assertEqual(result.returncode, 1)
        self.assertIn("could not be reverified", result.stderr)
        self.assertEqual(self.snapshot.read_bytes(), before)

    def test_refresh_records_valid_rejection_and_rejects_model_substitution(self):
        self.fixture["rejected"] = True
        result = self.call("refresh", "claude")
        self.assertEqual(result.returncode, 0, result.stderr)
        self.assertEqual(self.read()["five_hour"]["used_percentage"], 100)
        before = self.snapshot.read_bytes()
        self.fixture["model"] = "claude-sonnet-5"
        result = self.call("refresh", "claude")
        self.assertEqual(result.returncode, 1)
        self.assertEqual(self.snapshot.read_bytes(), before)

    def test_refresh_refuses_incompatible_destination_before_model_use(self):
        self.snapshot.write_text("invalid snapshot")
        self.snapshot.chmod(0o600)
        result = self.call("refresh", "claude")
        self.assertEqual(result.returncode, 1)
        self.assertEqual((self.root / "calls").read_text().splitlines(),
                         ['["auth", "status", "--json"]'])

    def test_watch_is_passive_until_opted_in_and_shares_a_refresh_lease(self):
        passive = self.watch()
        passive.wait_for(lambda frame: b"5-hour" not in frame and b"Signed in" in frame)
        passive.stop()
        self.assertEqual(self.model_calls(), [])

        self.fixture["wait"] = True
        self.fixture["model"] = "claude-sonnet-5-5"
        active = self.watch("--refresh-claude", self.fixture["model"], "--claude-refresh-interval", "300")
        active.wait_for(lambda frame: b"checking claude-sonnet-5-5" in frame
                        and (self.root / "switched").exists())
        other = self.watch("--refresh-claude")
        other.wait_for(lambda frame: b"next check in 30m" in frame)
        self.assertEqual(len(self.model_calls()), 1)
        (self.root / "release").touch()
        combined = rb"Snapshot observed \d+s ago \| next check in 5m"
        frame = active.wait_for(lambda frame: re.search(combined, frame) and b"88% remaining" in frame)
        self.assertEqual(frame.count(b"Snapshot observed"), 1)
        self.assertLess(frame.index(b"Snapshot observed"), frame.index(b"5-hour"))
        active.size(100, 25)
        compact = rb"\d+s ago \| next 5m"
        active.wait_for(lambda frame: re.search(compact, frame))
        self.assertTrue(any(re.search(compact, row) for row in active.rows()))
        self.assertEqual(self.model_calls()[0][5:7], ["--model", "claude-sonnet-5-5"])
        self.assertEqual(set(self.read()), {"five_hour", "seven_day"})
        active.stop()
        other.stop()

        restarted = self.watch("--refresh-claude", "default")
        restarted.wait_for(lambda frame: b"5-hour" in frame and b"next check in" in frame)
        self.assertEqual(len(self.model_calls()), 1)

    def test_failed_scheduled_attempt_observes_cooldown_after_restart(self):
        self.fixture["windows"] = {}
        watch = self.watch("--refresh-claude", "--claude-refresh-interval", "900")
        watch.wait_for(lambda frame: b"retry in 30m" in frame and b"failed" in frame)
        watch.stop()
        self.assertFalse(self.snapshot.exists())
        restarted = self.watch("--refresh-claude", "--claude-refresh-interval", "900")
        restarted.wait_for(lambda frame: b"next check in" in frame)
        self.assertEqual(len(self.model_calls()), 1)

    def test_schedule_arguments_and_legacy_capability(self):
        for options in (
            ["watch", "--claude-refresh-interval", "900"],
            ["watch", "--refresh-claude", "--claude-refresh-interval", "299"],
            ["status", "--refresh-claude"],
        ):
            with self.subTest(options=options):
                self.assertEqual(self.call(*options).returncode, 2)
        self.assertFalse((self.root / "calls").exists())
        result = subprocess.check_output([BINARY, "backend", "capabilities", "--json"], env=self.env)
        caps = json.loads(result)["data"]
        self.assertNotIn("claude_quota_capture", caps)
        self.assertNotIn("claude_quota_directory_pin", caps)

    def test_watch_pauses_after_claude_reports_usage_credits(self):
        self.fixture["credits"] = True
        watch = self.watch("--refresh-claude")
        watch.wait_for(lambda frame: b"ago | paused (Claude reported usage credits)" in frame)
        self.assertEqual(set(self.read()), {"five_hour", "seven_day"})
        watch.stop()

        self.snapshot.unlink()
        restarted = self.watch("--refresh-claude")
        restarted.wait_for(lambda frame: b"next check in" in frame)
        self.assertEqual(len(self.model_calls()), 1)

    def test_quitting_watch_cancels_its_in_flight_turn(self):
        self.fixture["wait"] = True
        watch = self.watch("--refresh-claude")
        watch.wait_for(lambda frame: b"checking claude-haiku-5-5" in frame
                       and (self.root / "switched").exists())
        # Fill the terminal output before SIGTERM so restoring the screen
        # requires the test to keep reading. A separate descriptor leaves
        # the dashboard's stdout in blocking mode.
        fd = os.open(os.ttyname(watch.slave), os.O_WRONLY | os.O_NOCTTY | os.O_NONBLOCK)
        try:
            for _ in range(16_384):
                try:
                    os.write(fd, b"x" * 64)
                except BlockingIOError:
                    break
            else:
                self.fail("Could not fill the terminal output buffer")
        finally:
            os.close(fd)
        watch.stop()
        self.assertEqual(watch.process.returncode, 0)
        watch.read(0.1)
        self.assertIn(b"\x1b[?1049l", watch.output)
        self.assertFalse(self.snapshot.exists())

        restarted = self.watch("--refresh-claude")
        restarted.wait_for(lambda frame: b"next check in" in frame)
        self.assertEqual(len(self.model_calls()), 1)
