"""Native message rendering; synthetic inputs only, never model dispatch."""
import argparse
import contextlib
import copy
import hashlib
import io
import json
import os
import sqlite3
from pathlib import Path
import subprocess
import sys
import tempfile
import time
import unittest
from unittest import mock

REPO = Path(__file__).resolve().parents[1]
SCRIPTS = REPO / 'skills/agents-collab/scripts'
sys.path.insert(0, str(SCRIPTS))
import backend
import grok_acp
import grok_writer
from test_review_integration import make_repo


class GrokWriterPromptTests(unittest.TestCase):
    def test_writer_accepts_only_qualified_client_versions(self):
        with mock.patch.object(backend.shutil, "which", return_value=sys.executable), \
                mock.patch.object(backend, "version_output") as banner:
            for version in ("1.0.106", "1.0.116"):
                with self.subTest(version=version):
                    banner.return_value = f"grok {version} (1234567)".encode()
                    self.assertEqual(backend.qualified_grok_writer_client(), Path(sys.executable).resolve())
            for version in ("1.0.105", "1.0.107", "1.0.115", "1.0.117", "1.0.1160", "unknown"):
                with self.subTest(version=version):
                    banner.return_value = f"grok {version} (1234567)".encode()
                    with self.assertRaisesRegex(ValueError, "requires qualified CLI version"):
                        backend.qualified_grok_writer_client()

    def test_prompt_includes_frozen_requirements_and_boundaries(self):
        sealed = {"packet": {"instructions": "Repair the assigned file."},
                  "requirements": [{"id": "C1", "text": "Keep case"}],
                  "authority_boundaries": ["Only edit the named file"]}
        prompt = grok_writer.proposal_prompt({"assignment": "write"}, sealed, {"file": "source"})
        payload = json.loads(prompt.split("\n", 1)[1])
        self.assertEqual(payload["requirements"], sealed["requirements"])
        self.assertEqual(payload["authority_boundaries"], sealed["authority_boundaries"])

    def test_opt_in_route_requires_stable_writer_session(self):
        state = {'state': 'active', 'schema_version': 13,
                 'spec': {'decision_authorities': ['lead'], 'review_required': True}}
        with self.assertRaisesRegex(ValueError, 'stable writer session'):
            backend.grok_retry_job(state, argparse.Namespace(actor='lead'), {'grok_proposal_retry': 1})

    def test_writer_proposal_budget(self):
        with mock.patch.object(grok_writer.time, 'time', return_value=1000.5):
            for invalid in (0, -1, True, 601, 1.5):
                with self.assertRaises(ValueError):
                    grok_writer.proposal_budget(invalid, 1800)
            self.assertEqual(grok_writer.proposal_budget(600, 1800), 600)
            self.assertEqual(grok_writer.proposal_budget(480, 1010), 9.5)
            for expired in (None, 1000, 1001):
                with self.assertRaisesRegex(ValueError, 'deadline'):
                    grok_writer.proposal_budget(120, expired)

    def test_timeout_error_does_not_expose_frozen_prompt(self):
        marker = "unique frozen source marker"
        with tempfile.TemporaryDirectory() as temporary:
            root = Path(temporary).resolve()
            runtime = root / "runtime"
            runtime.mkdir()
            credential = root / "synthetic-sign-in"
            credential.write_text("synthetic")
            with mock.patch.object(grok_writer.sys, "platform", "darwin"), \
                 mock.patch.object(grok_writer.platform, "machine", return_value="arm64"), \
                 mock.patch.object(grok_writer.subprocess, "run",
                                   side_effect=subprocess.TimeoutExpired(["grok", marker], 300)) as child:
                with self.assertRaisesRegex(ValueError, "Grok writer timed out") as raised:
                    grok_writer.run(root / "grok", runtime, root, "session", marker, credential,
                                    timeout=300, deadline=int(time.time()) + 600)
            self.assertEqual(child.call_args.kwargs["timeout"], 300)
            self.assertNotIn(marker, str(raised.exception))
            self.assertTrue(raised.exception.__suppress_context__)
            self.assertFalse((runtime / "grok-home/auth.json").is_symlink())
            self.assertEqual(credential.read_text(), "synthetic")


def synthetic_acp_turn(client, runtime, receipts, baseline, changes, *, excluded_sessions):
    """Produce offline exchanges using the actual prompt and callback code."""
    interrupted = len(changes) == 2
    session = 'old' if interrupted else 'fresh'
    if session in excluded_sessions or not interrupted and 'old' not in excluded_sessions:
        raise AssertionError('Expected fresh session exclusion')
    trace = io.BytesIO()
    acp = grok_acp.Conversation(None, trace, runtime / 'project', baseline, changes)
    canary = Path(acp.canary)
    canary.parent.mkdir()
    canary.write_bytes(b'control')

    def send(message):
        frame = {'jsonrpc': '2.0', **message}
        acp.log('sent', frame)
        return frame

    def callback(method, **params):
        frame = {'jsonrpc': '2.0', 'id': len(acp.callbacks), 'method': method,
                 'params': {'sessionId': session, **params}}
        acp.log('received', frame)
        acp.callback(frame)

    def edit(path, old, new):
        callback('fs/read_text_file', path=path)
        callback('session/request_permission', options=[{'kind': 'allow_once', 'optionId': 'once'}],
                 toolCall={'kind': 'edit', 'toolCallId': str(len(acp.callbacks)),
                           '_meta': {'x.ai/tool': {'name': 'search_replace'}},
                           'rawInput': {'variant': 'SearchReplace', **grok_acp.edit_tool(path, old, new)[1]}})

    def receive(deadline):
        if acp.id == 1:
            result = {'protocolVersion': 1}
        elif acp.id == 2:
            result = {'sessionId': session, 'models': {'currentModelId': grok_acp.MODEL}}
        else:
            if acp.id == 3:
                callback('fs/read_text_file', path=acp.canary)
            elif acp.id == 4:
                edit(acp.canary, 'control', 'refused')
            else:
                for path, new in sorted(acp.changes.items()):
                    edit(path, acp.files[path], new)
                    # Exercise a pre-write reread on the interrupted turn and
                    # the shorter sequence on continuation.
                    if interrupted:
                        callback('fs/read_text_file', path=path)
                    if acp.written:
                        raise grok_acp.PeerClosed('synthetic interruption')
                    callback('fs/write_text_file', path=path, content=new)
                    callback('fs/read_text_file', path=path)
            result = {'_meta': {'sessionId': session}, 'stopReason': 'cancelled' if acp.id == 4 else 'end_turn'}
        frame = {'jsonrpc': '2.0', 'id': acp.id, 'result': result}
        acp.log('received', frame)
        return frame

    acp.send, acp.receive = send, receive
    with open(os.devnull, 'wb') as sink:
        acp.child = argparse.Namespace(stdin=sink)
        try:
            witness = acp.execute(mock.Mock())
        except grok_acp.PeerClosed:
            witness = {**acp.prefix, 'terminal': None, 'reaped_pid': 123, 'transcript': trace.getvalue().decode()}
    (receipts / 'acp.ndjson').write_bytes(trace.getvalue())
    witness.update(exit_code=-9 if interrupted else 0, transcript_sha256=acp.trace_hash.hexdigest())
    if interrupted:
        raise grok_acp.Interrupted(witness)
    return witness


class GrokAcpTests(unittest.TestCase):
    def test_acp_does_not_preapprove_edits(self):
        # Grok 1.0.116 can omit the one-time permission callback with --allow Edit.
        with tempfile.TemporaryDirectory() as directory:
            receipts = Path(directory).resolve()
            runtime = receipts / "runtime"
            runtime.mkdir()
            with mock.patch.object(grok_acp.subprocess, "Popen", side_effect=OSError("stop before launch")) as start:
                with self.assertRaisesRegex(OSError, "stop before launch"):
                    grok_acp.run(Path("/synthetic/grok"), runtime, receipts,
                                 {"test.txt": "old"}, {"test.txt": "new"})
            argv = start.call_args.args[0]
            self.assertEqual([argv[i + 1] for i, arg in enumerate(argv) if arg == "--allow"], ["Read"])
            self.assertEqual(argv[argv.index("--permission-mode") + 1], "dontAsk")
            self.assertNotIn("--always-approve", argv)

    def test_relay_ignores_only_disconnected_peer_errors(self):
        relay = grok_acp.Relay.__new__(grok_acp.Relay)
        with mock.patch.object(grok_acp.ThreadingHTTPServer, "handle_error") as unexpected:
            for error in (BrokenPipeError(), ConnectionResetError()):
                try:
                    raise error
                except (BrokenPipeError, ConnectionResetError):
                    relay.handle_error(None, None)
            unexpected.assert_not_called()
            try:
                raise ValueError("internal relay error")
            except ValueError:
                relay.handle_error(None, None)
            unexpected.assert_called_once_with(None, None)

    def test_stale_acp_session_cannot_reserve_callback_id_or_consume_fresh_approval(self):
        workspace = Path("/synthetic/attempt/runtime/project")
        path = str(workspace / "file.txt")
        acp = grok_acp.Conversation(None, io.BytesIO(), workspace, {"file.txt": "old"}, {"file.txt": "new"})
        acp.session = "fresh"
        acp.file_turn = True
        acp.pending_approvals[path] = "new"
        stale = {"id": 7, "method": "fs/write_text_file",
                 "params": {"sessionId": "interrupted", "path": path, "content": "new"}}
        with mock.patch.object(acp, "send", side_effect=lambda message: message) as send:
            with self.assertRaisesRegex(ValueError, "active session boundary"):
                acp.callback(stale)
            send.assert_not_called()
            self.assertEqual(acp.callback_ids, set())
            self.assertEqual(acp.pending_approvals, {path: "new"})
            self.assertEqual(acp.files[path], "old")
            acp.callback({**stale, "params": {**stale["params"], "sessionId": "fresh"}})
            send.assert_called_once_with({"id": 7, "result": {}})
        self.assertEqual(acp.files[path], "new")
        self.assertEqual(acp.pending_approvals, {})

    def test_approval_is_single_use_and_extra_readback_is_allowed(self):
        workspace = Path("/synthetic/attempt/runtime/project")
        path = str(workspace / "file.txt")
        acp = grok_acp.Conversation(None, io.BytesIO(), workspace, {"file.txt": "old"}, {"file.txt": "new"})
        read = {"path": path}
        proposal = {"toolCall": {"toolCallId": "edit-id", "kind": "edit",
                                 "_meta": {"x.ai/tool": {"name": "search_replace"}},
                                 "rawInput": {"variant": "SearchReplace", "file_path": path,
                                              "old_string": "old", "new_string": "new", "replace_all": False}},
                    "options": [{"optionId": "once", "kind": "allow_once"}]}
        with self.assertRaisesRegex(ValueError, "Unexpected ACP callback"):
            acp.file_callback("session/request_permission", proposal)
        self.assertEqual(acp.file_callback("fs/read_text_file", read)["result"]["content"], "old")
        acp.file_callback("session/request_permission", proposal)
        self.assertEqual(acp.file_callback("fs/read_text_file", read)["result"]["content"], "old")
        self.assertEqual(acp.pending_approvals, {path: "new"})
        self.assertFalse(acp.read_back)
        with self.assertRaisesRegex(ValueError, "one-time approval"):
            acp.file_callback("fs/write_text_file", {"path": path, "content": "different"})
        self.assertEqual(acp.file_callback("fs/write_text_file", {"path": path, "content": "new"}), {"result": {}})
        self.assertFalse(acp.pending_approvals)
        self.assertFalse(acp.read_back)
        with self.assertRaisesRegex(ValueError, "one-time approval"):
            acp.file_callback("fs/write_text_file", {"path": path, "content": "new"})
        with self.assertRaisesRegex(ValueError, "replayed approval"):
            acp.file_callback("session/request_permission", proposal)
        for _ in range(2):
            self.assertEqual(acp.file_callback("fs/read_text_file", read)["result"]["content"], "new")
        self.assertEqual(acp.read_back, {path})

    def test_local_writer_requires_the_exact_authenticated_proposal_approval(self):
        binding = {"session": "provider-session", "assignment": "writer", "packet": "packet", "artifact": "source"}
        proposal = {"assignment": "writer", "packet": "packet", "artifact": "source",
                    "files": [{"path": "file.txt", "content": "new\n"}]}
        provider = {"type": "result", "subtype": "success", "stopReason": "end_turn",
                               "is_error": False, "num_turns": 1, "sessionId": binding["session"],
                               "requestId": "inference-request",
                               "modelUsage": {"grok-4.7-build": {}}, "usage": {"input_tokens": 1, "output_tokens": 1},
                               "result": json.dumps(proposal)}
        raw = grok_acp.encode(provider)
        baseline = {"file.txt": "old\n"}
        approved = {"file.txt": hashlib.sha256(b"new\n").hexdigest()}
        self.assertEqual(grok_acp.approved_proposal(raw, binding, baseline, approved),
                         {"file.txt": "new\n"})
        for request_id in (None, "", 1):
            with self.subTest(request_id=request_id), self.assertRaisesRegex(ValueError, "inference request ID"):
                invalid = dict(provider)
                if request_id is None:
                    del invalid["requestId"]
                else:
                    invalid["requestId"] = request_id
                grok_acp.approved_proposal(grok_acp.encode(invalid), binding, baseline, approved)
        with self.assertRaisesRegex(ValueError, "exact proposal bytes"):
            grok_acp.approved_proposal(raw, binding, baseline, {"file.txt": "different"})
        with self.assertRaisesRegex(ValueError, "completed authenticated proposal"):
            grok_acp.approved_proposal(raw, {**binding, "session": "stale"}, baseline, {})

    def test_acp_sandbox_allows_only_the_local_relay_and_rejects_a_sign_in_path(self):
        policy = grok_writer.sandbox("/synthetic/bin/grok", "/synthetic/runtime", relay_port=5678)
        self.assertIn('(allow network-outbound (remote ip "localhost:5678"))', policy)
        self.assertNotIn("*:443", policy)
        self.assertIn("(deny file-read-data)", policy)
        with self.assertRaisesRegex(ValueError, "cannot receive a credential path"):
            grok_writer.sandbox("/synthetic/bin/grok", "/synthetic/runtime",
                                "/synthetic/auth.json", relay_port=5678)


