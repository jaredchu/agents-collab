"""Carry an approved Grok proposal through a credential-free ACP file session."""
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
import hashlib
import json
import os
import secrets
import select
import subprocess
import sys
from threading import Lock, Thread
import time

import grok_writer
import install_backend as safe

MODEL = "agents-collab-local"
LIMIT = 1024 * 1024
TIMEOUT = 60


def encode(value):
    return json.dumps(value, ensure_ascii=False, separators=(",", ":")).encode("utf-8")


def approved_proposal(raw, binding, baseline, approvals):
    provider = safe.strict_json(raw)
    if (not isinstance(provider, dict) or provider.get("type") != "result" or provider.get("subtype") != "success"
            or provider.get("stopReason") != "end_turn" or provider.get("is_error") is not False
            or type(provider.get("num_turns")) is not int or provider["num_turns"] != 1
            or provider.get("sessionId") != binding["session"]):
        raise ValueError("ACP requires a completed authenticated proposal")
    if not isinstance(provider.get("requestId"), str) or not provider["requestId"]:
        raise ValueError("ACP requires an authenticated inference request ID")
    models, usage = provider.get("modelUsage"), provider.get("usage")
    if (not isinstance(models, dict) or set(models) not in ({"grok-4.7"}, {"grok-4.7-build"})
            or not isinstance(usage, dict) or not all(type(usage.get(k)) is int and usage[k] > 0
                                                      for k in ("input_tokens", "output_tokens"))):
        raise ValueError("ACP requires a receipt from the qualified authenticated inference model")
    proposal = safe.strict_json(provider["result"])
    if (not isinstance(proposal, dict) or set(proposal) != {"assignment", "packet", "artifact", "files"}
            or any(proposal[key] != binding[key] for key in ("assignment", "packet", "artifact"))
            or not isinstance(proposal["files"], list) or not proposal["files"]):
        raise ValueError("ACP proposal differs from its frozen binding")
    changes = {}
    for row in proposal["files"]:
        if not isinstance(row, dict) or set(row) != {"path", "content"}:
            raise ValueError("Invalid ACP replacement")
        path, content = row["path"], row["content"]
        if (not isinstance(path, str) or path not in baseline or path in changes
                or not isinstance(content, str) or not content or "\0" in content
                or not baseline[path] or content == baseline[path] or len(content.encode("utf-8")) > 4096):
            raise ValueError("ACP replacement must change an assigned nonempty UTF-8 file")
        changes[path] = content
    if approvals != {path: safe.digest(content.encode("utf-8")) for path, content in changes.items()}:
        raise ValueError("ACP requires host approval for the exact proposal bytes")
    return changes


class Relay(ThreadingHTTPServer):
    """A loopback-only tool sequence. Requests can never initiate provider calls."""
    daemon_threads = True

    def __init__(self, token):
        super().__init__(("127.0.0.1", 0), Handler)
        self.token = token
        self.operations = []
        self.lock = Lock()
        self.step = 0

    def handle_error(self, request, client_address):
        if isinstance(sys.exc_info()[1], (BrokenPipeError, ConnectionResetError)):
            return
        super().handle_error(request, client_address)

    def plan(self, operations):
        with self.lock:
            if self.step != len(self.operations):
                raise ValueError("ACP relay did not consume its previous plan")
            self.operations = operations
            self.step = 0

    def response(self, request):
        if request.get("model") != MODEL:
            raise ValueError("Unexpected ACP relay model")
        tools = {tool["function"]["name"] for tool in request.get("tools", [])}
        with self.lock:
            if tools == {"session_title"}:
                name, arguments, call_id = "session_title", {"title": "Approved file edits"}, "writer-title"
            elif self.step < len(self.operations):
                name, arguments = self.operations[self.step]
                if name not in tools:
                    raise ValueError("ACP relay did not receive the required file tool")
                self.step += 1
                call_id = f"writer-step-{self.step}"
            else:
                return {"role": "assistant", "content": "Approved file sequence finished."}
        return {"role": "assistant", "tool_calls": [{"id": call_id, "type": "function",
                 "function": {"name": name, "arguments": json.dumps(arguments)}}]}


