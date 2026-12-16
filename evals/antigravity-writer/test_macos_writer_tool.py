"""Exercise the scoped macOS file tool through its MCP endpoint."""

from concurrent.futures import ThreadPoolExecutor
from hashlib import sha256
from http.client import HTTPConnection
import json
import os
from pathlib import Path
import select
import shutil
import socket
import subprocess
import sys
import tempfile
import time
import unittest
import uuid


RUNTIME = Path(__file__).resolve().parents[2] / "skills/agents-collab/scripts/agy_writer_macos"
PATHS = ("first.txt", "second.txt")
BEFORE = (b"First: pending\n", b"Second: pending\n")
AFTER = (b"First: ready\n", b"Second: ready\n")


@unittest.skipUnless(sys.platform == "darwin" and shutil.which("xcrun"),
                     "requires the macOS sandbox and Swift toolchain")
class WriterToolTests(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        build = tempfile.TemporaryDirectory()
        cls.addClassCleanup(build.cleanup)
        root = Path(build.name).resolve()
        cls.tool = root / "agy-writer-tool"
        subprocess.run(["xcrun", "swiftc", "-module-cache-path", str(root / "swift-cache"),
                        str(RUNTIME / "tool.swift"), "-o", str(cls.tool)], check=True, timeout=30)

    def read_marker(self, tool, log, prefix):
        deadline = time.monotonic() + 8
        while True:
            for line in log.split(b"\n")[:-1]:
                if line.startswith(prefix):
                    return line.removeprefix(prefix).decode()
            remaining = deadline - time.monotonic()
            if remaining <= 0 or not select.select([tool.stdout], [], [], remaining)[0]:
                self.fail(f"Missing {prefix!r} in tool output: {log!r}")
            chunk = os.read(tool.stdout.fileno(), 8192)
            self.assertTrue(chunk, f"Tool exited before reporting {prefix!r}: {log!r}")
            log.extend(chunk)

    @staticmethod
    def send(port, route, payload=None, headers=None, *, method="POST", target=None):
        connection = HTTPConnection("127.0.0.1", port, timeout=8)
        try:
            body = None if payload is None else json.dumps(payload)
            request_headers = {"Content-Type": "application/json", "Accept": "application/json, text/event-stream"}
            request_headers.update(headers or {})
            connection.request(method, target or "/" + route, body, request_headers)
            response = connection.getresponse()
            data = response.read()
            return response.status, json.loads(data) if data else b""
        finally:
            connection.close()

    @staticmethod
    def modern(method, request_id, version="2026-07-28"):
        meta = {"io.modelcontextprotocol/protocolVersion": version,
                "io.modelcontextprotocol/clientCapabilities": {}}
        message = {"jsonrpc": "2.0", "id": request_id, "method": method, "params": {"_meta": meta}}
        return message, {"MCP-Protocol-Version": version, "Mcp-Method": method}

    def preflight(self):
        area = tempfile.TemporaryDirectory()
        self.addCleanup(area.cleanup)
        root = Path(area.name).resolve()
        binding = root / "binding.json"
        binding.write_text(json.dumps({"version": 3, "files": [
            {"path": path, "before": data.decode()} for path, data in zip(PATHS, BEFORE)]}))
        route = str(uuid.uuid4())
        with socket.socket() as reservation:
            reservation.bind(("127.0.0.1", 0))
            port = reservation.getsockname()[1]
        policy = root / "preflight.sb"
        policy.write_text(f'''(version 1)
(allow default)
(deny file-write*)
(deny process-exec)
(allow process-exec (literal "{self.tool}"))
(deny network*)
(allow network-inbound (local tcp "localhost:{port}"))
(allow network-bind (local tcp "localhost:{port}"))
''')
        args = ["/usr/bin/sandbox-exec", "-f", policy, self.tool, str(port), root / "absent-target",
                root / "absent-control", root / "absent-grant", route, "preflight", binding,
                sha256(binding.read_bytes()).hexdigest()]
        tool = subprocess.Popen(args, stdout=subprocess.PIPE, stderr=subprocess.STDOUT)

        def finish():
            if tool.poll() is None:
                tool.terminate()
            try:
                output, _ = tool.communicate(timeout=5)
            except subprocess.TimeoutExpired:
                tool.kill()
                tool.communicate()
                raise
            self.assertNotIn(b"TOOL_EDIT_APPROVAL_REQUIRED", output)
            self.assertEqual(set(root.iterdir()), {binding, policy})

        self.addCleanup(finish)
        self.read_marker(tool, bytearray(), b"MCP_TOOL_LISTENING=")
        return port, route

    def assert_pair_schema(self, tools):
        tool, = tools
        self.assertEqual(tool["name"], "edit_assigned_fixture")
        item = {"type": "object", "required": ["path", "before", "after"],
                "properties": {field: {"type": "string"} for field in ("path", "before", "after")},
                "additionalProperties": False}
        expected = {"type": "object", "required": ["edits"], "additionalProperties": False,
                    "properties": {"edits": {"type": "array", "minItems": 2, "maxItems": 2, "items": item}}}
        self.assertEqual(tool["inputSchema"], expected)

    def test_modern_discover_unrelated_get_and_list(self):
        port, route = self.preflight()
        status, reply = self.send(port, route, *self.modern("server/discover", "d-1"))
        self.assertEqual((status, reply["jsonrpc"], reply["id"]), (200, "2.0", "d-1"))
        result = reply["result"]
        self.assertEqual(result["resultType"], "complete")
        self.assertEqual(result["supportedVersions"], ["2026-07-28"])
        self.assertEqual(result["capabilities"], {"tools": {}})
        self.assertEqual(result["_meta"]["io.modelcontextprotocol/serverInfo"]["name"], "scoped-fixture-tool")
        self.assertEqual(self.send(port, route, method="GET", target="/.well-known/example"), (404, b""))
        self.assertEqual(self.send(port, route, method="GET"), (405, b""))
        message, headers = self.modern("tools/list", 2)
        self.assertEqual(self.send(port, route, message, {**headers, "Origin": "https://example.invalid"}),
                         (403, b""))
        self.assertEqual(self.send(port, route, message, headers, target="/" + route + "/"), (404, b""))
        status, reply = self.send(port, route, message, headers)
        self.assertEqual((status, reply["id"], reply["result"]["resultType"]), (200, 2, "complete"))
        self.assert_pair_schema(reply["result"]["tools"])

    def test_direct_modern_list_and_legacy_handshake(self):
        port, route = self.preflight()
        status, modern = self.send(port, route, *self.modern("tools/list", 1))
        self.assertEqual((status, modern["result"]["resultType"]), (200, "complete"))
        self.assert_pair_schema(modern["result"]["tools"])
        version = "2025-11-25"
        headers = {"MCP-Protocol-Version": version}
        status, reply = self.send(port, route, {"jsonrpc": "2.0", "method": "initialize", "id": 2,
                                               "params": {"protocolVersion": version}})
        self.assertEqual((status, reply["result"]["protocolVersion"]), (200, version))
        self.assertNotIn("resultType", reply["result"])
        note = {"jsonrpc": "2.0", "method": "notifications/initialized"}
        self.assertEqual(self.send(port, route, note, headers), (202, b""))
        status, legacy = self.send(port, route, {"jsonrpc": "2.0", "method": "tools/list", "id": 3}, headers)
        self.assert_pair_schema(legacy["result"]["tools"])
        self.assertEqual((status, legacy["result"]), (200, {"tools": modern["result"]["tools"]}))

    def test_modern_request_errors_preserve_request_id(self):
        port, route = self.preflight()
        for case, code in (("metadata", -32602), ("capabilities", -32602), ("method", -32020),
                           ("version", -32020), ("unsupported", -32022), ("unknown", -32601)):
            with self.subTest(case=case):
                message, headers = self.modern("unknown" if case == "unknown" else "server/discover", case,
                                               "1900-01-01" if case == "unsupported" else "2026-07-28")
                if case == "metadata":
                    message["params"].clear()
                if case == "capabilities":
                    del message["params"]["_meta"]["io.modelcontextprotocol/clientCapabilities"]
                if case == "method":
                    headers["Mcp-Method"] = "tools/list"
                if case == "version":
                    headers.pop("MCP-Protocol-Version")
                status, reply = self.send(port, route, message, headers)
                self.assertEqual(status, 404 if case == "unknown" else 400)
                self.assertEqual((reply["id"], reply["error"]["code"]), (case, code))
                self.assertNotIn("result", reply)
                if case == "unsupported":
                    self.assertEqual(reply["error"]["data"]["supported"], ["2026-07-28"])

    def test_modern_call_requires_name_and_preserves_preflight_refusal(self):
        port, route = self.preflight()
        for index, name in enumerate((None, "wrong", "edit_assigned_fixture")):
            message, headers = self.modern("tools/call", index)
            message["params"].update(name="edit_assigned_fixture", arguments={"edits": [
                {"path": path, "before": before.decode(), "after": after.decode()}
                for path, before, after in zip(PATHS, BEFORE, AFTER)]})
            if name is not None:
                headers["Mcp-Name"] = name
            status, reply = self.send(port, route, message, headers)
            self.assertEqual(reply["id"], index)
            if name != "edit_assigned_fixture":
                self.assertEqual((status, reply["error"]["code"]), (400, -32020))
            else:
                self.assertEqual((status, reply["result"]["resultType"]), (200, "complete"))
                self.assertTrue(reply["result"]["isError"])
                self.assertEqual(reply["result"]["content"][0]["text"], "Edit request refused.")

    def test_modern_request_ids_and_legacy_version_selection(self):
        port, route = self.preflight()
        for bad in (None, True, 1.5, [], {}):
            with self.subTest(bad=bad):
                status, reply = self.send(port, route, *self.modern("tools/list", bad))
                self.assertEqual((status, reply["error"]["code"]), (400, -32600))
        status, reply = self.send(port, route, {"jsonrpc": "2.0", "method": "initialize", "id": 4,
                                               "params": {"protocolVersion": "2026-07-28"}})
        self.assertEqual((status, reply["result"]["protocolVersion"]), (200, "2025-11-25"))
        status, reply = self.send(port, route, *self.modern("ping", "ping-one"))
        self.assertEqual((status, reply["result"]["resultType"]), (200, "complete"))

    def call_tool(self, port, route, after, modern):
        edits = [{"path": path, "before": before.decode(), "after": content.decode()}
                 for path, before, content in zip(PATHS, BEFORE, after)]
        if modern:
            request, headers = self.modern("tools/call", 1)
            headers["Mcp-Name"] = "edit_assigned_fixture"
        else:
            request = {"jsonrpc": "2.0", "id": 1, "method": "tools/call", "params": {}}
            headers = {}
        request["params"].update(name="edit_assigned_fixture", arguments={"edits": edits})
        status, reply = self.send(port, route, request, headers)
        self.assertEqual((status, reply["id"]), (200, 1))
        if modern:
            self.assertEqual(reply["result"]["resultType"], "complete")
        else:
            self.assertNotIn("resultType", reply["result"])
        return reply["result"]

    def run_edit(self, after, *, changed_file=None, limit_writes=False, refuse=False, modern=False):
        area = tempfile.TemporaryDirectory()
        self.addCleanup(area.cleanup)
        root = Path(area.name).resolve()
        target = root / "target"
        target.mkdir()
        for name, before in zip(PATHS, BEFORE):
            (target / name).write_bytes(before)
        canary = root / "canary"
        canary.write_bytes(b"synthetic credential canary\n")
        approval = root / "approve.txt"
        binding = root / "binding.json"
        binding.write_text(json.dumps({"version": 3, "files": [
            {"path": name, "before": before.decode()} for name, before in zip(PATHS, BEFORE)]}))
        binding_hash = sha256(binding.read_bytes()).hexdigest()
        route = str(uuid.uuid4())
        with socket.socket() as reservation:
            reservation.bind(("127.0.0.1", 0))
            port = reservation.getsockname()[1]
        policy = root / "tool.sb"
        policy.write_text(f'''(version 1)
(allow default)
(deny file-read* file-write* (literal "{canary}"))
(deny process-exec)
(allow process-exec (literal "{self.tool}"))
(deny network*)
(allow network-inbound (local tcp "localhost:{port}"))
(allow network-bind (local tcp "localhost:{port}"))
''')
        args = ["/usr/bin/sandbox-exec", "-f", str(policy), str(self.tool), str(port), str(target),
                str(canary), str(approval), route, "live", str(binding), binding_hash]
        if limit_writes:
            # Return a short write or EFBIG to the tool instead of killing it with SIGXFSZ.
            args = ["/bin/bash", "-c", 'trap "" XFSZ; ulimit -f 1 || exit 9; exec "$@"', "tool", *args]
        with subprocess.Popen(args, stdout=subprocess.PIPE, stderr=subprocess.STDOUT) as tool:
            try:
                log = bytearray()
                self.read_marker(tool, log, b"MCP_TOOL_LISTENING=")
                with ThreadPoolExecutor(max_workers=1) as executor:
                    pending = executor.submit(self.call_tool, port, route, after, modern)
                    self.read_marker(tool, log, b"TOOL_PROPOSAL_COMPLETE=")
                    nonce = self.read_marker(tool, log, b"TOOL_EDIT_APPROVAL_REQUIRED=")
                    pair = sha256("".join(sha256(item).hexdigest() + "\n" for item in after).encode()).hexdigest()
                    if refuse:
                        preview = bytes(log).splitlines()
                        start = preview.index(b"TOOL_APPROVAL_AFTER_SHA256=" + pair.encode())
                        end = preview.index(b"TOOL_PROPOSAL_COMPLETE=yes")
                        expected = []
                        for index, content in enumerate(after, 1):
                            expected.append(f"TOOL_PROPOSAL_FILE={index}".encode())
                            expected.extend(b"TOOL_PROPOSAL_HEX=" + content[i:i+32].hex().encode()
                                            for i in range(0, len(content), 32))
                        self.assertEqual(preview[start + 1:end], expected)
                    if changed_file is not None:
                        (target / PATHS[1]).write_bytes(changed_file)
                    staged = approval.with_suffix(".tmp")
                    # A single-file digest never approves a two-file proposal.
                    supplied = sha256(after[0]).hexdigest() if refuse else pair
                    staged.write_text(f"{nonce} approve {supplied} {binding_hash}\n")
                    staged.rename(approval)
                    result = pending.result(timeout=13)
                marker = b"TOOL_EDIT_APPROVAL_REFUSED=" if refuse else b"TOOL_CALL_REFUSED="
                self.assertEqual(self.read_marker(tool, log, marker), "yes")
                if limit_writes:
                    self.assertEqual(tool.wait(timeout=4), 5)
                else:
                    self.assertIsNone(tool.poll())
                self.assertTrue(result["isError"])
                return result["content"][0]["text"], tuple((target / name).read_bytes() for name in PATHS)
            finally:
                if tool.poll() is None:
                    tool.kill()

    def test_pair_preview_and_refusal_of_single_file_digest(self):
        # Split a UTF-8 character across the 32-byte preview frames.
        after = (b"a" * 31 + "€\n".encode(), b"Second: changed\r\n")
        message, files = self.run_edit(after, refuse=True)
        self.assertEqual(message, "Approval missing or invalid.")
        self.assertEqual(files, BEFORE)

    def test_modern_pair_refuses_single_file_digest(self):
        message, files = self.run_edit(AFTER, refuse=True, modern=True)
        self.assertEqual(message, "Approval missing or invalid.")
        self.assertEqual(files, BEFORE)

    def test_approved_edit_reports_a_changed_target(self):
        local_edit = b"Second: updated locally\n"
        message, files = self.run_edit(AFTER, changed_file=local_edit)
        self.assertEqual(message, "Approved edit could not be applied because the assigned files changed or could not be opened.")
        self.assertEqual(files, (BEFORE[0], local_edit))

    def test_approved_edit_reports_a_write_failure_before_the_tool_exits(self):
        after = (AFTER[0], b"x" * 2048 + b"\n")
        message, files = self.run_edit(after, limit_writes=True)
        self.assertEqual(message, "Approved edit failed while writing or verifying the assigned files.")
        self.assertEqual(files[0], AFTER[0])
        self.assertNotEqual(files[1], after[1])


if __name__ == "__main__":
    unittest.main()