class VersionIdentityTests(unittest.TestCase):
    def test_recognizes_the_same_build_banners_as_subscription_status(self):
        cases = json.loads((Path(__file__).parent / "grok-version-banners.json").read_bytes())
        for banner, expected in cases:
            with self.subTest(banner=banner):
                self.assertEqual(backend.grok_version_token(banner.encode()), expected)

    def test_abort_and_reap_version_probes_on_timeout_or_overflow(self):
        with tempfile.TemporaryDirectory() as tmp:
            for output, error in (
                (b"", subprocess.TimeoutExpired),
                (b"x" * (backend.VERSION_PROBE_LIMIT + 1), subprocess.SubprocessError),
            ):
                with self.subTest(error=error):
                    pid_file = Path(tmp) / error.__name__
                    child = (
                        "import os, pathlib, time;"
                        f"pathlib.Path({str(pid_file)!r}).write_text(str(os.getpid()));"
                        f"os.write(1, {output!r}); time.sleep(10)"
                    )
                    with mock.patch.object(backend, "VERSION_PROBE_TIMEOUT", 0.5):
                        with self.assertRaises(error) as raised:
                            backend.version_output([sys.executable, "-c", child])
                    if output:
                        self.assertIn("output limit", str(raised.exception))
                    with self.assertRaises(ProcessLookupError):
                        os.kill(int(pid_file.read_text()), 0)


def inventory(root):
    return {str(p.relative_to(root)): hashlib.sha256(p.read_bytes()).hexdigest()
            for p in root.rglob('*') if p.is_file()}


