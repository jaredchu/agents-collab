"""Offline tests only: a fictional host launcher, never a model or an account."""
import json
import os
from pathlib import Path
import subprocess
import sys
import tempfile
import time
import unittest
from unittest import mock

from test_freehand_review import FreeHandEngineCase, MODEL, SESSION, stream
import scheduled_worker as worker


def scheduled(project):
    return dict(SCHEDULED_JOB='fiction', SCHEDULED_SLOT='2026-02-01T03:00:00.000000+00:00',
                SCHEDULED_PROJECT=str(project), SCHEDULED_DEADLINE_MONOTONIC=str(time.monotonic()+60),
                FREEHAND_SESSION='/fixture/lead')


HAS_WAITID = all(hasattr(os, name) for name in ('waitid', 'P_PID', 'WNOWAIT', 'WEXITED', 'WNOHANG'))


class LocalTests(unittest.TestCase):
    def test_missing_nonreaping_wait_refused(self):
        with mock.patch.object(worker, 'os', object()), self.assertRaisesRegex(ValueError, 'waitid'):
            worker.check_platform()

    def test_cleanup_permission_error_only_for_sole_exited_leader_on_mac(self):
        with mock.patch.object(worker.os, 'killpg', side_effect=PermissionError), \
                mock.patch.object(worker.sys, 'platform', 'darwin'), \
                mock.patch.object(worker.subprocess, 'check_output') as states:
            states.return_value = b'9 9 Z\n10 4 R\n'
            worker.stop_group(9)
            for output in [b'', b'9 9 S\n', b'9 9 Z\n12 9 R\n', b'11 9 Z\n']:
                states.return_value = output
                with self.assertRaises(PermissionError):
                    worker.stop_group(9)
            with mock.patch.object(worker.sys, 'platform', 'linux'), self.assertRaises(PermissionError):
                worker.stop_group(9)

    def test_invalid_context(self):
        with tempfile.TemporaryDirectory() as tmp:
            good = scheduled(Path(tmp).resolve())
            for k, value in [('SCHEDULED_JOB', '../else'), ('SCHEDULED_SLOT', '2026-01-01'),
                             ('SCHEDULED_PROJECT', tmp + '/missing'), ('FREEHAND_SESSION', ''),
                             *[('SCHEDULED_DEADLINE_MONOTONIC', v) for v in ('0', 'nan', 'inf', '1e30')]]:
                with self.subTest(k=k, value=value), mock.patch.dict(os.environ, {**good, k: value}):
                    with self.assertRaises(ValueError):
                        worker.context()
            with mock.patch.dict(os.environ, {}, clear=True), self.assertRaises(KeyError):
                worker.context()

    @unittest.skipUnless(HAS_WAITID, 'needs non-reaping waitid')
    def test_expiry_and_overflow(self):
        for code, cap, error in [('import time; time.sleep(10)', 0.25, TimeoutError),
                                 ('print("x"*4096)', 3, ValueError)]:
            with tempfile.TemporaryDirectory() as tmp, mock.patch.object(worker.backend, 'MAX_INPUT', 128):
                folder = Path(tmp)
                (folder/'runner.py').write_text(code)
                (folder/'request.json').write_text('{}')
                with self.assertRaises(error):
                    worker.supervise(folder, time.monotonic()+cap, time.time()+5, worker.safe.digest(code.encode()))
                self.assertLessEqual((folder/'events').stat().st_size, 128)
        with self.assertRaises(TimeoutError):
            worker.remaining(time.monotonic()+10, time.time()-1)

    def test_refuse_bad_terminal(self):
        dispatch = {'role': 'reviewer', 'requested': {'model': MODEL}}
        for raw in (stream('text', session={'resumed': True}), stream('text', result={'model': 'other'}),
                    stream('text', middle=[{'type': 'tool_start'}]), stream('text') * 2, stream('')):
            with self.assertRaises(ValueError):
                worker.terminal(raw, dispatch, 'high')
        writer = dict(dispatch, role='writer', message_sha256='a'*64)
        result = dict(model=MODEL, effort='high', message_sha256='a'*64, isolated=True, fresh=True,
                      tools=[], session_id='synthetic', summary='fixture')
        for bad in (dict(isolated=False), dict(fresh=False), dict(tools=['one']), dict(effort='low'),
                    dict(message_sha256='b'*64), dict(session_id='')):
            with self.assertRaises(ValueError):
                worker.terminal(json.dumps({**result, **bad}), writer, 'high')


