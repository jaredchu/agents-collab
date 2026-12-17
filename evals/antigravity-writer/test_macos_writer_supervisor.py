"""Offline checks for the guest supervisor using an inert client and sidecar."""

import hashlib
import os
from pathlib import Path
import shutil
import signal
import subprocess
import sys
import tempfile
import time
import unittest


RUNTIME = (Path(__file__).resolve().parents[2] /
           "skills/agents-collab/scripts/agy_writer_macos")
CLIENT = """#!/bin/bash
printf '%s\n' "${1:-}" >>"$HOME/account-called"
if [[ -f "$HOME/wait-for-signal" ]]; then
    printf '%d\n' "$$" >"$HOME/client.pid"
    exec /bin/sleep 25
fi
"""
BRIDGE_READY = """#!/bin/bash
if [[ "$1" == verify-bundle ]]; then exit 0; fi
printf '%s\n' 'ACP_SESSION_ID=synthetic' 'ACP_CHILD_PID=100' 'ACP_TOOL_CALL_ID=edit'
"""
BRIDGE = BRIDGE_READY + """printf 'ACP_PROPOSAL_SHA256=%064d\n' 1
exec /bin/sleep 15
"""
SIGNAL_HOOK = """
perl() {
    /usr/bin/perl "$@" || return $?
    if [[ -n "${SIGNAL_AFTER_FILE:-}" && "${4:-}" == "$SIGNAL_AFTER_FILE" ]]; then
        unset SIGNAL_AFTER_FILE
        kill -TERM "$$"
    fi
}
"""
STAGE_FAILURE_HOOK = """
mktemp() {
    if [[ "$2" == "$AGENT_STAGE_PARENT/"* ]]; then
        printf '%s\n' "$UNOWNED_STAGE"
        return 1
    fi
    /usr/bin/mktemp "$@"
}
"""
INTERRUPTED_STAGE_HOOK = """
mktemp() {
    local path
    path=$(/usr/bin/mktemp "$@") || return $?
    if [[ "$2" == "$INTERRUPTED_STAGE_PARENT/"* ]]; then kill -TERM "$$"; fi
    printf '%s\n' "$path"
}
"""
PROBE_BRIDGE = """#!/bin/bash
if [[ "$1" == verify-bundle ]]; then exit 0; fi
set -e
settings_stages="${HOME}/.gemini/antigravity-cli/.agents-collab-writer"
settings_stage=$(find "$settings_stages" -name 'config.*' -type d)
agent_stage=$(find "${HOME}/.gemini/config/agents/.agents-collab-writer" -name 'config.*' -type d)
grep -Fxq '(deny file-link)' "$2"
/usr/bin/sandbox-exec -f "$2" "$1" probe "$settings_stage" "$agent_stage" \
    "${HOME}/.gemini/antigravity-cli/settings.json" "$settings_stages/sibling"
printf '%s\n' 'PRIVATE_STAGES_DENIED=yes'
exit 13
"""


@unittest.skipUnless(sys.platform == "darwin" and shutil.which("xcrun"),
                     "requires the macOS sandbox and Swift toolchain")