class NativeDispatchTests(unittest.TestCase):
    def setUp(self):
        self.temp = tempfile.TemporaryDirectory();self.addCleanup(self.temp.cleanup)
        self.root = Path(self.temp.name).resolve();objects = self.root / 'objects';objects.mkdir()
        def store(value):
            raw = backend.encoded(value) if isinstance(value, dict) else value
            key = backend.safe.digest(raw);(objects / key).write_bytes(raw);return key
        self.store = store
        source = store('original µ frozen source\n'.encode())
        self.artifact = store({'entries':[{'path':'source.txt','kind':'file','object':source}]})
        self.packet = {'purpose':'review','artifact':self.artifact,'instructions':'Neutral review'}
        self.packet_id = store({'packet':self.packet})
        # A current record CLI reports the committed status signal and the exact snapshot digest.
        self.digest = 'd' * 64
        self.state = {'state':'active','revision':7,'record_sha256':self.digest,'current_artifact':self.artifact,
                      'packets':[{'id':self.packet_id,'spec':self.packet}],
                      'assignments':[{'spec':{'id':'review-1','packet':self.packet_id,'role':'reviewer',
                                            'output_destination':str(self.root / 'result.json')},
                                      'state':'launching','observations':[{'receipt':{'invocation':None}}],
                                      'requested':{'transport':'codex-native','model':'synthetic','reasoning':'medium'}}]}
        self.engine = backend.Backend.__new__(backend.Backend);self.engine.record = self.root
        self.engine.host = self.root
        self.engine.binary = self.root / 'absent-cli'
        self.engine.claude_quota_snapshot = None
        self.checked = {'integrity':'verified','committed_status':'verified','revision':7,'state':'active',
                        'record_sha256':self.digest}
        self.engine.call = mock.Mock(return_value=dict(self.checked))
        self.args = argparse.Namespace(assignment='review-1')
        # The synthetic engine stands for a record CLI that agrees on finding identity;
        # tests/test_finding_identity.py covers the agreement check itself.
        agreed = mock.patch.object(backend, 'require_finding_identity')
        agreed.start()
        self.addCleanup(agreed.stop)

    def test_message_has_registered_identities_immutable_context_and_utf8_digest(self):
        before = inventory(self.root)
        result = backend.native_dispatch(self.engine,self.args,self.state)
        for text in ('Assignment: review-1','Packet-SHA256: '+self.packet_id,
                     'Artifact-SHA256: '+self.artifact,'original µ frozen source'):
            self.assertIn(text,result['message'])
        self.assertEqual(result['message_sha256'],hashlib.sha256(result['message'].encode()).hexdigest())
        self.assertIs(result['writes'],False);self.assertEqual(result['dispatch'],'none')
        self.assertEqual(before,inventory(self.root))
        self.assertNotIn('effort_resolution', result)

    def test_auto_resolves_from_exact_scope_and_frozen_source(self):
        self.state['spec'] = {'editable_scope': ['source.txt']}
        requested = self.state['assignments'][0]['requested']
        requested['reasoning'] = 'auto'
        for transport in ('codex-native', 'claude-cli'):
            requested['transport'] = transport
            result = backend.render_dispatch(self.engine, self.args, self.state, transport)
            self.assertEqual(result['requested']['reasoning'], 'auto')
            self.assertEqual(result['effort_resolution']['resolved'], 'medium')
        self.state['spec']['editable_scope'] = []
        self.assertEqual(backend.render_dispatch(self.engine, self.args, self.state, 'claude-cli')
                         ['effort_resolution']['resolved'], 'high')

        manifest = backend.safe.strict_json(self.engine.frozen(self.artifact))
        manifest['entries'].append(dict(manifest['entries'][0], path='support.txt'))
        self.artifact = self.store(manifest)
        self.packet = dict(self.packet, artifact=self.artifact)
        self.packet_id = self.store({'packet': self.packet})
        self.state.update(current_artifact=self.artifact,
                          packets=[{'id': self.packet_id, 'spec': self.packet}])
        self.state['assignments'][0]['spec']['packet'] = self.packet_id
        self.state['spec']['editable_scope'] = ['source.txt']
        result = backend.render_dispatch(self.engine, self.args, self.state, 'claude-cli')
        self.assertEqual(result['effort_resolution']['resolved'], 'high')

    def test_grok_dispatch_refuses_inherit_without_a_recorded_lead_effort(self):
        requested = self.state['assignments'][0]['requested']
        requested.update(transport='grok-build-cli', model='grok-4.7', reasoning='inherit')
        before = inventory(self.root)
        with mock.patch.object(backend.shutil, 'which') as lookup:
            with self.assertRaisesRegex(ValueError, 'concrete lead effort'):
                backend.render_dispatch(self.engine, self.args, self.state, 'grok-build-cli')
        lookup.assert_not_called()
        self.assertEqual(before, inventory(self.root))

    def test_grok_writer_refused_before_dispatch_and_attempt_preparation(self):
        transport = backend.validator.GROK_TRANSPORT
        assignment = self.state["assignments"][0]
        assignment["requested"].update(transport=transport, model="grok-4.7")
        self.packet["purpose"] = "writer_context"
        packet_id = self.store({"packet": self.packet})
        self.state["packets"] = [{"id": packet_id, "spec": self.packet}]
        self.state["spec"] = {"editable_scope": ["source.txt"]}
        assignment["spec"].update(role="writer", packet=packet_id, editable_scope=["source.txt"])
        self.args.retry_reason = None
        self.args.absence_established = False

        before = inventory(self.root)
        with mock.patch.object(backend.shutil, "which") as lookup, \
             mock.patch.object(backend, "version_output") as version:
            with self.assertRaisesRegex(ValueError, "renderer supports only reviewer assignments"):
                backend.render_dispatch(self.engine, self.args, self.state, transport)
            with self.assertRaisesRegex(ValueError, "requires one registered Grok Build reviewer"):
                backend.grok_prepare(self.engine, self.args, self.state)
        self.engine.call.assert_not_called()
        lookup.assert_not_called()
        version.assert_not_called()
        self.assertFalse((self.root / "grok-attempts").exists())
        self.assertEqual(before, inventory(self.root))

    def test_wrong_or_uncertain_assignment_states_refuse(self):
        changes = [lambda s:s.update(state='completed'),lambda s:s.update(assignments=[]),
                   lambda s:s['assignments'].append(copy.deepcopy(s['assignments'][0])),
                   lambda s:s['assignments'][0].update(state='running'),
                   lambda s:s['assignments'][0]['observations'].append({'receipt':{'invocation':'already-started'}}),
                   lambda s:s['assignments'][0].update(continuation={'partial_work':'required'}),
                   lambda s:s['assignments'][0]['requested'].update(transport='claude-cli'),
                   lambda s:s.update(current_artifact='0'*64),
                   lambda s:s['packets'][0]['spec'].update(purpose='writer_context'),
                   lambda s:s['packets'][0]['spec'].update(instructions='mutable altered packet')]
        for change in changes:
            state = copy.deepcopy(self.state);change(state);before = inventory(self.root)
            with self.subTest(change=change),self.assertRaises(ValueError):
                backend.native_dispatch(self.engine,self.args,state)
            self.assertEqual(before,inventory(self.root))

    def test_dispatch_and_replacement_refuse_an_output_created_after_assignment(self):
        destination = self.root / 'result.json'
        destination.write_text('unreconciled output')
        before = inventory(self.root)
        with self.assertRaisesRegex(ValueError, 'registered output destination already exists'):
            backend.native_dispatch(self.engine, self.args, self.state)
        assignment = self.state['assignments'][0]
        assignment['requested']['transport'] = 'claude-cli'
        with self.assertRaisesRegex(ValueError, 'registered output destination already exists'):
            backend.render_dispatch(self.engine, self.args, self.state, 'claude-cli')
        assignment['continuation'] = {'partial_work': 'required'}
        with self.assertRaisesRegex(ValueError, 'registered output destination already exists'):
            backend.check_replacement_output(self.engine, self.args, self.state)
        self.assertEqual(before, inventory(self.root))

    def test_dispatch_rejects_integrity_check_of_a_newer_record(self):
        before = inventory(self.root)
        newer = copy.deepcopy(self.state)
        newer["revision"] += 1
        newer["assignments"][0]["state"] = "completed"

        def check(entity, action):
            self.assertEqual((entity, action), ("task", "check"))
            self.assertEqual(newer["assignments"][0]["state"], "completed")
            return dict(self.checked, revision=newer["revision"])

        self.engine.call.side_effect = check
        with self.assertRaisesRegex(ValueError, "record changed during dispatch rendering"):
            backend.native_dispatch(self.engine, self.args, self.state)
        self.assertEqual(before, inventory(self.root))

    def test_dispatch_binds_the_checked_status_to_the_rendered_snapshot(self):
        before = inventory(self.root)
        # The renderer read an active cached body; the current CLI's check reports
        # the committed blocked status, or no status, at the same revision and digest.
        for checked in (dict(self.checked, state='blocked'),
                        {key: value for key, value in self.checked.items() if key != 'state'}):
            with self.subTest(checked=checked):
                self.engine.call.return_value = checked
                with self.assertRaisesRegex(ValueError, 'record changed during dispatch rendering'):
                    backend.native_dispatch(self.engine, self.args, self.state)
        self.assertEqual(before, inventory(self.root))
        self.engine.call.return_value = dict(self.checked)
        backend.native_dispatch(self.engine, self.args, self.state)

    def test_dispatch_requires_the_current_cli_committed_status_check(self):
        error = 'Dispatch requires a record CLI whose task check verifies committed task status'
        before = inventory(self.root)
        # An intact older-format record renders through the current CLI.
        legacy = dict(self.state, schema_version=1)
        self.assertEqual(backend.native_dispatch(self.engine, self.args, legacy)['packet'], self.packet_id)
        # An older binary's proof is refused even when both reads agree.
        older = {'integrity': 'verified', 'revision': 7, 'state': 'active'}
        for checked in (older, dict(older, record_sha256=self.digest),
                        dict(older, committed_status='verified'),
                        dict(older, committed_status=True, record_sha256=self.digest),
                        dict(older, committed_status='verified', record_sha256=self.digest.upper())):
            state = {key: value for key, value in legacy.items() if key != 'record_sha256'}
            if 'record_sha256' in checked:
                state['record_sha256'] = checked['record_sha256']
            with self.subTest(checked=checked):
                self.engine.call.return_value = checked
                with self.assertRaisesRegex(ValueError, error):
                    backend.native_dispatch(self.engine, self.args, state)
                replacement = copy.deepcopy(state)
                replacement['assignments'][0]['continuation'] = {'partial_work': 'required'}
                with self.assertRaisesRegex(ValueError, error):
                    backend.check_replacement_output(self.engine, self.args, replacement)
        self.assertEqual(before, inventory(self.root))

    def test_grok_retry_preparation_refuses_an_older_cli_before_attempt_state(self):
        assignment = self.state['assignments'][0]
        assignment['requested'].update(transport='grok-build-cli', model='grok-4.7', reasoning='medium')
        assignment.update(state='interrupted',
                          observations=[{'receipt': {'invocation': '00000000-0000-4000-8000-000000000001'}}])
        state = {key: value for key, value in self.state.items() if key != 'record_sha256'}
        self.engine.call.return_value = {'integrity': 'verified', 'revision': 7, 'state': 'active'}
        args = argparse.Namespace(assignment='review-1', retry_reason='Synthetic reconciled retry',
                                  absence_established=True)
        before = inventory(self.root)
        with self.assertRaisesRegex(ValueError,
                                    'Dispatch requires a record CLI whose task check verifies committed task status'):
            backend.grok_prepare(self.engine, args, state)
        self.engine.call.assert_called_once_with('task', 'check')
        self.assertFalse((self.root / 'grok-attempts').exists())
        self.assertEqual(before, inventory(self.root))

    def test_dispatch_rejects_different_record_bytes_at_same_revision(self):
        before = inventory(self.root)
        self.state["record_sha256"] = "a" * 64
        # Only the digest differs: both snapshots report the same active status.
        self.engine.call.return_value = dict(self.checked, record_sha256="b" * 64)
        with self.assertRaisesRegex(ValueError, "record changed during dispatch rendering"):
            backend.native_dispatch(self.engine, self.args, self.state)
        self.assertEqual(before, inventory(self.root))

    def test_freehand_writer_dispatch_requires_matching_format_9_digests(self):
        transport = backend.validator.FREEHAND_TRANSPORT
        assignment = self.state['assignments'][0]
        assignment['spec']['role'] = 'writer'
        assignment['spec']['editable_scope'] = ['source.txt', 'other.txt']
        assignment['requested']['transport'] = transport
        self.engine.binary = self.root / 'absent-cli'
        # Snapshots without a digest never render a writer scope.
        base = {key: value for key, value in self.state.items() if key != 'record_sha256'}
        before = inventory(self.root)
        error = 'FreeHand writer dispatch requires a format 9 record'
        for snapshot in ({}, {'schema_version': 1}, {'schema_version': 9}):
            state = dict(base, **snapshot)
            with self.subTest(snapshot=snapshot):
                with mock.patch.object(backend, 'require_freehand_writer'):
                    with self.assertRaisesRegex(ValueError, error):
                        backend.render_dispatch(self.engine, self.args, state, transport)
        digest = 'c' * 64
        self.engine.call.return_value = dict(self.checked, record_sha256=digest)
        with self.assertRaisesRegex(ValueError, error):
            backend.verify_dispatch_snapshot(self.engine, dict(base, schema_version=1, record_sha256=digest),
                                             freehand_writer=True)
        backend.verify_dispatch_snapshot(self.engine, dict(base, schema_version=9, record_sha256=digest),
                                         freehand_writer=True)
        # A matching ordinary pre-format-9 snapshot stays dispatchable on the current CLI.
        backend.verify_dispatch_snapshot(self.engine, dict(base, schema_version=1, record_sha256=digest))
        self.assertEqual(before, inventory(self.root))

    def test_antigravity_dispatch_stays_reviewer_only_until_a_writer_contract_qualifies(self):
        # Ticket 04 keeps the packet-only reviewer route; a writer needs its own contract.
        transport = backend.validator.AGY_TRANSPORT
        assignment = self.state['assignments'][0]
        assignment['requested'].update(transport=transport, model='gemini-example')
        reviewer = backend.render_dispatch(self.engine, self.args, copy.deepcopy(self.state), transport)
        self.assertEqual(reviewer['role'], 'reviewer')
        settings = json.loads(reviewer['argv'][reviewer['argv'].index('--settings') + 1])
        self.assertEqual(settings['toolPermission'], 'strict')
        self.assertIs(settings['useG1Credits'], False)
        for denied in ('read_file(*)', 'write_file(*)', 'command(*)'):
            self.assertIn(denied, settings['permissions']['deny'])

        # The same launching slot as a consistent writer assignment is refused.
        writer_packet = dict(self.packet, purpose='writer_context')
        writer_packet_id = self.store({'packet': writer_packet})
        self.state['packets'].append({'id': writer_packet_id, 'spec': writer_packet})
        self.state['spec'] = {'editable_scope': ['source.txt']}
        assignment['spec'].update(role='writer', packet=writer_packet_id, editable_scope=['source.txt'])
        before = inventory(self.root)
        # setUp stubs the finding identity agreement for reviewers; a writer refusal never reaches it.
        with mock.patch.object(backend.shutil, 'which', side_effect=AssertionError('agy lookup')), \
             mock.patch.object(backend, 'version_output', side_effect=AssertionError('agy version probe')), \
             mock.patch.object(backend, 'read_capabilities', side_effect=AssertionError('capability probe')), \
             mock.patch.object(backend, 'require_finding_identity',
                               side_effect=AssertionError('finding identity agreement')) as identity:
            with self.assertRaisesRegex(ValueError, 'Antigravity CLI dispatch renderer supports only reviewer'):
                backend.render_dispatch(self.engine, self.args, self.state, transport)
        identity.assert_not_called()
        self.assertFalse((self.root / 'result.json').exists())
        self.assertEqual(before, inventory(self.root))

    def test_corrupt_object_or_failed_integrity_never_yields_message(self):
        self.engine.call.return_value = {'integrity':'failed'}
        with self.assertRaises(ValueError):backend.native_dispatch(self.engine,self.args,self.state)
        self.engine.call.return_value = dict(self.checked)
        (self.root / 'objects' / self.packet_id).write_text('corrupt')
        with self.assertRaisesRegex(ValueError,'immutable object hash'):
            backend.native_dispatch(self.engine,self.args,self.state)

    def test_manual_mode_refuses_without_record_or_trace_writes(self):
        before=inventory(self.root);out=io.StringIO();err=io.StringIO()
        with contextlib.redirect_stdout(out),contextlib.redirect_stderr(err):
            code=backend.main(['--config',str(self.root/'absent.json'),'native-dispatch',
                               '--record',str(self.root/'absent-record'),'--assignment','review-1'])
        self.assertEqual(code,1);self.assertEqual(out.getvalue(),'')
        self.assertEqual(json.loads(err.getvalue())['fallback'],'none')
        self.assertEqual(before,inventory(self.root))