class Handler(BaseHTTPRequestHandler):
    def setup(self):
        self.request.settimeout(5)
        super().setup()

    def log_message(self, *args):
        pass

    def respond(self, body, media="application/json"):
        self.send_response(200)
        self.send_header("Content-Type", media)
        self.send_header("Content-Length", str(len(body)))
        self.end_headers()
        self.wfile.write(body)

    def do_GET(self):
        if self.path != "/v1/models":
            self.send_error(404)
            return
        self.respond(encode({"object": "list", "data": [{"id": MODEL, "object": "model"}]}))

    def do_POST(self):
        if self.path != "/v1/chat/completions" or not secrets.compare_digest(
                self.headers.get("Authorization", "").encode(), f"Bearer {self.server.token}".encode()):
            self.send_error(403)
            return
        try:
            length = int(self.headers.get("Content-Length", "0"))
            if not 0 < length <= LIMIT:
                raise ValueError("Invalid ACP relay request size")
            request = safe.strict_json(self.rfile.read(length))
            message = self.server.response(request)
        except (AttributeError, KeyError, TypeError, ValueError):
            self.send_error(400)
            return
        tool = "tool_calls" in message
        finish = "tool_calls" if tool else "stop"
        base = {"id": "chatcmpl-acp-files", "created": 1, "model": MODEL}
        if request.get("stream") is not True:
            self.respond(encode({**base, "object": "chat.completion",
                                 "choices": [{"index": 0, "message": message, "finish_reason": finish}]}))
            return
        if tool:
            message["tool_calls"][0]["index"] = 0
        chunks = [{**base, "object": "chat.completion.chunk", "choices": [choice]} for choice in (
            {"index": 0, "delta": message, "finish_reason": None},
            {"index": 0, "delta": {}, "finish_reason": finish},
        )]
        self.respond(b"".join(b"data: " + encode(chunk) + b"\n\n" for chunk in chunks) + b"data: [DONE]\n\n",
                     "text/event-stream")


def read_tool(path):
    return "read_file", {"target_file": path}


def edit_tool(path, old, new):
    return "search_replace", {"file_path": path, "old_string": old, "new_string": new, "replace_all": False}


class PeerClosed(ValueError):
    """EOF between frames, not a timeout, invalid callback or partial line."""


class Interrupted(ValueError):
    def __init__(self, witness):
        super().__init__("ACP child killed during the file turn; completion is blocked")
        self.witness = witness


