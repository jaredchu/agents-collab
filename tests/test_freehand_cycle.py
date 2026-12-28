"""Exercise the Freehand lead example without launching any model."""
import json
import os
from pathlib import Path
import re
import shutil
import subprocess
import sys
import tempfile
import unittest

from test_review_integration import backend, make_repo


SKILL = Path(__file__).resolve().parents[1] / 'skills/agents-collab'
HELPER = SKILL / 'scripts/backend.py'


class FreehandCycle(unittest.TestCase):
    def test_documented_shell_helper_preserves_arguments(self):
        guide = (SKILL / 'references/backend.md').read_text(encoding='utf-8')
        self.assertFalse(re.search(r'\$B\s', guide), 'do not rely on shell word splitting')
        helper, = re.findall(r'^ac_backend\(\).*$', guide, re.M)
        initial = guide.split('## Initial cycle\n', 1)[1].split('### Review coverage guard', 1)[0]
        self.assertIn('[shell function](#select-the-backend)', initial)
        self.assertIn('\n## Select the backend\n', guide)
        for block in re.findall(r'```sh\n(.*?)```', initial, re.S):
            self.assertNotIn('#', block, 'interactive zsh treats comments as arguments')
        with tempfile.TemporaryDirectory() as root:
            skill = Path(root) / 'test skill'
            (skill / 'scripts').mkdir(parents=True)
            (skill / 'scripts/backend.py').write_text('import sys,json;print(json.dumps(sys.argv[1:]))')
            env = dict(os.environ, SKILL_DIR=str(skill))
            env.pop('BASH_ENV', None)
            env.pop('ENV', None)
            shells = [shutil.which(name) for name in ('sh', 'bash', 'zsh')]
            for shell in filter(None, shells):
                with self.subTest(shell=shell):
                    result = subprocess.run([shell, '-fc', helper + '\nac_backend start --scope "two words"'],
                                            env=env,
                                            capture_output=True, text=True, check=True)
                    self.assertEqual(json.loads(result.stdout), ['start', '--scope', 'two words'])

    def test_packet_only_keeps_effort_and_empty_tools_argument(self):
        for effort in ('interface-default', 'high'):
            with self.subTest(effort=effort):
                request = dict(model='synthetic', reasoning=effort)
                normal = backend.claude_reviewer_argv(request, None)
                strict = backend.claude_reviewer_argv(request, None, packet_only=True)
                self.assertNotIn('--tools', normal)
                self.assertEqual(strict, normal[:-2] + [
                    '--tools', '', '--permission-mode', 'dontAsk', '--no-session-persistence',
                    '--mcp-config', '{"mcpServers":{}}'])
                if effort == 'high':
                    self.assertEqual(strict[strict.index('--effort') + 1], 'high')
                else:
                    self.assertNotIn('--effort', strict)

    @unittest.skipUnless(os.environ.get('AGENTS_COLLAB_TEST_BINARY'), 'requires the record CLI')
    def test_packet_only_changes_reviewer_controls_not_frozen_input(self):
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp).resolve()
            repo = make_repo(root, {'guide.md': 'example', 'test.txt': 'acceptance check'})
            config, profile = root / 'backend.json', root / 'profile.json'
            config.write_text(json.dumps(dict(version=1, mode='cli', binary=str(
                Path(os.environ['AGENTS_COLLAB_TEST_BINARY']).resolve()))))
            data = json.loads((SKILL / 'examples/profile.example.json').read_text())
            (root / 'records').mkdir(mode=0o700)
            data['records_root'] = str(root / 'records')
            for name in ('writer', 'reviewer'):
                data['agents'][name] = dict(transport='claude-cli', model='synthetic', reasoning='auto')
            data['review']['candidates'] = ['reviewer']
            profile.write_text(json.dumps(data))

            def run(*args, error=False):
                result = subprocess.run([sys.executable, '-B', HELPER, '--config', config, '--profile', profile,
                                         *args], capture_output=True, text=True)
                self.assertEqual(result.returncode, int(error), result.stderr)
                return result.stderr if error else json.loads(result.stdout)

            for role in ('reviewer', 'writer'):
                with self.subTest(role=role):
                    task = run('start', '--repository', repo, '--project', 'demo', '--task', role,
                               '--writer', 'current-session' if role == 'reviewer' else 'writer',
                               '--reviewer', 'reviewer', '--scope', 'guide.md', '--scope', 'test.txt',
                               '--criterion', 'C1=check', '--boundary', 'Offline only')
                    host = Path(task['host'])
                    record = ['--record', task['record']]
                    (host / 'brief').write_text('Synthetic offline check')
                    packet = run('context', *record, '--purpose', 'review' if role == 'reviewer' else 'writer_context',
                                 '--paths', 'guide.md', '--paths', 'test.txt', '--quiescence', 'Idle',
                                 '--instructions', host / 'brief', '--output', host / 'source')
                    run('assignment', *record, '--id', 'job', '--agent', role, '--role', role,
                        '--packet', packet['packet'], '--output-destination', host / 'terminal')
                    command = ['claude-dispatch', *record, '--assignment', 'job']
                    before = run('show', *record)['record']['revision']
                    ordinary = run(*command)
                    if role == 'writer':
                        self.assertNotIn('argv', ordinary)
                        self.assertIn('reviewer', run(*command, '--packet-only', error=True))
                    else:
                        strict = run(*command, '--packet-only')
                        self.assertNotIn('--tools', ordinary['argv'])
                        self.assertEqual(strict['argv'][strict['argv'].index('--tools') + 1], '')
                        for key in ('message', 'message_sha256', 'packet', 'artifact', 'effort_resolution'):
                            self.assertEqual(strict[key], ordinary[key])
                    self.assertEqual(run('show', *record)['record']['revision'], before)
