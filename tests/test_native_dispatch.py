"""Native message rendering; synthetic inputs only, never model dispatch."""
import argparse
import contextlib
import copy
import hashlib
import io
import json
import os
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


class VersionIdentityTests(unittest.TestCase):
    def test_recognizes_the_same_build_banners_as_subscription_status(self):
        cases = json.loads((Path(__file__).parent / "grok-version-banners.json").read_bytes())
        for banner, expected in cases:
            with self.subTest(banner=banner):
                self.assertEqual(backend.grok_version_token(banner.encode()), expected)

    def test_cursor_preflight_returns_only_a_verified_absolute_executable(self):
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp).resolve()
            executable = root / "synthetic-cli"
            executable.write_text('''#!/bin/sh
[ "$*" = --version ] && [ "$PWD" = / ] || exit 99
printf '%s\\n' "$SYNTHETIC_VERSION_BANNER"
''')
            executable.chmod(0o700)
            (root / "agent").symlink_to(executable.name)
            for banner, expected in (
                ("2026.11.22-e9042b2", 0),
                ("grok 1.0.96 (d7d7ffad0170) [stable]", 1),
            ):
                with self.subTest(banner=banner):
                    output, errors = io.StringIO(), io.StringIO()
                    env = {"PATH": str(root), "SYNTHETIC_VERSION_BANNER": banner}
                    with mock.patch.dict(os.environ, env), \
                         mock.patch.object(backend, "selected_backend", side_effect=AssertionError("backend lookup")), \
                         mock.patch.object(backend, "load_profile", side_effect=AssertionError("profile lookup")), \
                         contextlib.redirect_stdout(output), contextlib.redirect_stderr(errors):
                        code = backend.main(["cursor-preflight"])
                    self.assertEqual(code, expected)
                    if code == 0:
                        self.assertEqual(json.loads(output.getvalue()), {"executable": str(executable)})
                        self.assertEqual(errors.getvalue(), "")
                    else:
                        self.assertEqual(output.getvalue(), "")
                        error = json.loads(errors.getvalue())["error"]
                        self.assertIn("did not identify a supported Cursor CLI executable", error)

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
        self.engine.claude_quota_snapshot = None
        self.checked = {'integrity':'verified','committed_status':'verified','revision':7,'state':'active',
                        'record_sha256':self.digest}
        self.engine.call = mock.Mock(return_value=dict(self.checked))
        self.args = argparse.Namespace(assignment='review-1')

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