class WriterSupervisorTests(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        build = tempfile.TemporaryDirectory()
        cls.addClassCleanup(build.cleanup)
        root = Path(build.name)
        code = root / "sidecar.swift"
        cls.sidecar = root / "sidecar"
        code.write_text("""import Darwin
let args = CommandLine.arguments
if args[1] == "login" || args[1] == "usage" { exit(0) }
if args[1] == "probe" {
    func denied(_ path: String, _ flags: Int32) -> Bool {
        let fd = open(path, flags, 0o600)
        if fd >= 0 { close(fd); return false }
        return errno == EPERM || errno == EACCES
    }
    let settings = open(args[4], O_RDONLY)
    guard settings >= 0 else { exit(8) }
    close(settings)
    guard denied(args[4], O_WRONLY), denied(args[2] + "/prior", O_RDONLY) else { exit(8) }
    for stage in [args[2], args[3], args[5]] {
        guard denied(stage + "/value", O_RDONLY),
              denied(stage + "/value", O_WRONLY),
              denied(stage + "/synthetic-control", O_WRONLY | O_CREAT | O_EXCL) else { exit(9) }
    }
    exit(0)
}
print("MCP_TOOL_LISTENING=yes")
print("FIXTURE_TOOL_PID=" + String(getpid()))
print("TOOL_APPROVAL_AFTER_SHA256=" + String(repeating: "0", count: 64))
print("TOOL_PROPOSAL_COMPLETE=yes")
fflush(stdout)
sleep(15)
""")
        subprocess.run(["xcrun", "swiftc", "-module-cache-path", str(root / "swift-cache"),
                        str(code), "-o", str(cls.sidecar)], check=True, timeout=30)

    def setUp(self):
        area = tempfile.TemporaryDirectory()
        self.addCleanup(area.cleanup)
        self.root = Path(area.name).resolve()
        self.home = self.root / "home"
        self.share = self.root / "share"
        self.work = self.root / "work"
        self.export = self.root / "export"
        self.client = self.root / "client" / "fake-agy"
        self.settings = self.home / ".gemini" / "antigravity-cli" / "settings.json"
        self.agent = self.home / ".gemini" / "config" / "agents" / "agents-collab-scoped-writer.md"
        for folder in (self.share, self.work, self.export, self.client.parent,
                       self.settings.parent, self.agent.parent):
            folder.mkdir(parents=True)
        self.settings.write_bytes(b"original settings\n")
        self.executable(self.client, CLIENT)
        self.executable(self.share / "agy-writer-bridge", BRIDGE)
        self.executable(self.share / "check-quota", "#!/bin/bash\nexit 0\n")
        shutil.copy2(self.sidecar, self.share / "agy-writer-tool")
        for name in ("binding.json", "binding.sha256", "before.txt"):
            (self.share / name).write_text("fixture\n")
        real_script = (RUNTIME / "run.sh").read_text()
        self.pinned = "7cd27f5a70f4ac8987f71f63bd46cea9be4eb02eb7782495dce665c7b37adc11"
        self.assertEqual(real_script.count(self.pinned), 1)
        self.real_script = real_script
        self.script = self.root / "run.sh"
        self.bind_client()

    def bind_client(self):
        self.script.write_text(self.real_script.replace(
            self.pinned, hashlib.sha256(self.client.read_bytes()).hexdigest()))

    @staticmethod
    def executable(path, content):
        path.write_text(content)
        path.chmod(0o700)

    def run_supervisor(self, client=None, signal_after=None, extra_env=None):
        environment = {**os.environ, "HOME": str(self.home)}
        environment.pop("BASH_ENV", None)
        if signal_after:
            hook = self.root / "signal.sh"
            hook.write_text(SIGNAL_HOOK)
            environment.update(BASH_ENV=str(hook), SIGNAL_AFTER_FILE=str(signal_after))
        environment.update(extra_env or {})
        return subprocess.run(
            ["/bin/bash", str(self.script), str(self.share), str(self.export),
             str(client or self.client), str(self.work)],
            env=environment, capture_output=True, text=True, timeout=12,
        )

    def test_preexisting_agent_is_preserved_before_login(self):
        self.agent.write_bytes(b"prior agent\n")
        result = self.run_supervisor()
        self.assertNotEqual(result.returncode, 0)
        self.assertEqual(self.agent.read_bytes(), b"prior agent\n")
        self.assertFalse((self.home / "account-called").exists())

    def test_noncanonical_client_path_is_refused_before_login(self):
        alias = self.root / "alias"
        alias.symlink_to(self.client.parent)
        result = self.run_supervisor(client=alias / self.client.name)
        self.assertNotEqual(result.returncode, 0)
        self.assertFalse((self.home / "account-called").exists())

    def test_symlinked_configuration_parent_is_refused_before_login(self):
        parent = self.agent.parent.parent
        self.agent.parent.rmdir()
        parent.rmdir()
        target = self.root / "other-config"
        target.mkdir()
        parent.symlink_to(target)
        result = self.run_supervisor()
        self.assertNotEqual(result.returncode, 0)
        self.assertFalse((self.home / "account-called").exists())
        self.assertEqual(list(target.iterdir()), [])

    def test_signal_reaps_the_preflight_process(self):
        (self.home / "wait-for-signal").touch()
        client_pid = self.home / "client.pid"
        with subprocess.Popen(
            ["/bin/bash", str(self.script), str(self.share), str(self.export), str(self.client), str(self.work)],
            env={**os.environ, "HOME": str(self.home)}, stdout=subprocess.PIPE, stderr=subprocess.STDOUT,
            text=True,
        ) as process:
            try:
                deadline = time.monotonic() + 5
                while not client_pid.exists() and time.monotonic() < deadline:
                    time.sleep(.03)
                child = int(client_pid.read_text())
                process.send_signal(signal.SIGTERM)
                output, _ = process.communicate(timeout=5)
                self.assertEqual(process.returncode, 143, output)
                with self.assertRaises(ProcessLookupError):
                    os.kill(child, 0)
            finally:
                if process.poll() is None:
                    process.kill()

    def test_signal_after_agent_publication_preserves_configuration(self):
        self.check_interrupted_install(self.agent)

    def test_signal_after_settings_publication_preserves_configuration(self):
        self.check_interrupted_install(self.settings)

    def check_interrupted_install(self, path):
        result = self.run_supervisor(signal_after=path)
        self.assertEqual(result.returncode, 143, result.stdout + result.stderr)
        self.assertIn("TEMPORARY_CONFIG_RESTORED=yes", result.stdout)
        self.assertEqual(self.settings.read_bytes(), b"original settings\n")
        self.assertFalse(self.agent.exists())

    def test_different_acp_and_mcp_digests_never_publish_approval(self):
        result = self.run_supervisor()
        self.assertEqual(result.returncode, 12, result.stdout + result.stderr)
        self.assertIn("ACP_AND_MCP_PROPOSALS_MATCH=no", result.stdout)
        self.assertFalse((self.export / "pending.txt").exists())
        (target,) = self.work.glob("agy-writer.*/target/greeting.txt")
        self.assertEqual(target.read_bytes(), b"fixture\n")

    def test_failed_second_stage_acquisition_preserves_unowned_files(self):
        unowned = self.agent.parent / ".agents-collab-writer" / "preexisting"
        unowned.mkdir(parents=True)
        (unowned / "value").write_text("preexisting value\n")
        (unowned / "replace").write_text("preexisting replacement\n")
        hook = self.root / "stage-failure.sh"
        hook.write_text(STAGE_FAILURE_HOOK)
        result = self.run_supervisor(extra_env={"BASH_ENV": str(hook), "UNOWNED_STAGE": str(unowned),
                                                "AGENT_STAGE_PARENT": str(self.agent.parent)})
        self.assertNotEqual(result.returncode, 0)
        self.assertEqual((unowned / "value").read_text(), "preexisting value\n")
        self.assertEqual((unowned / "replace").read_text(), "preexisting replacement\n")
        self.assertEqual(list((self.settings.parent / ".agents-collab-writer").iterdir()), [])
        self.assertEqual(self.settings.read_bytes(), b"original settings\n")
        self.assertEqual(list(self.work.glob("*/prior-settings.json")), [])

    def test_interruption_tracks_a_successfully_acquired_stage(self):
        hook = self.root / "stage-interruption.sh"
        hook.write_text(INTERRUPTED_STAGE_HOOK)
        for folder in (self.settings.parent, self.agent.parent):
            with self.subTest(folder=folder):
                result = self.run_supervisor(extra_env={
                    "BASH_ENV": str(hook), "INTERRUPTED_STAGE_PARENT": str(folder)})
                self.assertEqual(result.returncode, 143, result.stdout + result.stderr)
                self.assertIn("TEMPORARY_CONFIG_RESTORED=yes", result.stdout)
                for parent in (self.settings.parent, self.agent.parent):
                    self.assertEqual(list((parent / ".agents-collab-writer").iterdir()), [])
                self.assertEqual(self.settings.read_bytes(), b"original settings\n")
                self.assertFalse(self.agent.exists())

    def test_inference_can_read_settings_but_cannot_access_private_stages(self):
        sibling = self.settings.parent / ".agents-collab-writer" / "sibling"
        sibling.mkdir(parents=True)
        (sibling / "value").write_text("another stage's fixture\n")
        shutil.copy2(self.sidecar, self.client)
        self.bind_client()
        self.executable(self.share / "agy-writer-bridge", PROBE_BRIDGE)
        result = self.run_supervisor()
        self.assertIn("PRIVATE_STAGES_DENIED=yes", result.stdout, result.stdout + result.stderr)
        self.assertIn("TEMPORARY_CONFIG_RESTORED=yes", result.stdout)
        self.assertEqual((sibling / "value").read_text(), "another stage's fixture\n")
        self.assertEqual(list((self.settings.parent / ".agents-collab-writer").iterdir()), [sibling])
        self.assertEqual(list(self.work.glob("*/prior-settings.json")), [])

    def test_cancellation_retires_approval_and_stops_the_sidecar_before_the_bridge(self):
        # Outlive both the pending check and the cleanup deadline. A natural
        # exit must not mask a supervisor that fails to stop the bridge.
        bridge = BRIDGE_READY + """trap '' TERM
echo "$$" >"$HOME/bridge.pid"
printf 'ACP_PROPOSAL_SHA256=%064d\n' 0
exec /bin/sleep 35
"""
        self.executable(self.share / "agy-writer-bridge", bridge)
        environment = {**os.environ, "HOME": str(self.home)}
        environment.pop("BASH_ENV", None)
        with subprocess.Popen(
            ["/bin/bash", str(self.script), str(self.share), str(self.export), str(self.client), str(self.work)],
            env=environment, stdout=subprocess.PIPE, stderr=subprocess.STDOUT, text=True,
        ) as process:
            pending = self.export / "pending.txt"
            deadline = time.monotonic() + 5
            while not pending.exists() and process.poll() is None and time.monotonic() < deadline:
                time.sleep(.03)
            try:
                self.assertTrue(pending.exists())
                (run,) = self.work.glob("agy-writer.*")
                tool_log = (run / "receipts/tool.stdout").read_text().splitlines()
                tool_pid = int(next(line.split("=")[1] for line in tool_log if line.startswith("FIXTURE_TOOL_PID=")))
                bridge_pid = int((self.home / "bridge.pid").read_text())
                process.terminate()
                deadline = time.monotonic() + 3
                while pending.exists() and time.monotonic() < deadline:
                    time.sleep(.03)
                self.assertFalse(pending.exists())
                self.assertIsNone(process.poll())
                with self.assertRaises(ProcessLookupError):
                    os.kill(tool_pid, 0)
                os.kill(bridge_pid, 0)
                self.assertEqual((run / "target/greeting.txt").read_bytes(), b"fixture\n")
                self.assertFalse((self.export / "result").exists())
                # Forty quarter-second polls take at least ten seconds, plus
                # process startup, scheduler delays and configuration restore.
                output, _ = process.communicate(timeout=20)
                self.assertEqual(process.returncode, 1, output)
                with self.assertRaises(ProcessLookupError):
                    os.kill(bridge_pid, 0)
                self.assertIn("TEMPORARY_CONFIG_RESTORED=yes", output)
                self.assertEqual(self.settings.read_bytes(), b"original settings\n")
                self.assertFalse(self.agent.exists())
                self.assertFalse((self.export / "result").exists())
            finally:
                if process.poll() is None:
                    process.kill()


if __name__ == "__main__":
    unittest.main()
