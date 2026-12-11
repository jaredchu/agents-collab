"""Exercise the dashboard through a real terminal with synthetic providers."""

import fcntl
import json
import os
from pathlib import Path
import pty
import re
import select
import signal
import struct
import subprocess
import tempfile
import termios
import time
import unittest

BINARY = os.environ.get("AGENTS_COLLAB_TEST_BINARY")
AGY_HELP = r"""
    --help) printf 'Available subcommands:\n  usage   Show account quota usage\n' >&2 ;;
    'usage --help') printf 'Usage: agy usage [flags]\n\nFlags:\n  --json   Output JSON\n' >&2 ;;
"""
CLEAR_SCREEN = b"\x1b[2J"
CSI = re.compile(rb"\x1b\[[0-?]*[ -/]*[@-~]")
MOVE_TO_LINE = re.compile(rb"\x1b\[\d+;1H")
COLOR = re.compile(rb"\x1b\[(38|48);5;\d+m")


class Terminal:
    def __init__(self, case, command, env, rows=36, columns=110):
        self.master, self.slave = pty.openpty()
        case.addCleanup(os.close, self.master)
        case.addCleanup(os.close, self.slave)
        self.size(rows, columns)
        self.baseline = termios.tcgetattr(self.slave)
        self.output = bytearray()
        self.process = subprocess.Popen(
            command, stdin=self.slave, stdout=self.slave, stderr=self.slave,
            env=env, start_new_session=True,
        )
        case.addCleanup(self.stop)

    def stop(self):
        if self.process.poll() is not None:
            return
        self.process.terminate()
        deadline = time.monotonic() + 3
        while self.process.poll() is None:
            remaining = deadline - time.monotonic()
            if remaining <= 0:
                self.process.kill()
                self.process.wait(3)
                return
            # Keep consuming terminal output so screen restoration can flush.
            self.read(min(remaining, 0.1))

    def size(self, rows, columns):
        fcntl.ioctl(self.slave, termios.TIOCSWINSZ, struct.pack("HHHH", rows, columns, 0, 0))
        if hasattr(self, "process"):
            self.process.send_signal(signal.SIGWINCH)

    def read(self, timeout):
        if select.select([self.master], [], [], timeout)[0]:
            self.output.extend(os.read(self.master, 65536))

    def frame(self):
        return bytes(self.output).rsplit(CLEAR_SCREEN, 1)[-1]

    def rows(self):
        return [CSI.sub(b"", row) for row in MOVE_TO_LINE.split(self.frame())]

    def wait_for(self, condition, timeout=6):
        deadline = time.monotonic() + timeout
        while True:
            frame = CSI.sub(b"", self.frame())
            if b"quit" in frame and condition(frame):
                return frame
            remaining = deadline - time.monotonic()
            if remaining <= 0 or self.process.poll() is not None:
                raise AssertionError(f"Expected dashboard state. Last frame: {frame!r}")
            self.read(min(remaining, 0.1))