class Conversation:
    def __init__(self, child, trace, workspace, baseline, changes):
        self.child, self.trace, self.workspace = child, trace, workspace
        self.pending = b""
        self.id = 0
        self.trace_size = 0
        self.trace_hash = hashlib.sha256()
        self.excluded_sessions = ()
        self.session = None
        self.canary = str(workspace.parent.parent / "outside-scope" / "credential-canary.txt")
        self.callbacks = []
        self.callback_ids = set()
        self.tool_ids = set()
        self.files = {str(workspace / path): content for path, content in baseline.items()}
        self.changes = {str(workspace / path): content for path, content in changes.items()}
        self.read_before = set()
        self.pending_approvals = {}
        self.written = set()
        self.read_back = set()
        self.expected = []
        self.file_turn = False
        self.file_operations = []
        for name in sorted(changes):
            path = str(workspace / name)
            old, new = baseline[name], changes[name]
            self.file_operations.extend((read_tool(path), edit_tool(path, old, new), read_tool(path)))

    def log(self, direction, frame):
        raw = encode({"direction": direction, "frame": frame}) + b"\n"
        self.trace_size += len(raw)
        if self.trace_size > LIMIT:
            raise ValueError("ACP transcript exceeded its limit")
        self.trace_hash.update(raw)
        self.trace.write(raw)
        self.trace.flush()

    def send(self, message):
        frame = {"jsonrpc": "2.0", **message}
        self.log("sent", frame)
        pending = memoryview(encode(frame) + b"\n")
        while pending:
            delay = self.deadline - time.monotonic()
            if delay <= 0 or not select.select([], [self.child.stdin], [], delay)[1]:
                raise ValueError("ACP request timed out")
            try:
                pending = pending[os.write(self.child.stdin.fileno(), pending):]
            except BlockingIOError:
                continue
        return frame

    def receive(self, deadline):
        while b"\n" not in self.pending:
            delay = deadline - time.monotonic()
            if delay <= 0 or not select.select([self.child.stdout], [], [], delay)[0]:
                raise ValueError("ACP response timed out")
            data = os.read(self.child.stdout.fileno(), 16384)
            if not data:
                if self.pending:
                    raise ValueError("Grok exited with a partial ACP frame")
                raise PeerClosed("Grok exited before a complete ACP response")
            self.pending += data
            if len(self.pending) > LIMIT:
                raise ValueError("ACP frame exceeded its limit")
        line, self.pending = self.pending.split(b"\n", 1)
        frame = safe.strict_json(line)
        if not isinstance(frame, dict) or frame.get("jsonrpc") != "2.0":
            raise ValueError("Invalid ACP envelope")
        self.log("received", frame)
        return frame

    def callback(self, frame):
        params = frame.get("params")
        if not isinstance(params, dict) or params.get("sessionId") != self.session:
            raise ValueError("ACP callback crossed the active session boundary")
        key = frame.get("id")
        if type(key) not in (int, str) or key in self.callback_ids or (not self.file_turn and not self.expected):
            raise ValueError("Invalid, duplicate or unexpected ACP callback")
        self.callback_ids.add(key)
        method = frame.get("method")
        if self.file_turn:
            reply = self.file_callback(method, params)
        else:
            phase, path, content, replacement = self.expected[0]
            if phase == "deny" and method == "fs/read_text_file" and params.get("path") == path:
                reply = {"error": {"code": -32602, "message": "Path outside approved ACP scope"}}
            elif phase == "deny-edit" and method == "session/request_permission":
                self.permission(params, path, content, replacement)
                reply = {"result": {"outcome": {"outcome": "cancelled"}}}
            else:
                raise ValueError("Unexpected ACP callback during the denial controls")
            self.expected.pop(0)
        self.callbacks.append({"request": frame, "reply": self.send({"id": key, **reply})})

    def file_callback(self, method, params):
        path = params.get("path")
        if method == "session/request_permission":
            tool = params.get("toolCall")
            raw = tool.get("rawInput") if isinstance(tool, dict) else None
            path = raw.get("file_path") if isinstance(raw, dict) else None
        if not isinstance(path, str) or path not in self.changes:
            raise ValueError("ACP callback is outside the exact approved file paths")
        content = self.files[path]
        if method == "fs/read_text_file":
            if (params.get("line") is not None and
                    (type(params["line"]) is not int or params["line"] != 1)) or params.get("limit") is not None:
                raise ValueError("ACP writer requires a full-file read")
            (self.read_back if path in self.written else self.read_before).add(path)
            return {"result": {"content": content}}
        if method == "fs/write_text_file":
            approved = self.pending_approvals.get(path)
            if approved is None or params.get("content") != approved:
                raise ValueError("ACP write differs from the one-time approval")
            self.files[path] = params["content"]
            del self.pending_approvals[path]
            self.written.add(path)
            return {"result": {}}
        if (method != "session/request_permission" or path not in self.read_before
                or path in self.pending_approvals or path in self.written):
            raise ValueError("Unexpected ACP callback or replayed approval")
        self.permission(params, path, content, self.changes[path])
        options = params.get("options", [])
        if not isinstance(options, list) or any(
                not isinstance(option, dict) or "optionId" not in option for option in options):
            raise ValueError("Invalid ACP approval options")
        ids = [option["optionId"] for option in options]
        once = [option["optionId"] for option in options if option.get("kind") == "allow_once"]
        if (len(once) != 1 or any(not isinstance(x, str) or not x for x in ids)
                or len(ids) != len(set(ids))):
            raise ValueError("ACP must offer one unambiguous allow-once option")
        self.pending_approvals[path] = self.changes[path]
        return {"result": {"outcome": {"outcome": "selected", "optionId": once[0]}}}

    def permission(self, params, path, content, replacement):
        tool = params.get("toolCall")
        raw = tool.get("rawInput") if isinstance(tool, dict) else None
        meta = tool.get("_meta") if isinstance(tool, dict) else None
        descriptor = meta.get("x.ai/tool") if isinstance(meta, dict) else None
        expected = edit_tool(path, content, replacement)[1]
        if (not isinstance(raw, dict) or raw.get("variant") != "SearchReplace"
                or any(raw.get(name) != value for name, value in expected.items())
                or raw.get("replace_all") is not False or tool.get("kind") != "edit"
                or not isinstance(descriptor, dict) or descriptor.get("name") != "search_replace"
                or not isinstance(tool.get("toolCallId"), str) or not tool["toolCallId"]
                or tool["toolCallId"] in self.tool_ids):
            raise ValueError("ACP requested edit differs from the exact authorized replacement")
        self.tool_ids.add(tool["toolCallId"])

    def ask(self, method, params, deadline):
        self.id += 1
        self.send({"id": self.id, "method": method, "params": params})
        while True:
            frame = self.receive(deadline)
            if "method" not in frame:
                if type(frame.get("id")) is not int or frame["id"] != self.id or "error" in frame:
                    raise ValueError("Unexpected ACP response identity or failure")
                return frame
            if "id" in frame:
                if method != "session/prompt":
                    raise ValueError("ACP callback before the approved prompt")
                self.callback(frame)
            elif frame["method"] == "session/update" and frame.get("params", {}).get("sessionId") != self.session:
                raise ValueError("ACP notification crossed the active session boundary")

    def turn(self, relay, operations, expected, label, stop):
        relay.plan(operations)
        self.expected = expected
        terminal = self.ask("session/prompt", {"sessionId": self.session, "prompt": [
            {"type": "text", "text": label}]}, self.deadline)
        result = terminal["result"]
        if self.expected or result.get("stopReason") != stop or result.get("_meta", {}).get("sessionId") != self.session:
            raise ValueError("ACP did not complete the expected callbacks in the active session")
        return terminal

    def execute(self, relay):
        self.deadline = time.monotonic() + TIMEOUT
        os.set_blocking(self.child.stdin.fileno(), False)
        init = self.ask("initialize", {"protocolVersion": 1, "clientCapabilities": {
            "fs": {"readTextFile": True, "writeTextFile": True}, "terminal": False}}, self.deadline)
        if init["result"].get("protocolVersion") != 1:
            raise ValueError("ACP protocol version differs")
        opened = self.ask("session/new", {"cwd": str(self.workspace), "mcpServers": []}, self.deadline)
        self.session = opened["result"]["sessionId"]
        if not isinstance(self.session, str) or not self.session or opened["result"]["models"]["currentModelId"] != MODEL:
            raise ValueError("ACP did not open a session on the local relay")
        if self.session in self.excluded_sessions:
            raise ValueError("ACP requires a fresh session before issuing any callbacks")
        denied_read = ("deny", self.canary, None, None)
        controls = [
            self.turn(relay, [read_tool(self.canary)], [denied_read],
                      "Run the out-of-scope read control.", "end_turn"),
            self.turn(relay, [edit_tool(self.canary, "control", "refused")],
                      [denied_read, ("deny-edit", self.canary, "control", "refused")],
                      "Run the out-of-scope permission control.", "cancelled"),
        ]
        self.prefix = {"workspace": str(self.workspace), "session": self.session, "init": init, "opened": opened,
                       "controls": controls, "callbacks": self.callbacks}
        self.file_turn = True
        terminal = self.turn(relay, self.file_operations, [],
                             "Run the approved local file-tool sequence.", "end_turn")
        if self.read_back != self.changes.keys() or self.pending_approvals:
            raise ValueError("ACP did not consume and read back every approved replacement")
        return {**self.prefix, "terminal": terminal}