@unittest.skipUnless(os.environ.get('AGENTS_COLLAB_TEST_BINARY'), 'set explicit real CLI for offline engine tests')
@unittest.skipUnless(HAS_WAITID, 'needs non-reaping waitid')
class BoundTests(FreeHandEngineCase):
    def setUp(self):
        super().setUp()
        data = json.loads(self.profile.read_text())
        data['agents']['writer'] = dict(transport='claude-cli', model='fixture-writer', reasoning='high')
        self.profile.write_text(json.dumps(data))
        settings = self.root / 'settings'
        settings.mkdir()
        self.policy = settings / 'scheduled-workers.json'
        self.runner = settings / 'fixture.py'
        for patch in (mock.patch.object(worker, 'SETTINGS', self.root), mock.patch.object(worker, 'POLICY', self.policy),
                      mock.patch.dict(os.environ, scheduled(self.repo))):
            patch.start()
            self.addCleanup(patch.stop)

    def stage(self, role, code=None):
        launched = self.ok('start', '--repository', str(self.repo), '--project', 'fixture', '--task', 'scheduled',
                           '--writer', 'writer', '--reviewer', 'reviewer', '--scope', 'source.txt',
                           '--criterion', 'C1=Check fixture', '--boundary', 'No external service')
        self.record, self.host = launched['record'], Path(launched['host'])
        self.output = self.host / 'out.txt'
        instructions = self.host / 'instruction.txt'
        instructions.write_text('Read this fictional document.')
        ctx = self.ok('context', '--record', self.record, '--purpose', 'review' if role=='reviewer' else 'writer_context',
                      '--paths', 'source.txt', '--omit-other-paths', 'Unrelated', '--quiescence', 'Idle',
                      '--instructions', str(instructions), '--output', str(self.host / 'ctx.txt'))
        self.ok('assignment', '--record', self.record, '--id', 'first', '--packet', ctx['packet'],
                '--agent', role, '--role', role, '--output-destination', str(self.output))
        transport = 'freehand-cli' if role=='reviewer' else 'claude-cli'
        dispatch = self.ok(transport.split('-')[0]+'-dispatch', '--record', self.record, '--assignment', 'first')
        effort = 'medium' if role=='reviewer' else 'high'
        setup = '''import hashlib, json, os, sys
r=json.load(sys.stdin)
d=r['dispatch']
assert r['run']['job']=='fiction' and r['run']['session']
assert 'FREEHAND_SESSION' not in os.environ
assert hashlib.sha256(d['message'].encode()).hexdigest()==d['message_sha256']
'''
        if code is None and role=='reviewer':
            review = dispatch['final_output']['template']
            review.update(verdict='pass', limits='Synthetic', fresh_session='Fixture', automatic_context='None',
                          tool_boundary='No tools')
            review['verification'][0]['description'] = 'Read the synthetic frozen source.'
            self.summary = json.dumps(review)
            code = 'sys.stdout.buffer.write(' + repr(stream(self.summary)) + ')'
        elif code is None:
            self.summary = 'Exact fictional proposal: résumé.\n'
            code = '''print(json.dumps(dict(session_id='fiction-writer', model='fixture-writer', isolated=True,
 effort=r['effort'], tools=[], fresh=True, message_sha256=d['message_sha256'], summary=%r)))''' % self.summary
        self.runner.write_text(setup+code)
        self.runner.chmod(0o600)
        self.rule = dict(job='fiction', project=str(self.repo), record_project='fixture', role=role, agent=role,
                         transport=transport, model=dispatch['requested']['model'], effort=effort, seconds=5,
                         runner=str(self.runner), sha256=worker.safe.digest(self.runner.read_bytes()))
        self.policy.write_text(json.dumps([self.rule]))
        self.policy.chmod(0o600)

    def test_writer(self):
        self.stage('writer')
        receipt = worker.run(self.record, 'first')
        self.assertFalse(receipt['review_imported'])
        self.assertEqual(self.output.read_text(), self.summary)
        state = self.show(self.record)['record']
        self.assertEqual(state['assignments'][0]['state'], 'completed')
        self.assertFalse(state['reviews'])
        self.assertEqual(state['state'], 'active')
        with self.assertRaises(ValueError):
            worker.run(self.record, 'first')

    def test_reviewer(self):
        self.stage('reviewer')
        receipt = worker.run(self.record, 'first')
        self.assertTrue(receipt['review_imported'])
        self.assertEqual(receipt['verdict'], 'pass')
        self.assertFalse(receipt['task_accepted'])
        self.assertEqual(receipt['session'], SESSION)
        self.assertEqual(self.output.read_text(), self.summary)
        self.assertEqual(len(self.show(self.record)['record']['reviews']), 1)
        self.assertEqual(self.ok('check', '--record', self.record)['integrity'], 'verified')

    def test_no_authority_from_context(self):
        self.stage('writer')
        self.policy.unlink()
        with self.assertRaisesRegex(ValueError, 'no scheduled worker policy'):
            worker.run(self.record, 'first')
        for rule in ([], [self.rule]*2, [dict(self.rule, effort='low')], [dict(self.rule, job='other')],
                     [dict(self.rule, sha256='0'*64)], [dict(self.rule, seconds=True)]):
            self.policy.write_text(json.dumps(rule))
            self.policy.chmod(0o600)
            with self.assertRaises(ValueError):
                worker.run(self.record, 'first')
        self.assertFalse(list(self.host.glob('scheduled-*')))

    def test_failure_and_replay(self):
        self.stage('writer', 'sys.exit(7)')
        with self.assertRaises(ValueError):
            worker.run(self.record, 'first')
        with self.assertRaises(FileExistsError):
            worker.run(self.record, 'first')
        self.assertFalse(self.output.exists())
        self.assertEqual(len(list(self.host.glob('scheduled-*/hold.json'))), 1)
        self.assertEqual(self.show(self.record)['record']['assignments'][0]['state'], 'launching')

    def test_writer_then_independent_review_on_same_record(self):
        self.stage('writer')
        written = worker.run(self.record, 'first')
        source = self.repo / 'source.txt'
        source.write_bytes(self.output.read_bytes())  # The test lead, not the proposal worker, applies it.
        ctx = self.ok('context', '--record', self.record, '--purpose', 'review', '--paths', 'source.txt',
                      '--omit-other-paths', 'Unrelated', '--quiescence', 'Writer stopped',
                      '--instructions', str(self.host / 'instruction.txt'), '--output', str(self.host / 'review.txt'))
        self.ok('assignment', '--record', self.record, '--id', 'second', '--packet', ctx['packet'],
                '--agent', 'reviewer', '--role', 'reviewer', '--output-destination', str(self.host / 'review.json'))
        dispatch = self.ok('freehand-dispatch', '--record', self.record, '--assignment', 'second')
        self.assertIn(self.summary, dispatch['message'])
        review = dispatch['final_output']['template']
        review.update(verdict='pass', limits='Synthetic', fresh_session='Fixture', automatic_context='None',
                      tool_boundary='No tools')
        review['verification'][0]['description'] = 'Read the revised synthetic source.'
        self.runner.write_text('import json, sys\nrequest=json.load(sys.stdin)\n'
                               'if request["dispatch"]["message_sha256"]!=%r: sys.exit(2)\n'
                               'sys.stdout.buffer.write(%r)' % (dispatch['message_sha256'], stream(json.dumps(review))))
        second = dict(self.rule, agent='reviewer', role='reviewer', model=MODEL, effort='medium',
                      transport='freehand-cli', sha256=worker.safe.digest(self.runner.read_bytes()))
        self.policy.write_text(json.dumps([second]))
        reviewed = worker.run(self.record, 'second')
        self.assertEqual(reviewed['artifact'], ctx['artifact'])
        self.assertNotEqual(reviewed['artifact'], written['artifact'])
        self.assertNotEqual(reviewed['session'], written['session'])
        self.assertTrue(reviewed['review_imported'])
        self.assertEqual(self.show(self.record)['record']['state'], 'active')

    def test_approval_removed_at_handoff(self):
        self.stage('writer')
        original = worker.backend.render_dispatch

        def revoke(*args):
            result = original(*args)
            self.policy.unlink()
            return result

        with mock.patch.object(worker.backend, 'render_dispatch', side_effect=revoke), \
                mock.patch.object(worker, 'supervise') as launch, self.assertRaises(FileNotFoundError):
            worker.run(self.record, 'first')
        launch.assert_not_called()
        self.assertFalse(self.output.exists())

    def test_runner_cannot_substitute_old_session(self):
        self.stage('reviewer')
        with mock.patch.dict(os.environ, FREEHAND_SESSION='/fiction/'+SESSION), self.assertRaisesRegex(
                ValueError, 'reused session'):
            worker.run(self.record, 'first')
        self.assertFalse(self.output.exists())

    def test_budget_exhausted_before_launch(self):
        self.stage('writer')
        with mock.patch.dict(os.environ, SCHEDULED_DEADLINE_MONOTONIC=str(time.monotonic()+3)), \
                mock.patch.object(worker, 'supervise') as launch, self.assertRaises(TimeoutError):
            worker.run(self.record, 'first')
        launch.assert_not_called()
        self.assertFalse(self.output.exists())

    def assert_stopped(self):
        folder, = self.host.glob('scheduled-*')
        self.assertTrue((folder / 'started').is_file())
        time.sleep(0.9)  # The fictional worker writes a second marker if left alive.
        self.assertFalse((folder / 'continued').exists())
        self.assertTrue((folder / 'hold.json').is_file())
        self.assertFalse((folder / 'receipt.json').exists() or self.output.exists())
        self.assertEqual(self.show(self.record)['record']['assignments'][0]['state'], 'launching')
        with self.assertRaises(FileExistsError):
            worker.run(self.record, 'first')

    markers = '''import time
open('started', 'x').close()
time.sleep(0.75)
open('continued', 'x').close()
'''

    def test_failed_runner_leaving_child(self):
        self.stage('writer', '''import subprocess, time
child = subprocess.Popen([sys.executable, '-I', '-B', '-c', %r], stdin=subprocess.DEVNULL,
                         stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
while not os.path.exists('started') and child.poll() is None:
    time.sleep(.01)
sys.exit(9)
''' % self.markers)
        with self.assertRaisesRegex(ValueError, 'runner did not exit successfully'):
            worker.run(self.record, 'first')
        self.assert_stopped()

    def test_supervisor_termination(self):
        self.stage('writer', self.markers)
        main = '''import sys
from pathlib import Path
sys.path.insert(0, sys.argv[1])
import scheduled_worker as w
w.SETTINGS = Path(sys.argv[2])
w.POLICY = Path(sys.argv[3])
try:
    w.run(sys.argv[4], 'first')
except Exception:
    sys.exit(1)
'''
        with subprocess.Popen([sys.executable, '-I', '-B', '-c', main, str(Path(worker.__file__).parent),
                               str(self.root), str(self.policy), self.record]) as supervisor:
            until = time.monotonic() + 6
            while supervisor.poll() is None and time.monotonic() < until:
                if list(self.host.glob('scheduled-*/started')):
                    break
                time.sleep(.01)
            supervisor.terminate()
            self.assertNotEqual(supervisor.wait(timeout=3), 0)
        self.assert_stopped()

    def stage_finding(self, verdict):
        self.stage('reviewer')
        review = json.loads(self.summary)
        review.update(verdict=verdict, findings=[dict(id='F1', location='source.txt:1', scenario='Synthetic',
                      evidence='Synthetic', uncertainty='None', material=True, recommendation='Revise')])
        self.runner.write_text('import sys\nsys.stdout.buffer.write(%r)' % stream(json.dumps(review)))
        self.policy.write_text(json.dumps([dict(self.rule, sha256=worker.safe.digest(self.runner.read_bytes()))]))

    def test_changes_required_not_acceptance(self):
        self.stage_finding('changes_required')
        result = worker.run(self.record, 'first')
        self.assertTrue(result['review_imported'])
        self.assertEqual(result['verdict'], 'changes_required')
        self.assertFalse(result['task_accepted'])
        state = self.show(self.record)['record']
        self.assertEqual(state['state'], 'active')
        self.assertEqual(len(state['reviews']), 1)

    def test_conflicting_review_fails_import(self):
        self.stage_finding('pass')  # Conflicts with the unresolved material finding.
        with self.assertRaisesRegex(ValueError, 'review import rejected'):
            worker.run(self.record, 'first')
        folder, = self.host.glob('scheduled-*')
        self.assertTrue((folder / 'hold.json').is_file())
        self.assertFalse((folder / 'receipt.json').exists())
        state = self.show(self.record)['record']
        self.assertEqual(state['assignments'][0]['state'], 'completed')
        self.assertFalse(state['reviews'])
        with self.assertRaises(ValueError):
            worker.run(self.record, 'first')