class CursorRecoveryTests(unittest.TestCase):
    def setUp(self):
        self.path = Path('/fixture/host/terminal.json')
        self.artifact = 'a' * 64
        self.packet = 'b' * 64
        self.assignment = {
            'spec': {'id': 'review-1', 'role': 'reviewer', 'packet': self.packet,
                     'output_destination': str(self.path)},
            'requested': {'transport': 'cursor-cli'},
            'state': 'completed',
            'observations': [{'receipt': {'state': 'completed', 'invocation': 'cursor-session', 'exit_code': 0}}],
        }
        self.state = {'assignments': [self.assignment], 'current_artifact': self.artifact,
                      'packets': [{'id': self.packet, 'spec': {'purpose': 'review', 'artifact': self.artifact}}]}
        self.review = backend.review_output_template('review-1', self.packet, self.artifact)
        self.payload = json.dumps(self.review, indent=2).encode() + b'\n'

    def test_accepts_plain_progress_prefix_and_preserves_the_json_bytes(self):
        for prose in ("I'll read the complete diff.", 'I’ll check 2 files.\n'):
            with self.subTest(prose=prose):
                prefix = prose.encode('utf-8')
                raw = prefix + self.payload
                offset = backend.cursor_review_offset(self.state, self.path, raw)
                self.assertEqual(offset, len(prefix))
                self.assertEqual(raw[offset:], self.payload)

    def test_leaves_clean_json_and_rejects_ambiguous_framing(self):
        malformed = (self.payload, b' \n'+self.payload, b'another {object} '+self.payload,
                     b'null '+self.payload, b'null\ntrue\n'+self.payload, b'Progress.\nnull\n'+self.payload,
                     b'Progress.\r 1 true\r'+self.payload,
                     b'Progress.\n"separate string"\n'+self.payload, b'9'*5000+b' progress '+self.payload,
                     b'[note] '+self.payload, b'\x00note '+self.payload,
                     b'Note: ```json\n'+self.payload+b'```', b'Progress.'+self.payload+b' more',
                     b'Progress.'+self.payload+self.payload, b'Progress.'+self.payload[:-2],
                     b'Progress.'+self.payload.replace(b'"schema_version": 1',
                                                        b'"schema_version": 1, "schema_version": 1'),
                     b'Progress.'+self.payload.replace(b'"schema_version": 1', b'"schema_version": NaN'),
                     b'Progress.'+self.payload.replace(b'"schema_version": 1', b'"schema_version": true'))
        for raw in malformed:
            with self.subTest(raw=raw[:65]):
                self.assertEqual(backend.cursor_review_offset(self.state, self.path, raw), 0)

    def test_requires_matching_review_identities_and_registered_output(self):
        for key in ('assignment', 'packet', 'artifact'):
            with self.subTest(key=key):
                raw = b'Leading prose.' + json.dumps(dict(self.review, **{key: 'other'})).encode()
                self.assertEqual(backend.cursor_review_offset(self.state, self.path, raw), 0)
        for path in (self.path.with_name('copied.json'), self.path):
            with self.subTest(path=path):
                state = copy.deepcopy(self.state)
                if path == self.path:
                    state['current_artifact'] = 'c'*64
                self.assertEqual(backend.cursor_review_offset(state, path, b'Leading prose.' + self.payload), 0)

    def test_requires_a_successful_completed_cursor_review_receipt(self):
        changes = (
            lambda a: a['requested'].update(transport='antigravity-cli'),
            lambda a: a['requested'].update(transport='codex-native'),
            lambda a: a['requested'].update(transport='claude-cli'),
            lambda a: a['spec'].update(role='writer'),
            lambda a: a.update(state='launching'),
            lambda a: a.update(observations=[]),
            lambda a: a['observations'][-1]['receipt'].update(state='running'),
            lambda a: a['observations'][-1]['receipt'].update(exit_code=None),
            lambda a: a['observations'][-1]['receipt'].update(exit_code=1),
            lambda a: a['observations'][-1]['receipt'].update(invocation=None),
        )
        for change in changes:
            with self.subTest(change=change):
                state = copy.deepcopy(self.state)
                change(state['assignments'][0])
                self.assertEqual(backend.cursor_review_offset(state, self.path, b'Leading prose.' + self.payload), 0)