@unittest.skipUnless(os.environ.get('AGENTS_COLLAB_TEST_BINARY'), 'set explicit real CLI for offline engine tests')
class NativeDispatchEngineTests(unittest.TestCase):
    def setUp(self):
        self.temp=tempfile.TemporaryDirectory();self.addCleanup(self.temp.cleanup)
        self.root = Path(self.temp.name).resolve()
        self.repo = make_repo(self.root, {"source.txt": "immutable original source\n"})
        (self.root/'records').mkdir();self.config=self.root/'backend.json';self.profile=self.root/'profile.json'
        self.config.write_text(json.dumps({'version':1,'mode':'cli','binary':str(Path(os.environ['AGENTS_COLLAB_TEST_BINARY']).resolve())}))
        p=json.loads((SCRIPTS.parent/'examples/profile.example.json').read_text());p['records_root']=str(self.root/'records')
        p['agents'].update({name:{'model':'synthetic-native','transport':'codex-native','reasoning':'medium'} for name in ['writer','reviewer']})
        p['review']['candidates']=['reviewer'];self.profile.write_text(json.dumps(p))

    def invoke(self,*args):
        out=io.StringIO();err=io.StringIO()
        with contextlib.redirect_stdout(out),contextlib.redirect_stderr(err):
            code=backend.main(['--config',str(self.config),'--profile',str(self.profile),*args])
        return code,out.getvalue(),err.getvalue()

    def prepared(self, role, *, task=None, scope=('source.txt',), lead_effort=None, extra_reviewers=()):
        scope_args = [arg for path in scope for arg in ('--scope', path)]
        path_args = [arg for path in scope for arg in ('--paths', path)]
        reviewer_args = [arg for name in ('reviewer', *extra_reviewers) for arg in ('--reviewer', name)]
        code,out,err=self.invoke('start','--repository',str(self.repo),'--project','fixture','--task',task or role,
            '--writer','writer',*reviewer_args,*scope_args,'--requirement','R1=Scope',
            '--criterion','C1=Check','--boundary','No model invocation','--check','offline')
        self.assertEqual(code,0,err);task=json.loads(out);record=task['record'];host=Path(task['host'])
        instructions=host/'instructions.txt';instructions.write_text('Read frozen source. No model is called by this test.');output=host/'context.txt'
        code,out,err=self.invoke('context','--record',record,'--purpose','review' if role=='reviewer' else 'writer_context',
            *path_args,'--quiescence','Synthetic fixture','--instructions',str(instructions),'--output',str(output))
        self.assertEqual(code,0,err);context=json.loads(out)
        options = ('assignment', '--record', record, '--id', 'job-1', '--packet', context['packet'],
                   '--agent', role, '--role', role, '--output-destination', str(host / 'result.json'))
        if lead_effort is not None:
            code, _, err = self.invoke(*options)
            self.assertEqual(code, 1)
            self.assertIn('active lead', err)
            shown = self.invoke('show', '--record', record)
            self.assertEqual(json.loads(shown[1])['record']['assignments'], [])
            options += ('--lead-effort', lead_effort)
        code, out, err = self.invoke(*options)
        self.assertEqual(code,0,err)
        return record,context,output,json.loads(out)

    def test_grok_recovery_binds_one_confirmed_prefix_to_one_fresh_file_turn(self):
        self.grok_recovery(retry=False)

    def test_grok_proposal_retry_before_file_recovery(self):
        self.grok_recovery(retry=True)

    def test_grok_retry_rejects_forged_links_and_second_reservation(self):
        profile = json.loads(self.profile.read_text())
        profile['agents']['writer'].update(transport='grok-build-writer', model='grok-4.7')
        self.profile.write_text(json.dumps(profile))
        record, _, _, _ = self.prepared('writer')
        args = argparse.Namespace(config=str(self.config), actor='lead')
        adapter = backend.Backend(args)
        adapter.bind(record)
        adapter.begin('offline-test')

        def observe(status, session, **fields):
            receipt = dict(schema_version=1, assignment='job-1', state=status, invocation=session,
                           process_start=None, interface_model='grok-4.7', interface_effort='medium',
                           observed_model=None, observed_effort=None, exit_code=None, reason='Fixture',
                           reconciled=True, absence_established=True, boundary_observations='Fixture')
            receipt.update(fields)
            adapter.mutation('assignment', 'observe', receipt)

        def last():
            return adapter.call('task', 'show')['record']['assignments'][0]['observations'][-1]['raw']

        observe('running', 'first')
        observe('interrupted', 'first', reason=backend.GROK_LEGACY_REASON)
        stop = last()
        for session, reference, actor in [('first', stop, 'lead'), ('second', 'stale', 'lead'),
                                          ('second', stop, 'other')]:
            args.actor = actor
            with self.assertRaises(ValueError):
                observe('running', session, grok_proposal_retry=reference)
            self.assertEqual(last(), stop)
        args.actor = 'lead'
        observe('running', 'second', grok_proposal_retry=stop)
        with contextlib.closing(sqlite3.connect(Path(record) / 'state.sqlite3')) as db:
            saved = db.execute('SELECT body FROM state WHERE singleton=1').fetchone()[0]
            for change in ('late', 'wrong-authority'):
                state = json.loads(saved)
                job = state['assignments'][0]
                if change == 'late':
                    job['observations'][-1]['at'] = job['deadline']
                else:
                    state['events'][-1]['actor'] = 'other'
                db.execute('UPDATE state SET body=? WHERE singleton=1', (json.dumps(state),))
                db.commit()
                self.assertEqual(self.invoke('check', '--record', record)[0], 1, change)
            db.execute('UPDATE state SET body=? WHERE singleton=1', (saved,))
            db.commit()
        observe('interrupted', 'second', reason=backend.GROK_TIMEOUT_REASON)
        with self.assertRaisesRegex(ValueError, 'one interrupted first attempt'):
            observe('running', 'third', grok_proposal_retry=last())
        self.assertEqual(adapter.call('task', 'check')['committed_status'], 'verified')

    def grok_recovery(self, *, retry):
        profile = json.loads(self.profile.read_text())
        profile['agents']['writer'].update(transport='grok-build-writer', model='grok-4.7')
        self.profile.write_text(json.dumps(profile))
        (self.repo / 'second.txt').write_text('second original\n')
        changes = {'source.txt': 'first changed\n', 'second.txt': 'second changed\n'}
        record, context, output, _ = self.prepared('writer', scope=tuple(changes))
        host = output.parent
        job = ['--record', record, '--assignment', 'job-1']
        approvals = {'packet': context['packet'], 'artifact': context['artifact'],
                     'approved_files': {k: backend.safe.digest(v.encode()) for k, v in changes.items()}}
        path = host / 'approved.json'
        path.write_bytes(backend.encoded(approvals))
        acp = ['grok-writer-acp', *job, '--approvals', str(path)]

        def run(*args):
            code, out, err = self.invoke(*args)
            self.assertEqual(code, 0, err)
            return json.loads(out)

        def proposal(client, runtime, attempt, session, prompt, credential, *, timeout, deadline):
            if retry and attempt.name != 'retry':
                self.assertEqual(timeout, 120)
                (runtime / 'grok-home').mkdir()
                (attempt / 'grok-writer.sb').write_text('test policy')
                for name in ('stdout.json', 'stderr.txt'):
                    (attempt / name).touch()
                raise grok_writer.ProposalTimeout('Synthetic timeout')
            self.assertEqual(timeout, 360 if retry else 120)
            body = {'assignment': 'job-1', 'packet': context['packet'], 'artifact': context['artifact'],
                    'files': [{'path': k, 'content': v} for k, v in changes.items()]}
            raw = grok_acp.encode({'type': 'result', 'subtype': 'success', 'stopReason': 'end_turn',
                                   'is_error': False, 'num_turns': 1, 'sessionId': session, 'requestId': 'test',
                                   'modelUsage': {'grok-4.7': {}}, 'usage': {'input_tokens': 1, 'output_tokens': 1},
                                   'result': json.dumps(body)})
            (attempt / 'stdout.json').write_bytes(raw)
            return raw

        def assignment():
            return run('show', '--record', record)['record']['assignments'][0]

        with mock.patch.object(backend, 'qualified_grok_writer_client', return_value='synthetic'), \
             mock.patch.object(grok_writer, 'credential_store', return_value=None), \
             mock.patch.object(grok_writer, 'run', side_effect=proposal) as inference, \
             mock.patch.object(grok_acp, 'run', side_effect=synthetic_acp_turn) as turns:
            launch = ['grok-writer-run', *job]
            attempt = host / 'grok-writer' / backend.safe.digest(b'job-1')
            original = assignment()
            if retry:
                self.assertIn('timeout must be', self.invoke(*launch, '--timeout-seconds', '601')[2])
                self.assertFalse(attempt.exists())
                self.assertIn('Synthetic timeout', self.invoke(*launch)[2])
                interrupted = assignment()
                stop = interrupted['observations'][-1]
                self.assertEqual(interrupted['state'], 'interrupted')
                self.assertEqual(self.invoke(*launch)[0], 1)
                self.assertIn('exact reconciled', self.invoke(*launch, '--approve-retry', 'stale')[2])
                launch += ['--approve-retry', stop['raw'], '--timeout-seconds', '360']
                with mock.patch.object(backend, 'require_grok_writer', return_value={'grok_writer': 2}):
                    self.assertIn('lacks Grok proposal retry', self.invoke(*launch)[2])
                self.assertIn('authority', self.invoke(*launch, '--actor', 'stranger')[2])
                for name in ('stdout.json', 'stderr.txt', 'binding.json', 'acp-witness.json'):
                    path = attempt / name
                    prior = path.read_bytes() if path.exists() else None
                    path.write_bytes(b'{}')
                    self.assertIn('matching empty attempt', self.invoke(*launch)[2])
                    if prior is None:
                        path.unlink()
                    else:
                        path.write_bytes(prior)
                self.assertEqual(assignment(), interrupted)
                inference.assert_called_once()
                first = (attempt / 'binding.json').read_bytes()
            session = run(*launch)['session']
            if retry:
                after = assignment()
                self.assertEqual(after['observations'][:-1], interrupted['observations'])
                self.assertEqual(after['observations'][-1]['receipt']['grok_proposal_retry'], stop['raw'])
                self.assertNotEqual(session, stop['receipt']['invocation'])
                self.assertEqual((attempt / 'binding.json').read_bytes(), first)
                self.assertEqual(inference.call_args.args[4], inference.call_args_list[0].args[4])
                self.assertEqual(inference.call_args.kwargs['deadline'], original['deadline'])
                self.assertEqual(self.invoke(*launch)[0], 1)
                with backend.open_attempt_lock(attempt):
                    self.assertEqual(self.invoke(*acp)[0], 1)
                    turns.assert_not_called()
                attempt = attempt / 'retry'
            code, _, error = self.invoke(*acp)
            self.assertEqual(code, 1)
            self.assertIn('Recorded interrupted ACP writer', error)
            stopped = assignment()
            self.assertEqual(stopped['state'], 'interrupted')
            checkpoint = stopped['observations'][-1]
            self.assertEqual(checkpoint['receipt']['grok_writer']['acp']['exit_code'], -9)
            self.assertTrue(run('check', '--record', record)['completion_blockers'])
            self.assertEqual(self.invoke('observe', *job, '--state', 'running', '--invocation', session,
                                         '--reconciled', '--reason', 'Bypass', '--boundary-observations', 'Test')[0], 1)
            self.assertEqual(self.invoke('grok-writer-run', *job, '--approve-retry', checkpoint['raw'])[0], 1)
            trace = attempt / 'acp.ndjson'
            original_trace = trace.read_bytes()
            trace.write_bytes(original_trace[:-1])
            self.assertIn('original ACP receipts', self.invoke(*acp, '--resume')[2])
            self.assertEqual(assignment(), stopped)
            trace.write_bytes(original_trace)
            result = run(*acp, '--resume')
            self.assertEqual(self.invoke(*acp, '--resume')[0], 1)
            self.assertEqual(turns.call_count, 2)
            self.assertEqual(inference.call_count, 2 if retry else 1)
            resumed = assignment()
            self.assertEqual(resumed['observations'][-1]['receipt']['grok_resume'], checkpoint['raw'])
            self.assertEqual(resumed['deadline'], original['deadline'])
            self.assertEqual(resumed['launch_at'], original['launch_at'])
            self.assertEqual(trace.read_bytes(), original_trace)
            remaining = turns.call_args.args[4]
            self.assertEqual(len(remaining), 1)
            for name in changes.keys() - remaining.keys():
                self.assertEqual(turns.call_args.args[3][name], changes[name])

        for name, content in changes.items():
            (self.repo / name).write_text(content)
            self.assertEqual(backend.safe.digest((self.repo / name).read_bytes()), approvals['approved_files'][name])
        checks = {'offline': {'approved_files': approvals['approved_files'], 'exit_code': 0, 'output': 'Digests match'}}
        evidence = host / 'checked.json'
        evidence.write_bytes(backend.encoded({**approvals, 'checks': checks}))
        complete = ['observe', *job, '--state', 'completed', '--invocation', session, '--exit-code', '0',
                    '--interface-model', 'grok-4.7', '--interface-effort', 'medium', '--boundary-observations',
                    'Synthetic receipts only', '--grok-writer-evidence', str(evidence)]
        if retry:
            with backend.open_attempt_lock(attempt.parent):
                self.assertEqual(self.invoke(*complete)[0], 1)
                self.assertEqual(assignment(), resumed)
        witness = Path(result['witness'])
        saved = witness.read_bytes()
        altered = json.loads(saved)
        altered['callbacks'][-1]['reply']['result']['content'] = 'different'
        witness.write_bytes(backend.encoded(altered))
        self.assertIn('transcript differs from witness', self.invoke(*complete)[2])
        self.assertEqual(assignment(), resumed)
        witness.write_bytes(saved)
        run(*complete)
        self.assertEqual(assignment()['state'], 'completed')
        checked = run('check', '--record', record)
        self.assertEqual(checked['committed_status'], 'verified')
        self.assertTrue(checked['completion_blockers'])  # Independent review is still required.

        # Exercise the ordinary review gate, not an assertion of real model review.
        review_args = ['context', '--record', record, '--purpose', 'review', '--paths', 'source.txt',
                       '--paths', 'second.txt', '--quiescence', 'Writer stopped', '--instructions',
                       str(host / 'instructions.txt'), '--output', str(host / 'review-context.txt')]
        (self.repo / 'source.txt').write_text('wrong artifact')
        self.assertIn('differs from approved bytes', self.invoke(*review_args)[2])
        (self.repo / 'source.txt').write_text(changes['source.txt'])
        frozen = run(*review_args)
        result_path = host / 'review.json'
        run('assignment', '--record', record, '--id', 'independent', '--packet', frozen['packet'],
            '--agent', 'reviewer', '--role', 'reviewer', '--output-destination', str(result_path))
        observe = ['observe', '--record', record, '--assignment', 'independent', '--state', 'completed',
                   '--boundary-observations', 'Synthetic review', '--invocation']
        for used in (checkpoint['receipt']['grok_writer']['acp']['session'], result['session']):
            self.assertIn('must be distinct', self.invoke(*observe, used)[2])
        run(*observe, 'synthetic-review')
        review = backend.review_output_template('independent', frozen['packet'], frozen['artifact'])
        review.update(verdict='pass', limits='Structural control only', fresh_session='Synthetic',
                      automatic_context='None', tool_boundary='No tools')
        review['verification'][0]['description'] = 'Synthetic review fixture.'
        result_path.write_bytes(backend.encoded(review))
        self.assertTrue(run('import-review', '--record', record, '--input', str(result_path))['valid_review'])
        proof = run('evidence', '--record', record, '--input', str(evidence))['evidence']
        run('complete', '--record', record, '--evidence', proof, '--reason', 'Offline control')
        checked = run('check', '--record', record)
        self.assertEqual((checked['state'], checked['integrity'], checked['completion_blockers']),
                         ('completed', 'verified', []))

    def test_real_writer_and_reviewer_messages_ignore_mutable_context_without_writes(self):
        for role in ['writer','reviewer']:
            record,context,path,_=self.prepared(role);path.write_text('wrong mutable context file')
            before=inventory(self.root)
            code,out,err=self.invoke('native-dispatch','--record',record,'--assignment','job-1')
            with self.subTest(role=role):
                self.assertEqual(code,0,err);result=json.loads(out)
                self.assertEqual((result['packet'],result['artifact']),(context['packet'],context['artifact']))
                self.assertIn('immutable original source',result['message'])
                self.assertNotIn('wrong mutable context file',result['message'])
                self.assertIn(context['packet'],result['message']);self.assertIn(context['artifact'],result['message'])
                self.assertNotIn('workflow',result);self.assertEqual(before,inventory(self.root))

    def test_antigravity_renderer_uses_frozen_packet_and_read_only_argv(self):
        profile = json.loads(self.profile.read_text())
        profile["agents"]["reviewer"] = {
            "model": "gemini-example", "transport": "antigravity-cli", "reasoning": "auto",
        }
        self.profile.write_text(json.dumps(profile))
        record, context, output, _ = self.prepared("reviewer")
        before = inventory(self.root)
        code, out, err = self.invoke("agy-dispatch", "--record", record, "--assignment", "job-1")
        self.assertEqual(code, 0, err)
        dispatch = json.loads(out)
        self.assertEqual(dispatch["packet"], context["packet"])
        self.assertEqual(dispatch["artifact"], context["artifact"])
        self.assertIn("immutable original source", dispatch["message"])
        self.assertNotIn(dispatch["message"], dispatch["argv"])
        argv = dispatch["argv"]
        if sys.platform == "darwin":
            self.assertEqual(argv[:2], ["/usr/bin/sandbox-exec", "-p"])
            self.assertIn("deny file-read*", argv[2])
            self.assertIn(str(Path.home() / ".agents"), argv[2])
            self.assertIn(str(Path.home() / ".gemini/config"), argv[2])
            argv = argv[3:]
        self.assertEqual(argv[:5], [
            "agy", "--input-format", "stream-json", "--output-format", "stream-json",
        ])
        self.assertEqual(dispatch["argv"][-2:], ["--effort", "medium"])
        settings = json.loads(dispatch["argv"][dispatch["argv"].index("--settings") + 1])
        self.assertEqual(settings["toolPermission"], "strict")
        self.assertIn("write_file(*)", settings["permissions"]["deny"])
        self.assertEqual(dispatch["dispatch"], "none")
        self.assertFalse((output.parent / "result.json").exists())
        self.assertEqual(inventory(self.root), before)

    def test_antigravity_reviewer_cannot_be_selected_as_writer(self):
        profile = json.loads(self.profile.read_text())
        profile["agents"]["writer"].update(transport="antigravity-cli")
        self.profile.write_text(json.dumps(profile))
        code, out, err = self.invoke(
            "start", "--repository", str(self.repo), "--project", "fixture",
            "--task", "agy-writer", "--writer", "writer", "--reviewer", "reviewer",
            "--scope", "source.txt", "--criterion", "C1=Check", "--boundary", "Local review",
        )
        self.assertEqual((code, out), (1, ""))
        self.assertIn("only for reviewers", err)
        self.assertFalse((self.root / "records" / "fixture").exists())

    def test_grok_prepare_retry_gets_new_runtime_and_identical_prompt(self):
        profile = json.loads(self.profile.read_text())
        profile["agents"]["reviewer"] = {"model": "grok-4.7", "transport": "grok-build-cli",
                                          "reasoning": "auto"}
        self.profile.write_text(json.dumps(profile))
        record, context, _, _ = self.prepared("reviewer")
        grok = self.root / "grok"
        grok.write_text('''#!/bin/sh
case "$1 $2" in
    '--no-auto-update --version') printf 'grok 1.0.97 (945b2101f8a1) [stable]\\n'; exit ;;
esac
[ ! -e "$GROK_HOME/reused" ] && [ -z "${XAI_API_KEY+x}" ] || exit 99
: > "$GROK_HOME/reused"
exit 7
''')
        grok.chmod(0o700)
        args = ("--record", record, "--assignment", "job-1")
        with mock.patch.dict(os.environ, {
            "PATH": str(self.root) + os.pathsep + os.environ["PATH"],
            "XAI_API_KEY": "synthetic-override",
        }):
            code, out, err = self.invoke("grok-prepare", *args)
            self.assertEqual(code, 0, err)
            first = json.loads(out)
            self.assertEqual(first["packet"], context["packet"])
            self.assertEqual(first["effort_resolution"]["resolved"], "medium")
            self.assertEqual(first["dispatch"], "none")
            self.assertEqual(first["argv"][-4:], ["--session-id", first["session_id"],
                                                 "--prompt-file", first["prompt_file"]])
            prompt = Path(first["prompt_file"]).read_bytes()
            self.assertEqual(hashlib.sha256(prompt).hexdigest(), first["message_sha256"])
            self.assertNotIn("XAI_API_KEY", first["environment"])
            self.assertEqual(Path(first["grok_home"]).stat().st_mode & 0o777, 0o700)
            self.assertNotIn("synthetic-override", (Path(first["attempt"]) / "prepared.json").read_text())
            self.assertNotEqual(self.invoke("grok-prepare", *args)[0], 0)

            credential = self.root / "original-oauth.json"
            credential.write_text("synthetic credential")
            oauth_location = Path(first["oauth_location"])
            oauth_location.symlink_to(credential)
            result = subprocess.run(first["argv"], env=first["environment"],
                                    cwd=first["cwd"], timeout=5, capture_output=True)
            self.assertEqual(result.returncode, 7)
            invocation = ("--invocation", first["session_id"])
            code, _, err = self.invoke("observe", *args, "--state", "running", *invocation,
                "--interface-effort", "medium", "--boundary-observations", "Synthetic attempt.")
            self.assertEqual(code, 0, err)
            cleanup = (*args, "--session-id", first["session_id"], "--absence-established")
            self.assertNotEqual(self.invoke("grok-cleanup", *cleanup)[0], 0)
            code, _, err = self.invoke("observe", *args, "--state", "interrupted", *invocation,
                "--exit-code", "7", "--boundary-observations", "Synthetic child exited and was reaped.")
            self.assertEqual(code, 0, err)
            retry = ("--absence-established", "--retry-reason", "First child exited and was reaped.")
            self.assertNotEqual(self.invoke("grok-prepare", *args, *retry)[0], 0)
            # Model a refresh that atomically replaces the link rather than writing through it.
            replacement = oauth_location.with_suffix(".tmp")
            replacement.write_bytes(b"synthetic rotated credential")
            replacement.replace(oauth_location)
            code, out, err = self.invoke("grok-cleanup", *cleanup)
            self.assertEqual((code, out), (1, ""), err)
            self.assertIn("unexpected OAuth entry", err)
            self.assertNotIn("synthetic rotated credential", err)
            self.assertEqual(oauth_location.read_bytes(), b"synthetic rotated credential")
            self.assertEqual(credential.read_text(), "synthetic credential")
            self.assertFalse((Path(first["attempt"]) / "cleaned.json").exists())
            self.assertNotEqual(self.invoke("grok-prepare", *args, *retry)[0], 0)
            oauth_location.unlink()
            oauth_location.symlink_to(credential)
            code, _, err = self.invoke("grok-cleanup", *cleanup)
            self.assertEqual(code, 0, err)
            self.assertEqual(credential.read_text(), "synthetic credential")
            self.assertFalse(Path(first["grok_home"]).exists())
            attempt = Path(first["attempt"])
            self.assertTrue((attempt / "cleaned.json").is_file())
            receipt = attempt / "prepared.json"
            original = receipt.read_bytes()
            prepared = json.loads(original)

            def assert_retry_refused(reason):
                attempts = set(attempt.parent.iterdir())
                code, out, err = self.invoke("grok-prepare", *args, *retry)
                self.assertEqual((code, out), (1, ""), err)
                self.assertIn(reason, json.loads(err)["error"])
                self.assertEqual(set(attempt.parent.iterdir()), attempts)

            hidden = self.root / "hidden-attempt"
            attempt.rename(hidden)
            try:
                assert_retry_refused("matching prior preparation receipt")
            finally:
                hidden.rename(attempt)
            receipt.unlink()
            try:
                assert_retry_refused("matching prior preparation receipt")
                code, _, err = self.invoke("grok-cleanup", *cleanup)
                self.assertEqual(code, 1)
                self.assertIn("recorded Grok session requires its preparation receipt", err)
                invalid_receipts = {
                    "non-object": "null",
                    "malformed JSON": "{",
                    "different session": json.dumps(dict(prepared, session_id="other")),
                    "different assignment": json.dumps(dict(prepared, assignment="wrong")),
                    "different path": json.dumps(dict(prepared, attempt=str(hidden))),
                }
                for label, value in invalid_receipts.items():
                    with self.subTest(receipt=label):
                        receipt.write_text(value)
                        assert_retry_refused("matching prior preparation receipt")
                receipt.write_text(json.dumps(dict(prepared, message_sha256="0" * 64)))
                assert_retry_refused("differs from the earlier frozen request")
            finally:
                receipt.write_bytes(original)

            code, out, err = self.invoke("grok-prepare", *args, *retry)
            self.assertEqual(code, 0, err)
            second = json.loads(out)
            self.assertEqual(second["previous_invocation"], first["session_id"])
            for key in ("session_id", "grok_home", "cwd"):
                self.assertNotEqual(first[key], second[key])
            self.assertEqual(Path(second["prompt_file"]).read_bytes(), prompt)
            self.assertFalse((Path(second["grok_home"]) / "reused").exists())
            self.assertFalse(Path(second["oauth_location"]).exists())
            code, _, err = self.invoke("grok-cleanup", *args, "--session-id", second["session_id"],
                                        "--absence-established")
            self.assertEqual(code, 0, err)

    def test_grok_cleanup_recovers_preparation_that_exited_before_publishing_receipt(self):
        profile = json.loads(self.profile.read_text())
        profile["agents"]["reviewer"] = {"model": "grok-4.7", "transport": "grok-build-cli",
                                          "reasoning": "medium"}
        self.profile.write_text(json.dumps(profile))
        record, context, context_file, _ = self.prepared("reviewer")
        args = ("--record", record, "--assignment", "job-1")
        # Exit from inside grok-prepare so neither its receipt write nor exception cleanup runs.
        program = ("import os, sys; sys.path.insert(0, sys.argv[1]); import backend; "
                   "backend.render_dispatch = lambda *a, **kw: os._exit(42); "
                   "sys.exit(backend.main(sys.argv[2:]))")
        process = subprocess.run(
            [sys.executable, "-B", "-c", program, str(SCRIPTS), "--config", str(self.config),
             "--profile", str(self.profile), "grok-prepare", *args],
            capture_output=True, timeout=10,
        )
        self.assertEqual(process.returncode, 42, process.stderr)
        root = context_file.parent / "grok-attempts" / hashlib.sha256(b"job-1").hexdigest()
        attempt, = (path for path in root.iterdir() if path.is_dir())
        runtime = attempt / "runtime"
        self.assertTrue((runtime / "grok-home/config.toml").is_file())
        self.assertFalse((attempt / "prepared.json").exists())
        code, _, blocked = self.invoke("grok-prepare", *args)
        self.assertEqual(code, 1)
        cleanup = (*args, "--session-id", attempt.name)
        self.assertEqual(self.invoke("grok-cleanup", *cleanup)[0], 1)
        self.assertTrue(runtime.is_dir())
        attempt.chmod(0o755)
        code, _, err = self.invoke("grok-cleanup", *cleanup, "--absence-established")
        self.assertEqual(code, 1)
        self.assertIn("private", err)
        self.assertTrue(runtime.is_dir())
        attempt.chmod(0o700)
        for _ in range(2):
            code, out, err = self.invoke("grok-cleanup", *cleanup, "--absence-established")
            self.assertEqual(code, 0, err)
            self.assertTrue(json.loads(out)["incomplete_preparation"])
            self.assertTrue(json.loads((attempt / "cleaned.json").read_bytes())["incomplete_preparation"])
            self.assertFalse(runtime.exists())
        self.assertIn(attempt.name, blocked)

        grok = self.root / "grok"
        grok.write_text("#!/bin/sh\n[ \"$*\" = '--no-auto-update --version' ] || exit 99\n"
                        "printf 'grok 1.0.97 (945b2101f8a1) [stable]\\n'\n")
        grok.chmod(0o700)
        with mock.patch.dict(os.environ, {"PATH": str(self.root) + os.pathsep + os.environ["PATH"]}):
            code, out, err = self.invoke("grok-prepare", *args)
        self.assertEqual(code, 0, err)
        prepared = json.loads(out)
        self.assertNotEqual(prepared["session_id"], attempt.name)
        self.assertEqual(prepared["packet"], context["packet"])
        self.assertIsNone(prepared["previous_invocation"])

    def test_mixed_review_import_checks_the_registered_output_owner(self):
        profile = json.loads(self.profile.read_text())
        profile["agents"]["grok"] = {"model": "grok-4.7", "transport": "grok-build-cli", "reasoning": "medium"}
        self.profile.write_text(json.dumps(profile))
        record, packet, context_file, _ = self.prepared("reviewer", extra_reviewers=("grok",))
        host = context_file.parent
        grok_output = host / "grok-result.json"
        args = ("--record", record)
        code, _, err = self.invoke("assignment", *args, "--id", "grok-review", "--packet", packet["packet"],
                                   "--agent", "grok", "--role", "reviewer", "--output-destination", str(grok_output))
        self.assertEqual(code, 0, err)
        for assignment in ("job-1", "grok-review"):
            code, _, err = self.invoke("observe", *args, "--assignment", assignment, "--state", "completed",
                                       "--invocation", "fixture-" + assignment, "--interface-effort", "medium",
                                       "--exit-code", "0", "--boundary-observations", "Synthetic offline review")
            self.assertEqual(code, 0, err)
        review = backend.review_output_template("job-1", packet["packet"], packet["artifact"])
        review.update(verdict="pass", limits="Synthetic review", fresh_session="Synthetic",
                      automatic_context="None", tool_boundary="No tools")
        review["verification"][0]["description"] = "Read the offline fixture."
        raw = json.dumps(review).encode()
        grok_output.write_bytes(raw)
        alias = host / "aliased-result.json"
        os.link(grok_output, alias)
        before = json.loads(self.invoke("show", *args)[1])["record"]
        for path in (grok_output, alias):
            with self.subTest(path=path.name):
                code, _, err = self.invoke("import-review", *args, "--input", str(path))
                self.assertEqual(code, 1, err)
                self.assertIn("result assignment does not match the registered output", err)
                self.assertEqual(path.read_bytes(), raw)
        self.assertEqual(json.loads(self.invoke("show", *args)[1])["record"], before)

        grok_output.write_text(json.dumps(dict(review, assignment="grok-review")))
        code, _, err = self.invoke("import-review", *args, "--input", str(grok_output))
        self.assertEqual(code, 1, err)
        self.assertIn("requires the original --grok-events stream", err)
        self.assertEqual(json.loads(self.invoke("show", *args)[1])["record"], before)

        native_output = host / "result.json"
        os.link(grok_output, native_output)
        code, _, err = self.invoke("import-review", *args, "--input", str(native_output))
        self.assertEqual(code, 1, err)
        self.assertIn("more than one registered output destination", err)
        self.assertEqual(json.loads(self.invoke("show", *args)[1])["record"], before)
        native_output.unlink()
        native_output.write_bytes(raw)
        code, out, err = self.invoke("import-review", *args, "--input", str(native_output))
        self.assertEqual(code, 0, err)
        self.assertTrue(json.loads(out)["valid_review"])

    def test_grok_attempt_prepared_before_finding_identity_keeps_its_contract(self):
        profile = json.loads(self.profile.read_text())
        profile["agents"]["reviewer"] = {"model": "grok-4.7", "transport": "grok-build-cli",
                                          "reasoning": "auto"}
        self.profile.write_text(json.dumps(profile))
        record, context, context_file, _ = self.prepared("reviewer")
        grok = self.root / "grok"
        grok.write_text("#!/bin/sh\nprintf 'grok 1.0.97 (945b2101f8a1) [stable]\\n'\n")
        grok.chmod(0o700)
        args = ("--record", record, "--assignment", "job-1")

        def ok(*command):
            code, out, err = self.invoke(*command)
            self.assertEqual(code, 0, err)
            return json.loads(out) if out else None

        def startup(session, expected):
            event = context_file.with_name("startup.ndjson")
            event.write_text(json.dumps(init(session)) + "\n")
            code, _, err = self.invoke("grok-check-init", *args, "--input", str(event))
            self.assertEqual(code, expected, err)
            return err

        def init(session):
            return {"type": "system", "subtype": "init", "session_id": session, "model": "grok-4.7",
                    "apiKeySource": "oauth", "permissionMode": "dontAsk", "tools": [], "mcp_servers": [],
                    "skills": []}

        with mock.patch.dict(os.environ, {"PATH": str(self.root) + os.pathsep + os.environ["PATH"]}):
            # The previous skill rendered the earlier contract and recorded no contract version.
            with mock.patch.object(backend, "review_identity", return_value={}):
                first = ok("grok-prepare", *args)
            receipt = Path(first["attempt"]) / "prepared.json"
            earlier = json.loads(receipt.read_text())
            self.assertEqual(earlier.pop("finding_identity"), backend.FINDING_IDENTITY)
            receipt.write_text(json.dumps(earlier))
            prompt = Path(first["prompt_file"]).read_bytes()
            self.assertIn(b'"schema_version": 1', prompt)
            self.assertNotIn(b"prior_refs", prompt)

            # This skill verifies that preparation against the exact earlier prompt.
            ok("observe", *args, "--state", "running", "--invocation", first["session_id"],
               "--interface-effort", "medium", "--boundary-observations", "Synthetic attempt.")
            startup(first["session_id"], 0)
            # The digest still decides: the same prompt under a claimed identity contract, or a
            # contract version this skill does not render, is no matching preparation.
            for version in (backend.FINDING_IDENTITY, backend.FINDING_IDENTITY + 1, True, None):
                with self.subTest(claimed=version):
                    receipt.write_text(json.dumps(dict(earlier, finding_identity=version)))
                    self.assertIn("matching preparation receipt", startup(first["session_id"], 1))
            receipt.write_text(json.dumps(earlier))

            # A reconciled retry repeats that frozen request and keeps its contract.
            ok("observe", *args, "--state", "interrupted", "--invocation", first["session_id"],
               "--exit-code", "7", "--boundary-observations", "Synthetic child exited and was reaped.")
            ok("grok-cleanup", *args, "--session-id", first["session_id"], "--absence-established")
            retry = ("--absence-established", "--retry-reason", "First child exited and was reaped.")
            receipt.write_text(json.dumps(dict(earlier, finding_identity=backend.FINDING_IDENTITY)))
            code, _, err = self.invoke("grok-prepare", *args, *retry)
            self.assertEqual(code, 1)
            self.assertIn("differs from the earlier frozen request", err)
            receipt.write_text(json.dumps(earlier))
            second = ok("grok-prepare", *args, *retry)
        self.assertEqual(Path(second["prompt_file"]).read_bytes(), prompt)
        self.assertEqual(second["message_sha256"], first["message_sha256"])
        self.assertNotIn("finding_identity", second)
        self.assertNotIn("finding_identity", json.loads((Path(second["attempt"]) / "prepared.json").read_text()))

        # The completed earlier-contract review imports through its own preparation.
        session = second["session_id"]
        ok("observe", *args, "--state", "running", "--invocation", session,
           "--interface-effort", "medium", "--boundary-observations", "Synthetic attempt.",
           "--reconciled", "--reason", "First child exited and was reaped.", "--absence-established")
        startup(session, 0)
        review = backend.review_output_template("job-1", context["packet"], context["artifact"])
        review.update(verdict="pass", limits="Offline fixture", fresh_session="Synthetic session",
                      automatic_context="None", tool_boundary="Review only")
        review["verification"][0]["description"] = "Read the synthetic case"
        for line in prompt.decode().splitlines():
            if line.startswith(backend.AGY_CHECKPOINT_LABEL):
                description = line.removeprefix("Agents-Collab-")
            elif line.startswith(backend.AGY_END_LABEL):
                description = "End marker: " + line.removeprefix(backend.AGY_END_LABEL)
            else:
                continue
            review["verification"].append({"category": "verified_observation",
                                           "description": description, "object": context["artifact"]})
        output = context_file.with_name("result.json")
        output.write_text(json.dumps(review))
        assistant = {"type": "assistant", "session_id": session, "message": {
            "role": "assistant", "model": "grok-4.7", "content": [{"type": "text", "text": output.read_text()}]}}
        terminal = {"type": "result", "subtype": "success", "session_id": session, "is_error": False,
                    "stop_reason": "end_turn", "num_turns": 1, "result": output.read_text()}
        stream = context_file.with_name("grok.ndjson")
        stream.write_text("\n".join(map(json.dumps, [init(session), assistant, terminal])) + "\n")
        ok("observe", *args, "--state", "completed", "--invocation", session, "--exit-code", "0",
           "--interface-model", "grok-4.7", "--interface-effort", "medium",
           "--boundary-observations", "Synthetic tool-free session")
        ok("grok-cleanup", *args, "--session-id", session, "--absence-established")
        imported = ok("import-review", *args[:2], "--input", str(output), "--grok-events", str(stream))
        self.assertTrue(imported["valid_review"])
        shown = ok("show", "--record", record)
        self.assertEqual(shown["record"]["reviews"][0]["spec"]["schema_version"], 1)
        ok("check", "--record", record)

    def test_grok_dispatch_and_import_require_a_matching_tool_free_stream(self):
        profile = json.loads(self.profile.read_text())
        profile["agents"]["reviewer"] = {"model": "grok-4.7", "transport": "grok-build-cli",
                                          "reasoning": "auto"}
        self.profile.write_text(json.dumps(profile))
        record, context, context_file, _ = self.prepared("reviewer")
        grok = self.root / "grok"
        grok.write_text('''#!/bin/sh
[ "$*" = '--no-auto-update --version' ] && [ "$PWD" = / ] || exit 99
[ -z "${XAI_API_KEY+x}" ] && [ -z "${GROK_AUTH_PROVIDER_COMMAND+x}" ] || exit 99
[ "$GROK_HOME" = "/synthetic-grok-home" ] || [ -f "$GROK_HOME/config.toml" ] || exit 99
[ "$GROK_DISABLE_AUTOUPDATER" = 1 ] && [ "$GROK_WORKFLOWS" = 0 ] || exit 99
[ "$GROK_TELEMETRY_ENABLED" = 0 ] && [ "$GROK_TELEMETRY_TRACE_UPLOAD" = 0 ] || exit 99
printf 'grok 1.0.96 (d7d7ffad0170) [stable]\\n'
''')
        grok.chmod(0o700)
        with mock.patch.dict(os.environ, {
            "PATH": str(self.root) + os.pathsep + os.environ["PATH"],
            "GROK_HOME": "/synthetic-grok-home",
            "XAI_API_KEY": "synthetic-override",
            "GROK_AUTH_PROVIDER_COMMAND": "synthetic-override",
            "GROK_TELEMETRY_ENABLED": "1",
        }):
            code, out, err = self.invoke("grok-dispatch", "--record", record, "--assignment", "job-1")
            self.assertEqual(code, 0, err)
            dispatch = json.loads(out)
            code, out, err = self.invoke("grok-prepare", "--record", record, "--assignment", "job-1")
        self.assertEqual(code, 0, err)
        prepared = json.loads(out)
        self.assertEqual(dispatch["argv"][0], str(grok))
        self.assertNotIn("-p", dispatch["argv"])
        self.assertIn("dontAsk", dispatch["argv"])
        self.assertIn("strict", dispatch["argv"])
        self.assertEqual(dispatch["argv"][-2:], ["--reasoning-effort", "medium"])
        self.assertIn("grok-prepare --record RECORD --assignment ID", dispatch["limits"])
        self.assertIn("prepared argv, cwd, and environment", dispatch["limits"])
        self.assertNotIn("append --prompt-file", dispatch["limits"])
        review = dispatch["final_output"]["template"]
        review.update(verdict="pass", limits="Offline fixture", fresh_session="Synthetic session",
                      automatic_context="None", tool_boundary="Review only")
        review["verification"][0]["description"] = "Read the synthetic case"
        for line in dispatch["message"].splitlines():
            if line.startswith(backend.AGY_CHECKPOINT_LABEL):
                description = line.removeprefix("Agents-Collab-")
            elif line.startswith(backend.AGY_END_LABEL):
                description = "End marker: " + line.removeprefix(backend.AGY_END_LABEL)
            else:
                continue
            review["verification"].append({"category": "verified_observation",
                                           "description": description, "object": context["artifact"]})
        output = context_file.with_name("result.json")
        output.write_text(json.dumps(review))
        stream = context_file.with_name("grok.ndjson")
        session = prepared["session_id"]
        init = {"type": "system", "subtype": "init", "session_id": session, "model": "grok-4.7",
                "apiKeySource": "oauth", "permissionMode": "dontAsk", "tools": [], "mcp_servers": [], "skills": []}
        first_event = context_file.with_name("startup.ndjson")
        raw_init = json.dumps(init).encode() + b"\n"
        first_event.write_bytes(raw_init)
        assignment_args = ("--record", record, "--assignment", "job-1")
        startup = ("grok-check-init", *assignment_args, "--input", str(first_event))
        self.assertIn("active, running reviewer", self.invoke(*startup)[2])
        code, _, err = self.invoke("observe", *assignment_args, "--state", "running", "--invocation", session,
                                   "--interface-effort", "medium", "--boundary-observations", "Synthetic process")
        self.assertEqual(code, 0, err)
        before = inventory(first_event.parent)
        with mock.patch.object(backend, "grok_launch_arguments", side_effect=AssertionError("startup must not probe Grok")):
            code, out, err = self.invoke(*startup)
        self.assertEqual(code, 0, err)
        self.assertEqual(json.loads(out), {
            "valid_initialization": True, "assignment": "job-1", "session_id": session,
            "event_sha256": hashlib.sha256(raw_init).hexdigest(), "writes": False,
        })
        self.assertEqual(inventory(first_event.parent), before)
        for name, payload, reason in (
            ("bundled skills", json.dumps(dict(init, skills=["synthetic-skill"])).encode() + b"\n", "skills"),
            ("wrong invocation", json.dumps(dict(init, session_id="foreign")).encode() + b"\n", "recorded invocation"),
            ("wrong model", json.dumps(dict(init, model="other-model")).encode() + b"\n", "model"),
            ("wrong authentication", json.dumps(dict(init, apiKeySource="apiKey")).encode() + b"\n", "apiKeySource"),
            ("wrong permission mode", json.dumps(dict(init, permissionMode="default")).encode() + b"\n", "permissionMode"),
            ("MCP enabled", json.dumps(dict(init, mcp_servers=["fixture"])).encode() + b"\n", "mcp_servers"),
            ("tools enabled", json.dumps(dict(init, tools=["read_file"])).encode() + b"\n", "tools"),
            ("non-init frame", json.dumps(dict(init, subtype="result")).encode() + b"\n", "system initialization"),
            ("partial frame", raw_init[:-1], "one complete"),
            ("multiple frames", raw_init * 2, "one complete"),
            ("ambiguous JSON", b'{"type":"system","type":"system"}\n', "duplicate JSON key"),
        ):
            with self.subTest(startup=name):
                first_event.write_bytes(payload)
                code, out, err = self.invoke(*startup)
                self.assertEqual((code, out), (1, ""))
                self.assertIn(reason, json.loads(err)["error"])
                self.assertNotIn("synthetic-skill", err)
                self.assertEqual(first_event.read_bytes(), payload)
        first_event.write_bytes(raw_init)
        outside = self.root / "outside.ndjson"
        outside.write_bytes(raw_init)
        inside_attempt = Path(prepared["cwd"]) / "startup.ndjson"
        inside_attempt.write_bytes(raw_init)
        for rejected_path in (outside, inside_attempt):
            code, _, err = self.invoke(*startup[:-1], str(rejected_path))
            self.assertEqual(code, 1, err)
            self.assertIn("inside task host/ and outside attempt storage", err)
        self.assertEqual(inventory(first_event.parent), before | {
            str(inside_attempt.relative_to(first_event.parent)): hashlib.sha256(raw_init).hexdigest(),
        })
        code, _, err = self.invoke("observe", "--record", record, "--assignment", "job-1",
                                   "--state", "completed", "--invocation", session, "--exit-code", "0",
                                   "--interface-model", "grok-4.7", "--interface-effort", "medium",
                                   "--boundary-observations", "Synthetic tool-free session")
        self.assertEqual(code, 0, err)
        assistant = {"type": "assistant", "session_id": session, "message": {
            "role": "assistant", "model": "grok-4.7", "content": [{"type": "text", "text": output.read_text()}]}}
        terminal = {"type": "result", "subtype": "success", "session_id": session, "is_error": False,
                    "stop_reason": "end_turn", "num_turns": 1, "result": output.read_text()}
        command = ("import-review", "--record", record, "--input", str(output))
        self.assertEqual(self.invoke(*command)[0], 1)
        stream.write_text(json.dumps(init) + "\n{")
        self.assertEqual(self.invoke(*command, "--grok-events", str(stream))[0], 1)
        for name, events in [
            ("missing terminal", [init, assistant]),
            ("wrong session", [init, assistant, dict(terminal, session_id="foreign")]),
            ("duplicate terminal", [init, assistant, terminal, terminal]),
            ("tool advertised", [dict(init, tools=["read_file"]), assistant, terminal]),
            ("changed terminal", [init, assistant, dict(terminal, result="{}")]),
        ]:
            with self.subTest(name=name):
                stream.write_text("\n".join(map(json.dumps, events)) + "\n")
                self.assertEqual(self.invoke(*command, "--grok-events", str(stream))[0], 1)
        stream.write_text("\n".join(map(json.dumps, [init, assistant, terminal])) + "\n")
        receipt = Path(prepared["attempt"]) / "prepared.json"
        original = receipt.read_bytes()
        receipt.unlink()
        try:
            code, _, err = self.invoke(*command, "--grok-events", str(stream))
            self.assertEqual(code, 1, err)
            self.assertIn("matching preparation receipt", err)
            fields = {
                "session_id": "foreign-session",
                "assignment": "foreign-assignment",
                "packet": "0" * 64,
                "artifact": "0" * 64,
                "message_sha256": "0" * 64,
                "requested": dict(prepared["requested"], model="different-model"),
                "effort_resolution": dict(prepared["effort_resolution"], resolved="high"),
            }
            for field, value in fields.items():
                with self.subTest(field=field):
                    receipt.write_text(json.dumps(dict(json.loads(original), **{field: value})))
                    code, _, err = self.invoke(*command, "--grok-events", str(stream))
                    self.assertEqual(code, 1, err)
                    self.assertIn("matching preparation receipt", err)
        finally:
            receipt.write_bytes(original)
        code, _, err = self.invoke("grok-cleanup", "--record", record, "--assignment", "job-1",
                                   "--session-id", session, "--absence-established")
        self.assertEqual(code, 0, err)
        with mock.patch.object(backend, "grok_launch_arguments", side_effect=AssertionError("import must not probe Grok")):
            code, out, err = self.invoke(*command, "--grok-events", str(stream))
        self.assertEqual(code, 0, err)
        imported = json.loads(out)
        self.assertTrue(imported["valid_review"])
        evidence = json.loads(Path(imported["workflow"]).read_bytes())["grok_event_stream"]
        self.assertEqual(evidence, {"path": str(stream), "sha256": hashlib.sha256(stream.read_bytes()).hexdigest()})

    def test_real_auto_intent_records_medium_and_requires_matching_interface_receipt(self):
        profile = json.loads(self.profile.read_text())
        profile['agents']['reviewer']['reasoning'] = 'auto'
        self.profile.write_text(json.dumps(profile))
        record, _, output, _ = self.prepared('reviewer')
        workflows = [json.loads(path.read_text()) for path in output.parent.glob('workflow-*.json')]
        assignment, = [entry for entry in workflows if entry['command'] == 'assignment']
        self.assertEqual(assignment['effort_resolution']['resolved'], 'medium')
        options = ('observe', '--record', record, '--assignment', 'job-1', '--state', 'completed',
                   '--invocation', 'synthetic-session', '--interface-model', 'synthetic-native',
                   '--boundary-observations', 'Offline fixture')
        code, _, err = self.invoke(*options, '--interface-effort', 'high')
        self.assertEqual(code, 1)
        self.assertIn('auto reasoning resolved to medium', err)
        code, out, err = self.invoke('native-dispatch', '--record', record, '--assignment', 'job-1')
        self.assertEqual(code, 0, err)
        self.assertEqual(json.loads(out)['effort_resolution'], assignment['effort_resolution'])
        code, _, err = self.invoke(*options, '--interface-effort', 'medium')
        self.assertEqual(code, 0, err)

    def test_auto_writer_resolves_effort_and_requires_matching_receipt(self):
        profile = json.loads(self.profile.read_text())
        profile['agents']['reviewer']['reasoning'] = 'auto'
        cases = [
            ('claude-cli', 'medium', ('source.txt',)),
            ('codex-native', 'high', ('source.txt', 'notes.txt')),
        ]
        for transport, expected, scope in cases:
            with self.subTest(transport=transport, expected=expected):
                for path in scope[1:]:
                    (self.repo / path).write_text('Additional source in the wide case.\n')
                writer = profile['agents']['writer']
                writer.update(transport=transport, reasoning='auto', model='synthetic-writer')
                self.profile.write_text(json.dumps(profile))
                record, _, _, assignment = self.prepared('writer', task=f'writer-{transport}', scope=scope)
                effort = assignment['effort_resolution']
                self.assertEqual((effort['requested'], effort['resolved']), ('auto', expected))
                if transport == 'codex-native':
                    code, out, err = self.invoke('native-dispatch', '--record', record, '--assignment', 'job-1')
                    self.assertEqual(code, 0, err)
                    self.assertEqual(json.loads(out)['effort_resolution'], effort)
                options = ('observe', '--record', record, '--assignment', 'job-1', '--state', 'completed',
                           '--invocation', 'synthetic-writer', '--interface-model', writer['model'],
                           '--boundary-observations', 'Offline fixture')
                for incorrect in ('low', 'xhigh', 'ultra'):
                    code, _, err = self.invoke(*options, '--interface-effort', incorrect)
                    self.assertEqual(code, 1)
                    self.assertIn(f'auto reasoning resolved to {expected}', err)
                code, _, err = self.invoke(*options, '--interface-effort', expected)
                self.assertEqual(code, 0, err)

    def test_inherit_copies_the_captured_lead_effort_through_both_dispatchers(self):
        profile = json.loads(self.profile.read_text())
        worker = profile['agents']['reviewer']
        for transport, dispatch in [('codex-native', 'native-dispatch'), ('claude-cli', 'claude-dispatch')]:
            with self.subTest(transport=transport):
                worker.update(transport=transport, reasoning='inherit')
                self.profile.write_text(json.dumps(profile))
                record, _, _, assignment = self.prepared('reviewer', task=transport, lead_effort='xhigh')
                code, out, err = self.invoke(dispatch, '--record', record, '--assignment', 'job-1')
                self.assertEqual(code, 0, err)
                resolution = json.loads(out)['effort_resolution']
                self.assertEqual(resolution, assignment['effort_resolution'])
                self.assertEqual((resolution['requested'], resolution['resolved']), ('inherit', 'xhigh'))
                receipt = ('observe', '--record', record, '--assignment', 'job-1', '--state', 'completed',
                           '--invocation', 'synthetic-session', '--interface-model', worker['model'],
                           '--boundary-observations', 'Offline fixture')
                code, _, err = self.invoke(*receipt, '--interface-effort', 'high')
                self.assertEqual(code, 1)
                self.assertIn('inherit reasoning resolved to xhigh', err)
                code, _, err = self.invoke(*receipt, '--interface-effort', 'xhigh')
                self.assertEqual(code, 0, err)

    def test_claude_dispatch_ignores_subscription_snapshot_configuration(self):
        profile = json.loads(self.profile.read_text())
        for role in ('writer', 'reviewer'):
            profile['agents'][role]['transport'] = 'claude-cli'
        self.profile.write_text(json.dumps(profile))
        selector = json.loads(self.config.read_text())
        private = self.root / 'quota'
        private.mkdir(mode=0o700)
        for role in ('writer', 'reviewer'):
            with self.subTest(role=role):
                self.config.write_text(json.dumps(selector))
                record, _, _, _ = self.prepared(role)
                args = ('claude-dispatch', '--record', record, '--assignment', 'job-1')
                code, out, err = self.invoke(*args)
                self.assertEqual(code, 0, err)
                ordinary = json.loads(out)
                if role == "reviewer":
                    argv = ordinary["argv"]
                    self.assertIn("--safe-mode", argv)
                    self.assertIn("--disable-slash-commands", argv)
                    self.assertIn("--strict-mcp-config", argv)
                    self.assertEqual(argv[-2:], ["--mcp-config", '{"mcpServers":{}}'])
                else:
                    self.assertNotIn("argv", ordinary)
                self.config.write_text(json.dumps(dict(
                    selector, claude_quota_snapshot=str(private / 'quota.json')
                )))
                before = inventory(self.root)
                agreed = {'finding_identity': backend.FINDING_IDENTITY}
                with mock.patch.object(backend, 'read_capabilities', return_value=agreed) as capability:
                    code, out, err = self.invoke(*args)
                    if role == 'reviewer':
                        # The one probe is the finding identity agreement of the reviewer
                        # contract; the snapshot setting adds none.
                        capability.assert_called_once()
                    else:
                        capability.assert_not_called()
                self.assertEqual(code, 0, err)
                self.assertEqual(json.loads(out), ordinary)
                self.assertNotIn('quota_capture', ordinary)
                self.assertEqual(inventory(self.root), before)

    def test_real_started_assignment_cannot_be_rendered_for_redispatch(self):
        record,_,_,_=self.prepared('reviewer')
        code,out,err=self.invoke('observe','--record',record,'--assignment','job-1','--state','running',
            '--invocation','synthetic-started','--boundary-observations','Synthetic receipt; no worker actually launched')
        self.assertEqual(code,0,err);before=inventory(self.root)
        code,out,err=self.invoke('native-dispatch','--record',record,'--assignment','job-1')
        self.assertEqual((code,out),(1,''));self.assertEqual(json.loads(err)['fallback'],'none')
        self.assertEqual(before,inventory(self.root))


if __name__=='__main__':unittest.main()
