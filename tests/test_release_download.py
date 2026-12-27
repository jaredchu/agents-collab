"""Offline tests: no provider credentials, DNS, live site or Git remote."""

import hashlib
import json
import os
import subprocess
import tempfile
import unittest
from pathlib import Path
from unittest.mock import patch

from scripts import verify_release_download as gate


class ReleaseDownload(unittest.TestCase):
    def setUp(self):
        tmp = tempfile.TemporaryDirectory()
        self.addCleanup(tmp.cleanup)
        self.addCleanup(os.chdir, os.getcwd())
        os.chdir(tmp.name)
        self.zip = b'new release'
        self.expected = hashlib.sha256(self.zip).hexdigest()
        self.output = Path('output')
        self.before = 'a' * 40
        self.tag = 'v1.2.3-preview.4'
        self.page = f'<a href="{gate.RELEASES}{self.tag}/{gate.ZIP}">Skill</a>'
        Path('dist/downloads').mkdir(parents=True)
        Path('dist/index.html').write_text(self.page)
        (Path('dist/downloads') / gate.ZIP).write_bytes(self.zip)
        environment = patch.dict(os.environ, GITHUB_OUTPUT=str(self.output),
                                 CLOUDFLARE_PURGE_TOKEN='test-token', CLOUDFLARE_ZONE_ID='f' * 32)
        environment.start()
        self.addCleanup(environment.stop)
        self.calls = []
        self.responses = []
        mock = patch.object(subprocess, 'run', side_effect=self.curl)
        mock.start()
        self.addCleanup(mock.stop)

    def curl(self, args, *, input, stdout, check):
        self.assertEqual(args[:2], ['curl', '-q'])
        self.assertTrue(check)
        self.assertNotIn('test-token', ' '.join(args))
        self.calls.append((args, input))
        code, body = self.responses.pop(0)
        Path(args[args.index('--output') + 1]).write_bytes(body)
        return subprocess.CompletedProcess(args, 0, stdout=code)

    def test_promotion_and_manual_recovery(self):
        previous = self.page.replace(self.tag, 'v1.2.2')
        with patch.object(subprocess, 'check_output', return_value=previous.encode()) as git:
            self.responses = [(b'200', self.zip)] * 2
            gate.prepare(self.before)
            gate.prepare(None)
            git.assert_called_once_with(['git', 'show', self.before + ':website/index.html'])
        self.assertEqual(self.output.read_text(), f'sha256={self.expected}\n' * 2)
        for args, data in self.calls:
            self.assertEqual(args[-1], gate.RELEASES + self.tag + '/' + gate.ZIP)
            self.assertIn('--location', args)
            self.assertIsNone(data)

    def test_ordinary_push_needs_no_release_request(self):
        with patch.object(subprocess, 'check_output', return_value=self.page.encode()):
            gate.prepare(self.before)
        self.assertFalse(self.output.exists())
        self.assertFalse(self.calls)

    def test_missing_push_base_and_curl_failure_abort(self):
        failure = subprocess.CalledProcessError(1, 'fixture')
        with patch.object(subprocess, 'check_output', side_effect=failure):
            with self.assertRaises(subprocess.CalledProcessError):
                gate.prepare(self.before)
        with patch.object(subprocess, 'run', side_effect=failure) as curl:
            with self.assertRaises(subprocess.CalledProcessError):
                gate.purge_and_verify(self.expected)
        self.assertEqual(curl.call_count, 1)
        self.assertTrue(curl.call_args.kwargs['check'])
        self.assertFalse(self.output.exists())

    def test_bad_reference_stops_before_output(self):
        for code, body in [(b'404', self.zip), (b'200', b'other')]:
            self.responses = [(code, body)]
            with self.assertRaises(ValueError):
                gate.prepare(None)
            self.assertFalse(self.output.exists())
        for page in ['', self.page + self.page.replace(self.tag, 'v2.0.0'),
                     self.page.replace(self.tag, '../wrong')]:
            with self.assertRaises(ValueError):
                gate.release_tag(page)

    def test_purge_exact_files_and_single_unconditional_get(self):
        self.responses = [(b'200', b'{"success":true}'), (b'200', self.zip)]
        gate.purge_and_verify(self.expected)
        (purge, auth), (get, data) = self.calls
        self.assertEqual(purge[-1], 'https://api.cloudflare.com/client/v4/zones/' + 'f' * 32 + '/purge_cache')
        self.assertNotIn('--location', purge)
        self.assertIn('@-', purge)
        self.assertEqual(auth, b'Authorization: Bearer test-token\n')
        self.assertEqual(json.loads(purge[purge.index('--data') + 1]), {'files': [
            'https://agents-collab.com/downloads/agents-collab-skill.zip',
            'https://agents-collab.com/downloads/SHA256SUMS']})
        self.assertEqual(get[-1], 'https://agents-collab.com/downloads/agents-collab-skill.zip')
        self.assertIsNone(data)
        for option in ['--header', '--data', '--location', '--retry', '--head']:
            self.assertNotIn(option, get)

    def test_failed_purge_prevents_download(self):
        for status, response in [(b'403', b'{"success":true}'), (b'200', b'{"success":false}'),
                                 (b'200', b'{"success":1}'), (b'200', b'not json')]:
            self.calls.clear()
            self.responses = [(status, response)]
            with self.subTest(response=response), patch.dict(os.environ), self.assertRaises(ValueError):
                gate.purge_and_verify(self.expected)
            self.assertEqual(len(self.calls), 1)

    def test_reject_stale_bytes_redirect_and_partial_response(self):
        for status, body in [(b'200', b'stale'), (b'302', self.zip), (b'206', self.zip)]:
            self.calls.clear()
            self.responses = [(b'200', b'{"success":true}'), (status, body)]
            with self.subTest(status=status), patch.dict(os.environ), self.assertRaises(ValueError):
                gate.purge_and_verify(self.expected)
            self.assertEqual(len(self.calls), 2)

    def test_missing_or_invalid_configuration_sends_nothing(self):
        for key, value in [('CLOUDFLARE_PURGE_TOKEN', ''), ('CLOUDFLARE_PURGE_TOKEN', 'bad\nheader'),
                           ('CLOUDFLARE_ZONE_ID', '../other')]:
            with patch.dict(os.environ, {key: value}), self.assertRaises(ValueError):
                gate.purge_and_verify(self.expected)
        with self.assertRaises(ValueError):
            gate.purge_and_verify('')
        self.assertFalse(self.calls)