@unittest.skipUnless(os.environ.get('AGENTS_COLLAB_TEST_BINARY'),'set explicit real CLI for offline engine tests')
class NativeDispatchEngineTests(unittest.TestCase):
    def setUp(self):
        self.temp=tempfile.TemporaryDirectory();self.addCleanup(self.temp.cleanup)
        self.root=Path(self.temp.name).resolve();self.repo=self.root/'repo';self.repo.mkdir()
        subprocess.run(['git','init','-q',str(self.repo)],check=True)
        (self.repo/'source.txt').write_text('immutable original source\n')
        subprocess.run(['git','-C',str(self.repo),'add','.'],check=True)
        subprocess.run(['git','-C',str(self.repo),'-c','user.name=Fixture','-c','user.email=fixture@example.invalid','commit','-qm','base'],check=True)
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

    def test_cursor_dispatch_and_offline_result_import(self):
        profile = json.loads(self.profile.read_text())
        profile["agents"]["reviewer"] = {
            "model": "grok-example-medium", "transport": "cursor-cli",
            "reasoning": "interface-default",
        }
        self.profile.write_text(json.dumps(profile))
        record, context, output, _ = self.prepared("reviewer")
        cursor = self.root / "cursor-agent"
        cursor.write_text('#!/bin/sh\n[ "$*" = --version ] || exit 99\nprintf "2026.11.22-e9042b2\\n"\n')
        cursor.chmod(0o700)
        (self.root / "agent").symlink_to(cursor.name)
        before = inventory(self.root)
        with mock.patch.dict(os.environ, {"PATH": str(self.root) + os.pathsep + os.environ["PATH"]}):
            code, out, err = self.invoke("cursor-dispatch", "--record", record, "--assignment", "job-1")
        self.assertEqual(code, 0, err)
        dispatch = json.loads(out)
        self.assertEqual((dispatch["packet"], dispatch["artifact"]), (context["packet"], context["artifact"]))
        self.assertEqual(dispatch["argv"], [
            str(cursor), "--print", "--trust", "--mode", "ask", "--sandbox", "enabled",
            "--model", "grok-example-medium", "--output-format", "stream-json",
        ])
        self.assertEqual(dispatch["workspace_config"]["permissions"]["allow"], [])
        self.assertIn("Shell(*)", dispatch["workspace_config"]["permissions"]["deny"])
        self.assertIn("Write(**)", dispatch["workspace_config"]["permissions"]["deny"])
        self.assertIn("immutable original source\n", dispatch["message"])
        self.assertTrue(dispatch["message"].endswith("\nEnd of frozen collaboration context."))
        self.assertEqual(inventory(self.root), before)

        result = dispatch["final_output"]["template"]
        result.update(verdict="pass", limits="Offline fixture", fresh_session="Synthetic session",
                      automatic_context="None", tool_boundary="Review only")
        result["verification"][0]["description"] = "Read the synthetic case"
        result_file = output.parent / "result.json"
        result_file.write_text(json.dumps(result))
        code, _, err = self.invoke(
            "observe", "--record", record, "--assignment", "job-1", "--state", "completed",
            "--invocation", "synthetic-cursor-session", "--interface-model", "grok-example-medium",
            "--exit-code", "0", "--boundary-observations", "Synthetic terminal envelope",
        )
        self.assertEqual(code, 0, err)
        code, out, err = self.invoke("import-review", "--record", record, "--input", str(result_file))
        self.assertEqual(code, 0, err)
        self.assertTrue(json.loads(out)["valid_review"])

    def test_cursor_dispatch_refuses_agent_alias_to_grok_build(self):
        profile = json.loads(self.profile.read_text())
        profile["agents"]["reviewer"] = {"model": "grok-example-medium", "transport": "cursor-cli",
                                          "reasoning": "interface-default"}
        self.profile.write_text(json.dumps(profile))
        record, _, output, _ = self.prepared("reviewer")
        grok = self.root / "grok"
        grok.write_text('''#!/bin/sh
printf '%s\\n' "$*" >> "$0.calls"
[ "$*" = --version ] && [ "$PWD" = / ] || exit 99
[ -z "${XAI_API_KEY+x}" ] && [ -z "${GROK_AUTH_PROVIDER_COMMAND+x}" ] || exit 99
[ "$GROK_HOME" = "/synthetic-grok-home" ] || exit 99
[ "$GROK_DISABLE_AUTOUPDATER" = 1 ] && [ "$GROK_WORKFLOWS" = 0 ] || exit 99
[ "$GROK_TELEMETRY_ENABLED" = 0 ] && [ "$GROK_TELEMETRY_TRACE_UPLOAD" = 0 ] || exit 99
printf 'grok 1.0.96 (d7d7ffad0170) [stable]\\n'
''')
        grok.chmod(0o700)
        (self.root / "agent").symlink_to(grok.name)
        before = inventory(output.parent)
        with mock.patch.dict(os.environ, {
            "PATH": str(self.root) + os.pathsep + os.environ["PATH"],
            "GROK_HOME": "/synthetic-grok-home",
            "XAI_API_KEY": "synthetic-override",
            "GROK_AUTH_PROVIDER_COMMAND": "synthetic-override",
            "GROK_TELEMETRY_ENABLED": "1",
            "GROK_WORKFLOWS": "1",
        }):
            code, out, err = self.invoke("cursor-dispatch", "--record", record, "--assignment", "job-1")
        self.assertEqual((code, out), (1, ""))
        self.assertIn("did not identify a supported Cursor CLI executable", json.loads(err)["error"])
        self.assertNotIn("immutable original source", err)
        self.assertEqual(grok.with_suffix(".calls").read_text(), "--version\n")
        self.assertEqual(before, inventory(output.parent))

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

    def test_cursor_import_recovers_one_review_and_preserves_the_original(self):
        profile = json.loads(self.profile.read_text())
        profile['agents']['reviewer'] = {'model': 'grok-example-medium', 'transport': 'cursor-cli',
                                        'reasoning': 'interface-default'}
        self.profile.write_text(json.dumps(profile))
        record, context, context_file, _ = self.prepared('reviewer')
        output = context_file.with_name('result.json')
        review = backend.review_output_template('job-1', context['packet'], context['artifact'])
        review.update(verdict='pass', limits='Synthetic', fresh_session='Fresh',
                      automatic_context='None', tool_boundary='Read only')
        review['verification'][0]['description'] = 'The frozen source was read.'
        payload = json.dumps(review, indent=2).encode() + b'\n'
        prefix = 'I’ll compare 2 versions before reporting.'.encode()
        raw = prefix + payload
        output.write_bytes(raw)
        code, _, err = self.invoke('observe', '--record', record, '--assignment', 'job-1', '--state', 'completed',
                                   '--invocation', 'synthetic-cursor-session', '--exit-code', '0',
                                   '--boundary-observations', 'Synthetic completed terminal envelope')
        self.assertEqual(code, 0, err)

        refused = ((output.with_name('copied.json'), raw),
                   (output, b'null\ntrue\n' + payload),
                   (output, b'Progress.\nnull\n' + payload),
                   (output, b'9' * 5000 + b' progress ' + payload))
        for path, content in refused:
            with self.subTest(path=path.name, prefix=content[:10]):
                path.write_bytes(content)
                code, out, err = self.invoke('import-review', '--record', record, '--input', str(path))
                self.assertEqual(code, 1, err)
                value = json.loads(out)
                self.assertNotIn('cursor_recovery', value)
                original = value['result']['result']['original']
                self.assertEqual((Path(record) / 'objects' / original).read_bytes(), content)

        invalid_payload = payload.replace(b'"verdict": "pass"', b'"verdict": "invalid"')
        output.write_bytes(prefix + invalid_payload)
        code, out, err = self.invoke('import-review', '--record', record, '--input', str(output))
        self.assertEqual(code, 1, err)
        rejected = json.loads(out)
        self.assertFalse(rejected['valid_review'])
        recovery = rejected['cursor_recovery']
        self.assertEqual(Path(recovery['original_path']).read_bytes(), prefix + invalid_payload)
        self.assertEqual(recovery['original_sha256'], backend.safe.digest(prefix + invalid_payload))
        self.assertEqual(recovery['review_sha256'], backend.safe.digest(invalid_payload))
        self.assertEqual((Path(record) / 'objects' / recovery['review_sha256']).read_bytes(), invalid_payload)
        self.assertEqual(json.loads(Path(rejected['workflow']).read_text())['cursor_recovery'], recovery)

        output.write_bytes(raw)
        code, out, err = self.invoke('import-review', '--record', record, '--input', str(output))
        self.assertEqual(code, 0, err or out)
        result = json.loads(out)
        self.assertTrue(result['valid_review'])
        recovery = result['cursor_recovery']
        self.assertEqual(recovery['removed_prefix_bytes'], len(prefix))
        self.assertEqual(recovery['original_sha256'], backend.safe.digest(raw))
        self.assertEqual(recovery['review_sha256'], backend.safe.digest(payload))
        self.assertEqual(output.read_bytes(), raw)
        self.assertEqual(Path(recovery['original_path']).read_bytes(), raw)
        self.assertEqual(json.loads(Path(result['workflow']).read_text())['cursor_recovery'], recovery)
        self.assertEqual((Path(record) / 'objects' / recovery['review_sha256']).read_bytes(), payload)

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
                with mock.patch.object(backend, 'read_capabilities') as capability:
                    code, out, err = self.invoke(*args)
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