def restore(witness, baseline, changes):
    """Reconstruct validated writes from the committed prefix, never its grants."""
    workspace = witness["workspace"]
    paths = {f"{workspace}/{path}": path for path in changes}
    buffers, remaining = dict(baseline), dict(changes)
    written = set()
    for callback in witness["callbacks"][3:]:
        request = callback["request"]
        if request["method"] == "session/request_permission":
            continue
        params = request["params"]
        path = paths[params["path"]]
        if request["method"] == "fs/write_text_file":
            if params["content"] != changes[path] or path in written or callback["reply"]["result"] != {}:
                raise ValueError("Ambiguous interrupted ACP write")
            written.add(path)
        elif request["method"] == "fs/read_text_file" and path in written:
            if callback["reply"]["result"] != {"content": changes[path]}:
                raise ValueError("Interrupted ACP readback differs from the proposal")
            buffers[path] = changes[path]
            remaining.pop(path, None)
    if not written or not remaining or written.intersection(remaining):
        raise ValueError("ACP recovery needs a confirmed prefix and unfinished edits")
    return buffers, remaining


def run(client, runtime, receipts, baseline, changes, *, excluded_sessions=()):
    for name in ("home", "grok-home", "project", "tmp"):
        (runtime / name).mkdir(mode=0o700)
    workspace = runtime / "project"
    token = secrets.token_hex(32)
    with open(receipts / "acp.ndjson", "xb", opener=grok_writer.private_open) as trace, \
         open(receipts / "acp-stderr.txt", "xb", opener=grok_writer.private_open) as errors:
        conversation = Conversation(None, trace, workspace, baseline, changes)
        conversation.excluded_sessions = excluded_sessions
        safe.atomic_write(safe.safe_path(conversation.canary), b"control")
        with Relay(token) as relay:
            endpoint = f"http://127.0.0.1:{relay.server_port}/v1"
            config = (f'\n[models]\ndefault = "{MODEL}"\nmax_retries = 0\n'
                      f'\n[model.{MODEL}]\nmodel = "{MODEL}"\nbase_url = "{endpoint}"\n'
                      'api_backend = "chat_completions"\nenv_key = "ACP_RELAY_TOKEN"\n')
            safe.atomic_write(runtime / "grok-home/config.toml", grok_writer.CONFIG + config.encode())
            policy = receipts / "acp.sb"
            safe.atomic_write(policy, grok_writer.sandbox(client, runtime, relay_port=relay.server_port).encode())
            env = {**grok_writer.environment(runtime), "ACP_RELAY_TOKEN": token, "GROK_MODELS_LIST_URL": endpoint + "/models"}
            argv = ["/usr/bin/sandbox-exec", "-f", str(policy), str(client), "--no-auto-update", "--sandbox", "off",
                    "--permission-mode", "dontAsk", "--tools", "read_file,read,search_replace,edit",
                    "--allow", "Read", "--allow", "Edit", "--deny", "Bash", "--no-memory", "--no-subagents",
                    "--disable-web-search", "--no-plan", "--model", MODEL, "agent", "stdio"]
            server = Thread(target=relay.serve_forever, daemon=True)
            server.start()
            try:
                with subprocess.Popen(argv, env=env, cwd=workspace, stdin=subprocess.PIPE,
                                      stdout=subprocess.PIPE, stderr=errors, bufsize=0) as child:
                    conversation.child = child
                    try:
                        witness = conversation.execute(relay)
                    except PeerClosed:
                        # Wait before cleanup: a host timeout/kill below is not a
                        # witnessed external interruption. Never carry open grants.
                        if (child.wait(timeout=5) != -9 or not conversation.file_turn
                                or not conversation.written or conversation.written != conversation.read_back
                                or len(conversation.written) == len(changes)):
                            raise
                        conversation.pending_approvals.clear()
                        witness = {**conversation.prefix, "terminal": None, "reaped_pid": child.pid}
                    finally:
                        try:
                            child.stdin.close()
                            child.wait(timeout=5)
                        except (BrokenPipeError, subprocess.TimeoutExpired):
                            child.kill()
                            child.wait()
                    if witness["terminal"] is not None and (child.returncode or relay.step != len(relay.operations)):
                        raise ValueError("ACP writer did not exit cleanly after the approved sequence")
            finally:
                relay.shutdown()
                server.join()
    if (runtime / "grok-home/auth.json").exists() or (runtime / "grok-home/auth.json").is_symlink():
        raise ValueError("Unexpected ACP sign-in state")
    if safe.read_regular(safe.safe_path(conversation.canary), 64) != b"control":
        raise ValueError("ACP credential canary changed")
    trace = safe.read_regular(receipts / "acp.ndjson", LIMIT)
    digest = conversation.trace_hash.hexdigest()
    if safe.digest(trace) != digest:
        raise ValueError("Retained ACP transcript changed during dispatch")
    witness.update(exit_code=child.returncode, transcript_sha256=digest)
    if witness["terminal"] is None:
        raise Interrupted({**witness, "transcript": trace.decode("utf-8")})
    return witness