class DeploymentWorkflow(unittest.TestCase):
    def test_release_steps_and_secret_scope(self):
        # Check the critical wiring without adding a YAML dependency to the portable suite.
        path = Path(__file__).resolve().parents[1] / '.github/workflows/deploy-site.yml'
        workflow = path.read_text(encoding='utf-8')
        self.assertIn('default: false', workflow.split('verify_release:', 1)[1].split('permissions:', 1)[0])
        steps = workflow.split('      - name: ')

        def index(marker):
            match, = [i for i, step in enumerate(steps) if marker in step]
            return match

        prepare = index('verify_release_download.py prepare')
        deploy = index('wrangler@')
        freshness = index('id: verification_freshness')
        purge = index('verify_release_download.py verify')
        compare = index('Verify live files match checked build')
        self.assertTrue(prepare < index('id: freshness') < deploy < freshness < purge < compare)
        self.assertIn("github.event_name == 'push'", steps[prepare])
        self.assertIn("github.event_name == 'workflow_dispatch' && inputs.verify_release", steps[prepare])
        self.assertIn("steps.freshness.outputs.current == 'true'", steps[deploy])
        self.assertIn("steps.verification_freshness.outputs.current == 'true' && steps.release.outputs.sha256 != ''",
                      steps[purge])
        self.assertEqual(index('secrets.CLOUDFLARE_PURGE_TOKEN'), purge)
        self.assertIn('!cancelled()', steps[compare])
        self.assertIn("steps.verification_freshness.outputs.current == 'true'", steps[compare])
        self.assertIn('-n "$RELEASE_SHA256" && "$file" == dist/downloads/agents-collab-skill.zip', steps[compare])