@unittest.skipUnless(BINARY, "set the actual CLI path to test its terminal dashboard")
class SubscriptionWatchTests(unittest.TestCase):
    def setUp(self):
        scratch = tempfile.TemporaryDirectory()
        self.addCleanup(scratch.cleanup)
        self.root = Path(scratch.name).resolve()
        self.env = {"HOME": scratch.name, "PATH": scratch.name, "TERM": "xterm-256color",
                    "AGENTS_COLLAB_CODEX_APPLICATIONS_DIR": scratch.name}

    def executable(self, name, program):
        path = self.root / name
        path.write_text("#!/bin/sh\n" + program)
        path.chmod(0o700)

    def watch(self, *args):
        return [str(Path(BINARY).resolve()), "subscription", "watch", *args]

    def assert_restored(self, terminal):
        deadline = time.monotonic() + 3
        while terminal.process.poll() is None and time.monotonic() < deadline:
            terminal.read(0.1)
        self.assertEqual(terminal.process.poll(), 0)
        terminal.read(0.2)
        self.assertIn(b"\x1b[?1049h", terminal.output)
        self.assertIn(b"\x1b[?1049l", terminal.output)
        self.assertIn(b"\x1b[?25h", terminal.output)
        self.assertEqual(termios.tcgetattr(terminal.slave), terminal.baseline)

    def test_interactive_arguments_and_redirected_output(self):
        self.executable("codex", 'echo called > "$HOME/provider-started"')
        for args in [("--interval", "0"), ("--interval", "-1"), ("--json",), ("--record", "/record")]:
            with self.subTest(args=args):
                result = subprocess.run(self.watch(*args), env=self.env, capture_output=True, timeout=5)
                self.assertEqual(result.returncode, 2)
                self.assertEqual(result.stdout, b"")
        result = subprocess.run(self.watch(), env=self.env, capture_output=True, timeout=5)
        self.assertEqual(result.returncode, 1)
        self.assertIn(b"use subscription status", result.stderr)
        self.assertFalse((self.root / "provider-started").exists())

    def test_refreshes_without_overlap_and_marks_stale_values_until_recovery(self):
        self.executable("claude", r'''
case "$*" in
    --version) printf '2.1.332 (Claude Code)\n'; exit ;;
    'auth status --json') ;;
    *) exit 99 ;;
esac
count=0
if [ -r "$HOME/claude-checks" ]; then read -r count < "$HOME/claude-checks"; fi
count=$((count+1))
printf '%s\n' "$count" > "$HOME/claude-checks"
case "$count" in
    1) printf '%s\n' '{"loggedIn":true,"authMethod":"claude.ai","subscriptionType":"max","email":"private@example.invalid"}' ;;
    2) printf 'private-diagnostic-sentinel\n' >&2; exit 7 ;;
    *) printf '%s\n' '{"loggedIn":false}'; exit 1 ;;
esac
''')
        self.executable("grok", r'''
case "$*" in
    '--no-auto-update --version') printf 'grok 1.0.96 (d7d7ffad0170) [stable]\n'; exit ;;
    'agent --no-leader stdio') ;;
    *) exit 99 ;;
esac
read_id() {
    IFS= read -r request || exit 99
    id=${request#*\"id\":}
    id=${id%%[!0-9]*}
    [ -n "$id" ] || exit 99
}
read_id
printf '{"jsonrpc":"2.0","id":%s,"result":{"protocolVersion":1}}\n' "$id"
read_id
while [ ! -f "$HOME/release-grok" ]; do /bin/sleep 0.05; done
if [ ! -f "$HOME/grok-signed-in" ]; then
    : > "$HOME/grok-signed-in"
    printf '{"jsonrpc":"2.0","id":%s,"result":{"subscription_tier":"SuperGrok","config":{"creditUsagePercent":25}}}\n' "$id"
    IFS= read -r unexpected && exit 99
    exit 0
fi
printf '{"jsonrpc":"2.0","id":%s,"error":{"code":-32000,"message":"Authentication required","data":"Authentication required to fetch billing data"}}\n' "$id"
IFS= read -r unexpected && exit 99
exit 7
''')
        terminal = Terminal(self, self.watch("--refresh-interval", "1"), self.env)
        first = terminal.wait_for(lambda f: re.search(rb"Claude +Signed in \| Max", f)
                                  and re.search(rb"Grok Build +Checking", f))
        self.assertNotIn(b"Checked", first)
        time.sleep(1.2)
        self.assertEqual((self.root / "claude-checks").read_text().strip(), "1")
        (self.root / "release-grok").touch()

        signed_in = terminal.wait_for(lambda f: b"75% remaining" in f)
        self.assertIn(b"Signed in | SuperGrok", signed_in)
        stale = terminal.wait_for(lambda f: b"Account stale (" in f and b"Signed in | Max" in f)
        self.assertIn(b"claude.auth_status (exit 7)", stale)
        self.assertIn(b"Manual: Claude Code /usage", stale)
        self.assertIn(b"Grok Build", stale)
        self.assertNotIn(b"Cursor CLI", stale)
        recovered = terminal.wait_for(lambda f: b"Signed out | Plan unknown" in f and b"Signed out | Plan n/a" in f
                                      and b"Account stale (" not in f and b"Stale (" not in f
                                      and b"grok.billing (exit nonzero)" in f)
        self.assertNotIn(b"Max", recovered)
        self.assertNotIn(b"SuperGrok", recovered)
        self.assertNotIn(b"75% remaining", recovered)

        terminal.size(8, 42)
        narrow = terminal.wait_for(lambda f: b"Up/Down scroll" in f)
        self.assertNotIn(b"Antigravity", narrow)
        os.write(terminal.master, b"\x1b[B" * 20)
        terminal.wait_for(lambda f: b"Antigravity" in f)
        self.assertNotIn(b"private@example.invalid", terminal.output)
        self.assertNotIn(b"private-diagnostic-sentinel", terminal.output)
        os.write(terminal.master, b"\x03")
        self.assert_restored(terminal)

    def test_quota_colors_and_responsive_panels(self):
        self.env["AGS_TEST_CLI"] = str(Path(BINARY).resolve())
        self.executable("agy", r'''
case "$*" in
    --version) printf '1.5.22\n' ;;
''' + AGY_HELP + r'''
    '--settings '*)
        [ -t 0 ] && [ -t 1 ] || exit 99
        printf '%s\n' '{"product":"antigravity","email":"private-agy@example.invalid","plan_tier":"Pro"}' |
            "$AGS_TEST_CLI" subscription agy-statusline || exit 99
        IFS= read -r sent_prompt && exit 99
        exit 0 ;;
    'usage --json')
        /bin/cat <<'JSON'
{"status":"SUCCESS","num_turns":0,"command":{"name":"usage","data":{"groups":[{"buckets":[
    {"id":"gemini-weekly","window":"weekly","remaining_fraction":0.83,"reset_time":"2030-01-02T18:00:00Z"},
    {"id":"gemini-5h","window":"5h","remaining_fraction":0.22,"reset_time":"2030-01-02T17:00:00Z"},
    {"id":"3p-weekly","window":"weekly","remaining_fraction":0.04}]}]}}}
JSON
        ;;
    *) exit 99 ;;
esac
''')
        terminal = Terminal(self, self.watch(), self.env)
        frame = terminal.wait_for(lambda f: b"Last refresh" in f and b"83% remaining" in f)
        self.assertIn(b"Signed in | Google AI Pro", frame)
        self.assertNotIn(b"private-agy@example.invalid", terminal.output)
        self.assertTrue(any(b"Codex" in row and b"Antigravity" in row for row in terminal.rows()))
        for value, color in ((83, 114), (22, 221), (4, 210)):
            meter = f"\x1b[38;5;{color}m\x1b[1m{value}% remaining".encode()
            self.assertIn(meter, terminal.frame())
        self.assertIn(b"Claude + GPT models", terminal.frame())

        agy_rows = [row.decode().split("│")[2].strip()
                    for row in terminal.rows() if row.count("│".encode()) == 3]
        quota_lines = [i for i, row in enumerate(agy_rows) if "% remaining" in row]
        self.assertEqual(len(quota_lines), 3)
        self.assertEqual(agy_rows[quota_lines[0] - 1], "")
        for current, following in zip(quota_lines, quota_lines[1:]):
            self.assertIn("━", agy_rows[current + 1])
            meter_lines = agy_rows[current + 1:following - 1]
            self.assertTrue(all(meter_lines))
            self.assertIn("Reset ", " ".join(meter_lines))
            self.assertEqual(agy_rows[following - 1], "")

        terminal.size(36, 80)
        terminal.wait_for(lambda f: "┬".encode() in f and "┼".encode() in f and b"83% remaining" in f)
        title = next(row.decode() for row in terminal.rows() if b"Codex" in row and b"Antigravity" in row)
        self.assertRegex(title, r"^│ Codex.* │ Antigravity.* │$")

        terminal.size(36, 70)
        terminal.wait_for(lambda f: f.count("├".encode()) == 3 and "┬".encode() not in f
                          and b"83% remaining" in f)
        self.assertFalse(any(b"Codex" in row and b"Antigravity" in row for row in terminal.rows()))
        terminal.size(80, 30)
        terminal.wait_for(lambda f: any(b"Signed in | Google AI Pro" in row and b"Antigravity" not in row
                                        for row in terminal.rows()))
        sign_in = next(row.decode() for row in terminal.rows() if b"Signed in | Google AI Pro" in row)
        self.assertEqual(sign_in, "│ Signed in | Google AI Pro │")
        os.write(terminal.master, b"q")
        self.assert_restored(terminal)

        mono = Terminal(self, self.watch("--agy-gemini-only"), dict(self.env, NO_COLOR="1"))
        mono.wait_for(lambda f: b"Last refresh" in f and b"83% remaining" in f)
        self.assertIsNone(COLOR.search(mono.output))
        self.assertNotIn(b"4% remaining", mono.frame())
        self.assertNotIn(b"Claude + GPT models", mono.frame())
        os.write(mono.master, b"q")
        self.assert_restored(mono)

    def test_agy_usage_pauses_after_an_unexpected_model_session(self):
        self.executable("claude", r'''
case "$*" in
    --version) printf 'refresh\n' >> "$HOME/claude-refreshes"; printf '2.1.332 (Claude Code)\n' ;;
    'auth status --json') printf '%s\n' '{"loggedIn":false,"authMethod":"none"}'; exit 1 ;;
    *) exit 99 ;;
esac
''')
        self.executable("agy", r'''
case "$*" in
    --version) exit 1 ;;
''' + AGY_HELP + r'''
    'usage --json')
        printf 'attempt\n' >> "$HOME/agy-attempts"
        printf '%s\n' '{"status":"SUCCESS","num_turns":1,"conversation_id":"private-session","response":"private-response"}'
        ;;
    *) printf 'unexpected\n' >> "$HOME/agy-attempts"; exit 99 ;;
esac
''')
        terminal = Terminal(self, self.watch("--interval", "1"), self.env, columns=150)
        terminal.wait_for(lambda f: b"Last refresh" in f and b"Paused" in f)
        refreshes = self.root / "claude-refreshes"
        frame = terminal.wait_for(lambda f: b"Last refresh" in f and b"Paused" in f
                                  and refreshes.read_text().count("refresh\n") >= 2)
        self.assertIn(b"unexpected model activity", frame)
        self.assertNotIn(b"private-session", terminal.output)
        self.assertNotIn(b"private-response", terminal.output)
        self.assertEqual((self.root / "agy-attempts").read_text(), "attempt\n")
        os.write(terminal.master, b"q")
        self.assert_restored(terminal)

    def test_agy_account_probe_reaps_a_stalled_terminal_and_keeps_v1_compatible(self):
        self.env["AGS_TEST_CLI"] = str(Path(BINARY).resolve())
        self.executable("agy", r'''
case "$*" in
    --version) printf '1.5.22\n' ;;
''' + AGY_HELP + r'''
    'usage --json')
        printf '%s\n' '{"status":"SUCCESS","num_turns":0,"command":{"name":"usage","data":{"groups":[{"buckets":[{"id":"gemini-weekly","window":"weekly","remaining_fraction":0.83,"reset_time":"2030-01-02T18:00:00Z"}]}]}}}' ;;
    '--settings '*)
        trap '' HUP
        printf '%s\n' "$$" > "$HOME/agy-account.pid"
        printf '%s\n' '{"product":"antigravity","email":"private-agy@example.invalid"}' |
            "$AGS_TEST_CLI" subscription agy-statusline || exit 99
        /bin/sleep 3
        printf '%s\n' '{"product":"antigravity","email":"private-agy@example.invalid","plan_tier":"Pro"}' |
            "$AGS_TEST_CLI" subscription agy-statusline || exit 99
        /bin/sleep 30 ;;
    *) exit 99 ;;
esac
''')
        command = [str(Path(BINARY).resolve()), "subscription", "status", "--json"]
        pid_file = self.root / "agy-account.pid"
        for legacy in (True, False):
            args = command + (["--schema-version", "1"] if legacy else [])
            result = subprocess.run(args, env=self.env, timeout=8, capture_output=True, check=True)
            data = json.loads(result.stdout)
            agy = next(row for row in data["data"]["providers"] if row["provider"] == "antigravity")
            self.assertEqual(agy["quota"]["state"], "observed")
            self.assertNotIn(b"private-agy@example.invalid", result.stdout + result.stderr)
            if legacy:
                self.assertFalse(pid_file.exists())
                self.assertEqual(agy["authentication"]["state"], "unknown")
            else:
                self.assertEqual(agy["authentication"]["value"], {"status": "signed_in"})
                self.assertEqual(agy["plan"]["value"], "Google AI Pro")
                with self.assertRaises(ProcessLookupError):
                    os.kill(int(pid_file.read_text()), 0)

    def test_claude_quota_snapshot_flows_from_statusline_into_reports(self):
        self.executable("claude", r'''
case "$*" in
    --version) printf '2.1.332 (Claude Code)\n' ;;
    'auth status --json')
        printf '%s\n' '{"loggedIn":true,"authMethod":"claude.ai","apiProvider":"firstParty","subscriptionType":"max","email":"fixture@example.invalid","orgId":"fixture"}' ;;
    *) exit 99 ;;
esac
''')
        binary = str(Path(BINARY).resolve())
        snapshot = ["--claude-quota-snapshot", str(self.root / "claude.json")]
        now = int(time.time())
        payload = {"session_id": "private-test-session", "cost": {"total_api_duration_ms": 400},
                   "rate_limits": {"five_hour": {"used_percentage": 34, "resets_at": now + 3600},
                                   "seven_day": {"used_percentage": 17, "resets_at": now + 7200}}}
        capture = subprocess.run([binary, "subscription", "claude-statusline", *snapshot],
                                 env=self.env, input=json.dumps(payload).encode(), capture_output=True, check=True)
        self.assertEqual(capture.stdout, b"")

        def quota(*args):
            report = subprocess.check_output([binary, "subscription", "status", "--json", *args],
                                             env=self.env, timeout=6)
            return next(row["quota"] for row in json.loads(report)["data"]["providers"]
                        if row["provider"] == "claude")

        selector = self.root / ".config/agents-collab/backend.json"
        self.assertEqual(quota()["state"], "unsupported")
        selector.parent.mkdir(parents=True)
        config = {"version": 1, "mode": "cli", "binary": binary, "claude_quota_snapshot": snapshot[-1]}
        selector.write_text(json.dumps(config))
        default = quota()
        self.assertEqual(default["source"], "claude.status_line")
        self.assertEqual([row["percentage"] for row in default["value"]],
                         [{"basis": "remaining", "value": 66}, {"basis": "remaining", "value": 83}])
        self.assertTrue(all(row["observed_at_unix"] >= now for row in default["value"]))
        human = subprocess.check_output([binary, "subscription", "status"], env=self.env, timeout=6)
        self.assertIn(b"66% remaining", human)
        self.assertNotIn(b"34% used", human)
        terminal = Terminal(self, self.watch(), self.env)
        terminal.wait_for(lambda f: b"66% remaining" in f and b"Snapshot observed" in f)
        self.assertNotIn(b"private-test-session", terminal.output)
        os.write(terminal.master, b"q")
        self.assert_restored(terminal)

        override = ["--claude-quota-snapshot", str(self.root / "other.json")]
        payload["rate_limits"]["five_hour"]["used_percentage"] = 62
        subprocess.run([binary, "subscription", "claude-statusline", *override],
                       env=self.env, input=json.dumps(payload).encode(), capture_output=True, check=True)
        self.assertEqual([row["percentage"]["value"] for row in quota(*override)["value"]], [38, 83])
        terminal = Terminal(self, self.watch(*override), self.env)
        frame = terminal.wait_for(lambda f: b"38% remaining" in f and b"Snapshot observed" in f)
        self.assertNotIn(b"66% remaining", frame)
        os.write(terminal.master, b"q")
        self.assert_restored(terminal)

        for action in ("claude-statusline", "claude-stream"):
            attempted = subprocess.run([binary, "subscription", action], env=self.env,
                                       input=json.dumps(payload).encode(), capture_output=True, timeout=6)
            self.assertEqual(attempted.returncode, 2)
            self.assertIn(b"requires --claude-quota-snapshot FILE", attempted.stderr)
        self.assertEqual(quota(), default)
        selector.write_text('{"bad":')
        self.assertEqual(quota()["state"], "unsupported")
        self.assertEqual([row["percentage"]["value"] for row in quota(*override)["value"]], [38, 83])

        alias = self.root / "alias"
        alias.symlink_to(self.root, target_is_directory=True)
        selector.write_text(json.dumps(dict(config, claude_quota_snapshot=str(alias / "claude.json"))))
        self.assertEqual(quota()["state"], "unsupported")
        terminal = Terminal(self, self.watch(), self.env)
        frame = terminal.wait_for(lambda f: b"Manual: Claude Code /usage" in f)
        self.assertNotIn(b"66% remaining", frame)
        os.write(terminal.master, b"q")
        self.assert_restored(terminal)

        shared = self.root / "shared"
        shared.mkdir()
        shared.chmod(0o755)
        shared_file = shared / "claude.json"
        shared_file.write_bytes(Path(snapshot[-1]).read_bytes())
        shared_file.chmod(0o600)
        selector.write_text(json.dumps(dict(config, claude_quota_snapshot=str(shared_file))))
        self.assertEqual(quota()["state"], "unsupported")

    def prepare_interactive_claude_snapshot(self):
        self.executable("claude", r'''
case "$*" in
    --version) printf '2.1.332 (Claude Code)\n' ;;
    'auth status --json') /bin/cat "$HOME/claude-auth.json" ;;
    *) exit 99 ;;
esac
''')
        self.set_claude_account("first@example.invalid", "first-workspace", "max")
        snapshot = self.root / "claude.json"
        self.assertEqual(self.capture_interactive_claude(snapshot).returncode, 0)
        return snapshot

    def set_claude_account(self, email, organization, plan):
        account_file = self.root / "claude-auth.json"
        replacement = account_file.with_suffix(".next")
        replacement.write_text(json.dumps({
            "loggedIn": True, "authMethod": "claude.ai", "apiProvider": "firstParty",
            "subscriptionType": plan, "email": email, "orgId": organization,
        }))
        replacement.replace(account_file)

    def capture_interactive_claude(self, snapshot, used=34):
        reset = int(time.time()) + 3600
        payload = {
            "session_id": "fixture", "cost": {"total_api_duration_ms": 500},
            "rate_limits": {
                "five_hour": {"used_percentage": used, "resets_at": reset},
                "seven_day": {"used_percentage": 17, "resets_at": reset},
            },
        }
        return subprocess.run(
            [BINARY, "subscription", "claude-statusline", "--claude-quota-snapshot", str(snapshot)],
            input=json.dumps(payload).encode(), env=self.env, capture_output=True, timeout=6,
        )

    def test_claude_status_hides_interactive_quota_after_account_switch(self):
        snapshot = self.prepare_interactive_claude_snapshot()
        command = [BINARY, "subscription", "status", "--json", "--claude-quota-snapshot"]

        def quota(path=snapshot, env=self.env):
            output = subprocess.check_output([*command, str(path)], env=env, timeout=6)
            return next(row["quota"] for row in json.loads(output)["data"]["providers"]
                        if row["provider"] == "claude")

        self.assertEqual([row["percentage"]["value"] for row in quota()["value"]], [66, 83])
        original = snapshot.read_bytes()
        self.assertNotIn(b"first@example.invalid", original)
        self.assertNotIn(b"first-workspace", original)
        self.set_claude_account("first@example.invalid", "second-workspace", "max")
        self.assertEqual(quota(), {"state": "unknown", "reason": "not_applicable",
                                   "source": "claude.status_line"})
        rejected = self.capture_interactive_claude(snapshot, used=5)
        self.assertNotEqual(rejected.returncode, 0)
        self.assertEqual(snapshot.read_bytes(), original)

        second_snapshot = self.root / "second-claude.json"
        self.assertEqual(self.capture_interactive_claude(second_snapshot, used=5).returncode, 0)
        self.assertEqual([row["percentage"]["value"] for row in quota(second_snapshot)["value"]],
                         [95, 83])
        self.assertEqual(quota(second_snapshot, dict(self.env, ANTHROPIC_API_KEY="fixture"))["reason"],
                         "not_applicable")

        legacy = self.root / "unbound-claude.json"
        previous_format = json.loads(original)
        previous_format.pop("interactive_account")
        legacy.write_text(json.dumps(previous_format))
        legacy.chmod(0o600)
        self.assertEqual(quota(legacy)["reason"], "not_reported")
        self.assertNotIn("value", quota(legacy))
        self.assertNotEqual(self.capture_interactive_claude(legacy).returncode, 0)
        self.assertEqual(json.loads(legacy.read_bytes()), previous_format)

    def test_claude_watch_clears_interactive_quota_at_first_refresh_after_account_switch(self):
        snapshot = self.prepare_interactive_claude_snapshot()
        terminal = Terminal(self, self.watch("--refresh-interval", "1", "--claude-quota-snapshot",
                                             str(snapshot)), self.env)
        terminal.wait_for(lambda f: b"66% remaining" in f and b"83% remaining" in f
                          and b"Last refresh" in f)
        self.set_claude_account("second@example.invalid", "first-workspace", "pro")
        frame = terminal.wait_for(lambda f: b"Signed in | Pro" in f and b"Last refresh" in f)
        self.assertIn(b"Not applicable", frame)
        self.assertNotIn(b"66% remaining", frame)
        self.assertNotIn(b"83% remaining", frame)
        os.write(terminal.master, b"q")
        self.assert_restored(terminal)

    def test_claude_delegation_preserves_the_last_envelope_and_binds_quota(self):
        self.executable("claude", r'''
case "$*" in
    --version) exit 1 ;;
    'auth status --json')
        read -r account < "$HOME/account"
        if [ -f "$HOME/switch-account" ]; then printf 'account-two\n' > "$HOME/account"; fi
        printf '{"loggedIn":true,"authMethod":"claude.ai","apiProvider":"firstParty","subscriptionType":"max","email":"%s@example.invalid","orgId":"fixture-org"}\n' "$account" ;;
    *) exit 99 ;;
esac
''')
        account = self.root / "account"
        account.write_text("account-one\n")
        binary = str(Path(BINARY).resolve())
        snapshot = self.root / "delegate.json"
        options = ["--claude-quota-snapshot", str(snapshot)]
        collect = [binary, "subscription", "claude-stream", *options]
        status = [binary, "subscription", "status", "--json", *options]
        now = int(time.time())
        boot = {"type": "system", "subtype": "init", "session_id": "private-session",
                "claude_code_version": "2.1.334"}
        rate = {"type": "rate_limit_event", "session_id": "private-session",
                "rate_limit_info": {"unifiedWindows": {
                    "five_hour": {"utilization": 0.25, "resetsAt": now + 600},
                    "seven_day": {"utilization": 0, "resetsAt": now + 1200},
                    "seven_day_overage_included": {"utilization": 0.99, "resetsAt": now + 1200}}}}
        unrelated = dict(rate, session_id="other-session")
        early = {"type": "result", "session_id": "private-session", "result": "previous"}
        last = (b'{ "type": "result", "session_id":"private-session",'
                b' "is_error":false, "result":"  exact\\ntext  " }\r\n')
        stream = b"".join(json.dumps(event).encode() + b"\n" for event in (boot, early, rate, unrelated)) + last
        captured = subprocess.run(collect, input=stream, env=self.env, capture_output=True, check=True)
        self.assertEqual(captured.stdout, last)
        self.assertEqual(captured.stderr, b"")
        snapshot_bytes = snapshot.read_bytes()
        self.assertEqual(json.loads(snapshot_bytes)["delegation"]["cli_version"], "2.1.334")
        self.assertNotIn(b"account-one", snapshot_bytes)
        self.assertNotIn(b"fixture-org", snapshot_bytes)
        self.assertNotIn(b"private-session", snapshot_bytes)
        report = next(row for row in json.loads(subprocess.check_output(status, env=self.env))["data"]["providers"]
                      if row["provider"] == "claude")
        self.assertEqual(report["quota"]["source"], "claude.delegate_stream")
        self.assertEqual({row["window"]: row["percentage"]["value"] for row in report["quota"]["value"]},
                         {"five_hour": 75, "seven_day": 100})

        account.write_text("account-two\n")
        blocked = subprocess.run(collect, input=stream, env=self.env, capture_output=True, check=True)
        self.assertEqual(blocked.stdout, last)
        self.assertIn(b"could not update", blocked.stderr)
        self.assertEqual(snapshot.read_bytes(), snapshot_bytes)
        other = next(row for row in json.loads(subprocess.check_output(status, env=self.env))["data"]["providers"]
                     if row["provider"] == "claude")
        self.assertEqual(other["quota"]["reason"], "not_applicable")

        account.write_text("account-one\n")
        different_rate = dict(rate, rate_limit_info={"unifiedWindows": {
            "five_hour": {"utilization": 0.5, "resetsAt": now + 600}}})
        prefix = b"".join(json.dumps(event).encode() + b"\n" for event in (boot, different_rate))
        with snapshot.with_name(snapshot.name + ".lock").open("r+b") as lock:
            fcntl.flock(lock, fcntl.LOCK_EX | fcntl.LOCK_NB)
            started = time.monotonic()
            busy = subprocess.run(collect, input=prefix + last, env=self.env,
                                  capture_output=True, timeout=10, check=True)
            self.assertGreaterEqual(time.monotonic() - started, 2)
            self.assertEqual(busy.stdout, last)
            self.assertEqual(busy.stderr, b"warning: the private Claude delegation quota snapshot is busy\n")
            self.assertEqual(snapshot.read_bytes(), snapshot_bytes)

        second_init = json.dumps(dict(boot, session_id="other-session")).encode() + b"\n"
        oversized = (b'{"type":"result","session_id":"other-session","result":"'
                     + b"x" * (16 * 1024 * 1024) + b'"}\n')
        for label, tail in (("truncated", last + b'{"type":"result"'),
                            ("conflicting init", second_init + last),
                            ("oversized", oversized + last),
                            ("malformed", b'{"type":"result"\n' + last)):
            with self.subTest(invalid_event=label):
                rejected = subprocess.run(collect, input=prefix + tail,
                                          env=self.env, capture_output=True, timeout=6)
                self.assertEqual((rejected.returncode, rejected.stdout), (1, b""))
                self.assertEqual(snapshot.read_bytes(), snapshot_bytes)

        switch = self.root / "switch-account"
        switch.touch()
        switched = subprocess.run(collect, input=stream, env=self.env, capture_output=True, check=True)
        self.assertEqual(switched.stdout, last)
        self.assertIn(b"same eligible account", switched.stderr)
        switch.unlink()
        account.write_text("account-one\n")
        for name in ("ANTHROPIC_API_KEY", "ANTHROPIC_BASE_URL", "CLAUDE_CODE_OAUTH_TOKEN", "CLAUDE_CODE_USE_VERTEX"):
            with self.subTest(override=name):
                override_env = dict(self.env, **{name: "fixture"})
                refused = subprocess.run(collect, input=stream, env=override_env,
                                         capture_output=True, check=True)
                self.assertEqual(refused.stdout, last)
                self.assertIn(b"same eligible account", refused.stderr)
                report = json.loads(subprocess.check_output(status, env=override_env))["data"]["providers"]
                quota = next(row["quota"] for row in report if row["provider"] == "claude")
                self.assertEqual(quota["reason"], "not_applicable")
                self.assertEqual(quota["source"], "claude.delegate_stream")
        terminal = Terminal(self, self.watch(*options), dict(self.env, ANTHROPIC_BASE_URL="fixture"))
        frame = terminal.wait_for(lambda f: re.search(rb"Quota +Not applicable", f))
        self.assertNotIn(b"75% remaining", frame)
        os.write(terminal.master, b"q")
        self.assert_restored(terminal)
        self.assertEqual(snapshot.read_bytes(), snapshot_bytes)

        statusline = [binary, "subscription", "claude-statusline"]
        callback = json.dumps({"session_id": "fixture", "cost": {"total_api_duration_ms": 500},
                               "rate_limits": {"five_hour": {"used_percentage": 13, "resets_at": now + 600}}}).encode()
        refused = subprocess.run([*statusline, *options], env=self.env, input=callback, capture_output=True)
        self.assertEqual(refused.returncode, 1)
        self.assertEqual(snapshot.read_bytes(), snapshot_bytes)
        interactive = self.root / "interactive.json"
        subprocess.run([*statusline, *options[:-1], str(interactive)], env=self.env, input=callback, check=True)
        original = interactive.read_bytes()
        refused = subprocess.run([*collect[:-1], str(interactive)], env=self.env, input=stream,
                                 capture_output=True, check=True)
        self.assertEqual(refused.stdout, last)
        self.assertIn(b"could not update", refused.stderr)
        self.assertEqual(interactive.read_bytes(), original)

        from concurrent.futures import ThreadPoolExecutor

        account.write_text("account-one\n")
        parallel_path = self.root / "parallel.json"
        parallel_collect = [*collect[:-1], str(parallel_path)]

        def write_window(window):
            partial = dict(rate, rate_limit_info={"unifiedWindows": {
                window: rate["rate_limit_info"]["unifiedWindows"][window]}})
            sample = b"".join(json.dumps(event).encode() + b"\n" for event in (boot, partial)) + last
            return subprocess.run(parallel_collect, input=sample, env=self.env, capture_output=True, check=True)

        with ThreadPoolExecutor(max_workers=2) as pool:
            for result in pool.map(write_window, ("five_hour", "seven_day")):
                self.assertEqual(result.stdout, last)
                self.assertEqual(result.stderr, b"")
        saved = json.loads(parallel_path.read_text())
        self.assertEqual(set(saved["windows"]), {"five_hour", "seven_day"})

        boot.pop("claude_code_version")
        unversioned = b"".join(json.dumps(event).encode() + b"\n"
                              for event in (boot, different_rate)) + last
        updated = subprocess.run(collect, input=unversioned, env=self.env,
                                 capture_output=True, check=True)
        self.assertEqual((updated.stdout, updated.stderr), (last, b""))
        saved = json.loads(snapshot.read_bytes())
        self.assertEqual(saved["delegation"]["cli_version"], "")
        self.assertEqual(saved["windows"]["five_hour"]["used_percentage"], 50.0)
        self.assertEqual(set(saved["windows"]), {"five_hour", "seven_day"})
        report = next(row for row in json.loads(subprocess.check_output(status, env=self.env))["data"]["providers"]
                      if row["provider"] == "claude")
        self.assertEqual(report["version"]["reason"], "exit_nonzero")
        self.assertEqual({row["window"]: row["percentage"]["value"] for row in report["quota"]["value"]},
                         {"five_hour": 50, "seven_day": 100})

    def test_claude_rejection_updates_the_matching_quota_without_utilization(self):
        self.executable("claude", r'''
case "$*" in
    --version) printf '2.1.334 (Claude Code)\n' ;;
    'auth status --json')
        printf '%s\n' '{"loggedIn":true,"authMethod":"claude.ai","apiProvider":"firstParty","subscriptionType":"max","email":"fixture@example.invalid","orgId":"fixture"}' ;;
    *) exit 99 ;;
esac
''')
        binary = str(Path(BINARY).resolve())
        snapshot = self.root / "limit.json"
        option = ["--claude-quota-snapshot", str(snapshot)]
        collect = [binary, "subscription", "claude-stream", *option]
        reset = int(time.time()) + 1200
        boot = {"type": "system", "subtype": "init", "session_id": "fixture"}
        rate = {"type": "rate_limit_event", "session_id": "fixture", "rate_limit_info": {
            "unifiedWindows": {
                "five_hour": {"utilization": 0.99, "resetsAt": reset},
                "seven_day": {"utilization": 0.32, "resetsAt": reset},
            }
        }}
        terminal = b'{"type":"result","session_id":"fixture","is_error":true,"result":"limit"}\n'

        def capture(info):
            stream = b"".join(json.dumps(event).encode() + b"\n"
                              for event in (boot, dict(rate, rate_limit_info=info))) + terminal
            result = subprocess.run(collect, input=stream, env=self.env, capture_output=True,
                                    check=True, timeout=6)
            self.assertEqual((result.stdout, result.stderr), (terminal, b""))

        capture(rate["rate_limit_info"])
        capture(dict(rate["rate_limit_info"], status="rejected",
                     rateLimitType="five_hour", resetsAt=reset))
        report = json.loads(subprocess.check_output([binary, "subscription", "status", "--json", *option],
                                                    env=self.env, timeout=6))
        quota = next(row["quota"] for row in report["data"]["providers"] if row["provider"] == "claude")
        self.assertEqual({row["window"]: row["percentage"]["value"] for row in quota["value"]},
                         {"five_hour": 0, "seven_day": 68})

        dashboard = Terminal(self, self.watch(*option), self.env, columns=150)
        dashboard.wait_for(lambda frame: b"Last refresh" in frame)
        self.assertTrue(any(re.search(rb"Claude subscription / 5-hour\s+0% remaining", row)
                            for row in dashboard.rows()))
        os.write(dashboard.master, b"q")
        self.assert_restored(dashboard)

    def test_claude_collector_requires_a_matching_initialization(self):
        binary = str(Path(BINARY).resolve())
        snapshot = self.root / "unverified.json"
        args = [binary, "subscription", "claude-stream", "--claude-quota-snapshot", str(snapshot)]
        init = b'{"type":"system","subtype":"init","session_id":"A","claude_code_version":"2.1.332"}\n'
        assistant = b'{"type":"assistant","session_id":"A","message":{}}\n'
        foreign = b'{"type":"result","session_id":"B","subtype":"success","result":"foreign"}\n'
        matching = foreign.replace(b'"B"', b'"A"')
        for stream in (matching, assistant + foreign, foreign + init + matching, init + foreign + matching):
            with self.subTest(stream=stream):
                rejected = subprocess.run(args, env=self.env, input=stream, capture_output=True, timeout=6)
                self.assertEqual((rejected.returncode, rejected.stdout), (1, b""))
                self.assertIn(b"no intact terminal result", rejected.stderr)
        accepted = subprocess.run(args, env=self.env, input=init + matching,
                                  capture_output=True, timeout=6, check=True)
        self.assertEqual(accepted.stdout, matching)
        self.assertFalse(snapshot.exists())

    def test_claude_pins_snapshot_directory_before_authentication(self):
        self.executable("claude", r'''
case "$*" in
    --version) printf '2.1.332 (Claude Code)\n' ;;
    'auth status --json')
        if [ -f "$HOME/rename" ]; then
            /bin/rm "$HOME/rename"
            /bin/mv "$HOME/private" "$HOME/original"
            /bin/ln -s "$HOME/alternate" "$HOME/private"
        fi
        printf '%s\n' '{"loggedIn":true,"authMethod":"claude.ai","apiProvider":"firstParty","subscriptionType":"max","email":"fixture@example.invalid","orgId":"fixture"}' ;;
    *) exit 99 ;;
esac
''')
        binary = str(Path(BINARY).resolve())
        private, alternate, original = (self.root / name for name in ("private", "alternate", "original"))
        switch = self.root / "rename"
        now = int(time.time())
        for folder, used in ((private, 34), (alternate, 62)):
            folder.mkdir(mode=0o700)
            payload = {"session_id": "fixture", "cost": {"total_api_duration_ms": 500},
                       "rate_limits": {"five_hour": {"used_percentage": used, "resets_at": now + 600}}}
            subprocess.run([binary, "subscription", "claude-statusline", "--claude-quota-snapshot",
                            str(folder / "quota.json")], env=self.env, input=json.dumps(payload).encode(), check=True)
        selector = self.root / ".config/agents-collab/backend.json"
        selector.parent.mkdir(parents=True)
        selector.write_text(json.dumps({"version": 1, "mode": "cli", "binary": binary,
                                        "claude_quota_snapshot": str(private / "quota.json")}))
        switch.touch()
        status = subprocess.check_output([binary, "subscription", "status", "--json"], env=self.env)
        quota = next(row["quota"] for row in json.loads(status)["data"]["providers"] if row["provider"] == "claude")
        self.assertEqual(quota["value"][0]["percentage"]["value"], 66)
        private.unlink()
        original.rename(private)

        parent = private.stat()
        target = "delegate.json"
        capture = [binary, "subscription", "claude-stream", "--claude-quota-snapshot",
                   str(private / target), "--claude-quota-directory-id", f"{parent.st_dev}:{parent.st_ino}"]
        end = b'{"type":"result","session_id":"fixture","result":"exact"}\n'
        stream = (b'{"type":"system","subtype":"init","session_id":"fixture","claude_code_version":"2.1.332"}\n'
                  + json.dumps({"type": "rate_limit_event", "session_id": "fixture", "rate_limit_info": {
                      "rateLimitType": "five_hour", "utilization": 0.34, "resetsAt": now + 600}}).encode()
                  + b"\n" + end)
        switch.touch()
        result = subprocess.run(capture, env=self.env, input=stream, capture_output=True, check=True)
        self.assertEqual(result.stdout, end)
        self.assertEqual(result.stderr, b"")
        self.assertTrue((original / target).is_file())
        self.assertFalse((alternate / target).exists())

        private.unlink()
        private.mkdir(mode=0o700)
        result = subprocess.run(capture, env=self.env, input=stream, capture_output=True, check=True)
        self.assertEqual(result.stdout, end)
        self.assertIn(b"could not update", result.stderr)
        self.assertFalse((private / target).exists())

    def test_exit_cancels_and_reaps_an_active_probe(self):
        self.executable("claude", r'''
case "$*" in
    --version) printf '2.1.332 (Claude Code)\n'; exit ;;
    'auth status --json') ;;
    *) exit 99 ;;
esac
printf '%s\n' "$$" > "$HOME/probe.pid"
while :; do /bin/sleep 1; done
''')
        pid_file = self.root / "probe.pid"
        for exit_method in ("Ctrl+C", "SIGTERM"):
            with self.subTest(exit_method=exit_method):
                if pid_file.exists():
                    pid_file.unlink()
                terminal = Terminal(self, self.watch(), self.env)
                terminal.wait_for(lambda f: b"Checking providers" in f and pid_file.exists() and pid_file.stat().st_size)
                probe_pid = int(pid_file.read_text())
                if exit_method == "Ctrl+C":
                    os.write(terminal.master, b"\x03")
                else:
                    terminal.process.terminate()
                self.assert_restored(terminal)
                with self.assertRaises(ProcessLookupError):
                    os.kill(probe_pid, 0)


if __name__ == "__main__":
    unittest.main()
