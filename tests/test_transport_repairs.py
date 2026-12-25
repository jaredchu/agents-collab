"""Transport repairs: Antigravity position witnesses, capability probe, argv and launch intent. Offline, synthetic only."""
import argparse
from copy import deepcopy
import contextlib
import io
import json
import os
from pathlib import Path
import re
import sqlite3
import subprocess
import sys
import tempfile
import unittest
from unittest import mock

REPO = Path(__file__).resolve().parents[1]
SCRIPTS = REPO / 'skills/agents-collab/scripts'
sys.path.insert(0, str(SCRIPTS))
import backend
from test_review_integration import commit, git

WITNESS_LINE = re.compile(r'^(?:Agents-Collab-Checkpoint (\d+)|Agents-Collab-End-Marker): '
                          r'(agy-(?:cp|end)-[0-9a-f]{32})$', re.M)
# The exact bytes inserted for each checkpoint: an added break, the checkpoint line and its break.
CHECKPOINT_FRAME = re.compile(r'\nAgents-Collab-Checkpoint \d+: agy-cp-[0-9a-f]{32}\n')
TAIL = b'last file\ntail end\n'
# What the current record CLI's task check reports for the synthetic snapshot.
RECORD_SHA256 = 'e' * 64
CURRENT_CHECK = {'integrity': 'verified', 'committed_status': 'verified', 'revision': 7, 'state': 'active',
                 'record_sha256': RECORD_SHA256}


class AntigravityMarkerTests(unittest.TestCase):
    def setUp(self):
        temp = tempfile.TemporaryDirectory()
        self.addCleanup(temp.cleanup)
        self.root = Path(temp.name).resolve()
        (self.root / 'objects').mkdir()
        self.engine = backend.Backend.__new__(backend.Backend)
        self.engine.claude_quota_snapshot = None
        self.engine.binary = Path(sys.executable)
        self.engine.record = self.engine.host = self.root
        self.engine.call = mock.Mock(return_value=dict(CURRENT_CHECK))
        self.engine.mutation = mock.Mock(return_value={'result': {'validation': 'valid_structure_only'}})
        self.engine.workflow = self.root / 'workflow.json'
        self.engine.workflow_data = {'steps': []}
        # The synthetic engine stands for a record CLI that agrees on finding identity;
        # tests/test_finding_identity.py covers the agreement check itself.
        agreed = mock.patch.object(backend, 'require_finding_identity')
        agreed.start()
        self.addCleanup(agreed.stop)
        # 72,000 bytes of short lines: more than two checkpoint spans, so two interior checkpoints.
        large = ''.join(f'line {i:05d} ' + 'y' * 60 + '\n' for i in range(1000)).encode()
        self.use('Neutral review', [('source.txt', ('frozen head\n' + 'x' * 2000 + '\nfrozen tail\n').encode()),
                                    ('large.txt', large), ('tail.txt', TAIL)])

    def store(self, value):
        raw = backend.encoded(value) if isinstance(value, dict) else value
        key = backend.safe.digest(raw)
        (self.root / 'objects' / key).write_bytes(raw)
        return key

    def use(self, instructions, files, *, chunked=False):
        """Register a synthetic sealed packet and artifact for the one Antigravity assignment."""
        self.artifact = self.store({'entries': [{'path': path, 'kind': 'file', 'object': self.store(raw)}
                                                for path, raw in files]})
        packet = {'purpose': 'review', 'artifact': self.artifact, 'instructions': instructions}
        if chunked:
            packet['access_policy'] = backend.agy_chunks.ACCESS_POLICY
        self.packet = self.store({'packet': packet})
        self.state = {'state': 'active', 'revision': 7, 'record_sha256': RECORD_SHA256,
                      'current_artifact': self.artifact,
                      'packets': [{'id': self.packet, 'spec': packet}],
                      'assignments': [{'spec': {'id': 'review-1', 'packet': self.packet, 'role': 'reviewer',
                                                'output_destination': str(self.root / 'result.json')},
                                       'state': 'launching', 'observations': [{'receipt': {'invocation': None}}],
                                       'requested': {'transport': 'antigravity-cli', 'model': 'gemini-example',
                                                     'reasoning': 'medium'}}]}

    def chunked_dispatch(self, version=b'1.5.24\n', files=None):
        # The default source crosses two splits, including splits inside three-byte characters.
        self.use('Neutral review', files or [('large.txt', '€'.encode() * 133_333)], chunked=True)
        with mock.patch.object(backend.shutil, 'which', return_value=sys.executable), \
                mock.patch.object(backend, 'version_output', return_value=version), \
                mock.patch.object(backend, 'read_capabilities', return_value={'agy_chunk_import': True}):
            return self.dispatch()

    def test_opt_in_chunks_preserve_witnessed_context_and_limit_each_turn(self):
        result = self.chunked_dispatch()
        self.assertEqual(result['mode'], 'agy-chunks-v1')
        self.assertNotIn('message', result)
        chunks, final = result['turns'][:-1], result['turns'][-1]
        self.assertEqual(len(chunks), 3)
        self.assertIsNone(final['ack'])
        self.assertTrue(all(turn['bytes'] <= 170_000 for turn in result['turns']))
        for turn in result['turns']:
            raw = turn['message'].encode()
            self.assertEqual((len(raw), backend.safe.digest(raw)), (turn['bytes'], turn['sha256']))
        joined = ''.join(turn['message'].split('BEGIN FROZEN SLICE\n', 1)[1].rsplit('\nEND FROZEN SLICE\n', 1)[0]
                         for turn in chunks)
        body, _, marker = backend.agy_witnessed_context(self.engine, 'review-1', self.packet, self.artifact)
        self.assertEqual(joined, body + backend.AGY_END_LABEL + marker + '\n')

    def test_forced_small_control_is_one_exact_slice_with_credit_fallback_off(self):
        # The packet policy forces chunking of a control far below the single-turn limit.
        result = self.chunked_dispatch(files=[('source.txt', 'small é€\U0001F600 control\n'.encode()),
                                              ('tail.txt', TAIL)])
        self.assertEqual(result['mode'], 'agy-chunks-v1')
        chunk, final = result['turns']
        body, echoes, marker = backend.agy_witnessed_context(self.engine, 'review-1', self.packet, self.artifact)
        part = (body + backend.AGY_END_LABEL + marker + '\n').encode()
        self.assertEqual(CHECKPOINT_FRAME.sub('', body).encode(),
                         backend.render_context(self.engine, self.packet, self.artifact))
        identity = f'Assignment: review-1\nPacket-SHA256: {self.packet}\nArtifact-SHA256: {self.artifact}\n'
        ack = 'ACK 1 ' + backend.safe.digest(identity.encode() + b'\x001\x00' + part)[:32]
        message = chunk['message']
        self.assertEqual(chunk['ack'], ack)
        self.assertTrue(message.startswith(f'{identity}Chunk 1 of 1 ({len(part)} UTF-8 bytes).\n'))
        self.assertTrue(message.endswith(f'\nEND FROZEN SLICE\n{ack}\n'))
        self.assertEqual(message.split('BEGIN FROZEN SLICE\n', 1)[1].rsplit('\nEND FROZEN SLICE\n', 1)[0].encode(), part)
        self.assertEqual((chunk['source_bytes'], chunk['source_sha256']), (len(part), backend.safe.digest(part)))
        self.assertEqual(self.visible_echoes(message), echoes)
        # The final turn gives only the count; it repeats no witness value and expects no acknowledgement.
        self.assertIsNone(final['ack'])
        self.assertIn(f'{len(echoes) - 1} checkpoint lines, numbered 1 to {len(echoes) - 1}', final['message'])
        self.assertNotRegex(final['message'], r'agy-(?:cp|end)-[0-9a-f]')
        argv = result['argv']
        settings = json.loads(argv[argv.index('--settings') + 1])
        self.assertIs(settings['useG1Credits'], False)
        self.assertEqual(settings['toolPermission'], 'strict')
        self.engine.mutation.assert_not_called()

    def test_turn_plan_slices_exact_utf8_bytes_and_caps_every_framed_turn(self):
        plan, size = backend.agy_chunks.turn_plan, backend.agy_chunks.BODY_BYTES
        identity = 'Assignment: a\nPacket-SHA256: p\nArtifact-SHA256: q\n'

        def slices(body):
            turns = plan(body, 'final', identity, 170_000)
            self.assertEqual((turns[-1]['message'], turns[-1]['ack']), ('final', None))
            parts = [turn['message'].encode().split(b'BEGIN FROZEN SLICE\n', 1)[1].rsplit(b'\nEND FROZEN SLICE\n', 1)[0]
                     for turn in turns[:-1]]
            self.assertEqual(b''.join(parts), body)
            for turn, part in zip(turns, parts):
                self.assertEqual((turn['source_bytes'], turn['source_sha256']), (len(part), backend.safe.digest(part)))
                self.assertTrue(turn['message'].startswith(f'{identity}Chunk '))
            return [len(part) for part in parts]

        self.assertEqual(slices(b'x' * size), [size])
        self.assertEqual(slices(b'x' * (size + 1)), [size, 1])
        self.assertEqual(slices(b'x' * (2 * size + 1)), [size, size, 1])
        # A line break within the last 4,096 bytes of the window ends the slice; an earlier one does not.
        for at, expected in ((size - 1, size), (size - 4096, size - 4095), (size - 4097, size)):
            with self.subTest(newline=at):
                body = bytearray(b'x' * (size + 10))
                body[at] = 0x0A
                self.assertEqual(slices(bytes(body))[0], expected)
        # A character that straddles the limit moves the cut back to its first byte.
        for char in ('é', '€', '\U0001F600'):
            raw = char.encode()
            for shift in range(1, len(raw)):
                with self.subTest(char=char, shift=shift):
                    self.assertEqual(slices(b'x' * (size - shift) + raw * 3)[0], size - shift)
        # The cap counts complete framed UTF-8 bytes of every turn, including the final turn.
        body = b'x' * (size + 1)
        largest = max(turn['bytes'] for turn in plan(body, 'final', identity, 170_000))
        self.assertLess(largest, 170_000)
        plan(body, 'final', identity, largest)
        with self.assertRaisesRegex(ValueError, f'exceeds the {largest - 1}-byte pre-dispatch limit'):
            plan(body, 'final', identity, largest - 1)
        chunk = plan(b'x', 'f', identity, 170_000)[0]['bytes']
        plan(b'x', 'é' * (chunk // 2), identity, chunk)
        with self.assertRaisesRegex(ValueError, f'exceeds the {chunk}-byte'):
            plan(b'x', 'é' * (chunk // 2 + 1), identity, chunk)

    def test_chunked_dispatch_reports_the_qualified_version_and_rejects_other_versions(self):
        for version in ('1.5.24', '1.5.25', '1.5.30', '1.5.31', '1.6.4'):
            with self.subTest(version=version):
                result = self.chunked_dispatch((version + '\n').encode())
                self.assertEqual(result['agy_version'], version)
        # 1.5.29 passed only a single-turn review; it and untested neighbours stay blocked.
        for version in (b'1.5.26\n', b'1.5.29\n', b'1.5.32\n', b'1.6.3\n', b'1.6.5\n'):
            with self.subTest(version=version):
                with self.assertRaisesRegex(ValueError, r'requires agy 1\.5\.24 or 1\.5\.25 or 1\.5\.30 or 1\.5\.31 or 1\.6\.4$'):
                    self.chunked_dispatch(version)
        self.engine.mutation.assert_not_called()

    def frozen_text(self, message):
        return message[message.index('# Frozen collaboration context'):message.rindex(backend.AGY_END_LABEL)]

    def assert_exact_and_bounded(self, message):
        """Removing the inserted frames restores the exact bytes; witnesses are never far apart."""
        frozen = self.frozen_text(message)
        expected = backend.render_context(self.engine, self.packet, self.artifact)
        self.assertEqual(CHECKPOINT_FRAME.sub('', frozen).encode('utf-8'), expected)
        # Each run between witnesses holds at most one span plus a short section header.
        for segment in CHECKPOINT_FRAME.split(frozen):
            self.assertLessEqual(len(segment.encode('utf-8')), backend.AGY_CHECKPOINT_SPAN + 200)
        for echo in self.visible_echoes(message):
            self.assertEqual(message.count(echo.split(': ')[1]), 1)

    def dispatch(self):
        return backend.render_dispatch(self.engine, argparse.Namespace(assignment='review-1'),
                                       self.state, 'antigravity-cli')

    def review(self, *entries, findings=()):
        """Review whose verification holds the given descriptions (or complete entry dicts)."""
        result = self.dispatch()['final_output']['template']
        result.update(verdict='pass', limits='Synthetic', fresh_session='Synthetic',
                      automatic_context='None', tool_boundary='None', findings=list(findings))
        result['verification'] = [e if isinstance(e, dict) else
                                  {'category': 'verified_observation', 'description': e, 'object': self.artifact}
                                  for e in entries]
        return json.dumps(result).encode()

    @staticmethod
    def visible_echoes(message):
        """What a faithful reviewer would echo from the witness lines it can see."""
        return [f'Checkpoint {number}: {value}' if number else 'End marker: ' + value
                for number, value in WITNESS_LINE.findall(message)]

    def import_review(self, raw):
        path = self.root / 'candidate.json'
        path.write_bytes(raw)
        args = argparse.Namespace(command='import-review', input=str(path))
        return backend.run_bound(self.engine, args, self.state)

    def assert_refused(self, reason, raw):
        with self.assertRaisesRegex(ValueError, reason) as caught:
            self.import_review(raw)
        kept = Path(str(caught.exception).split('preserved at ')[1].split(';')[0])
        self.assertEqual(kept.read_bytes(), raw)
        self.assertEqual(json.loads(self.engine.workflow.read_text())['rejected_original']['path'], str(kept))

    def test_marker_follows_all_frozen_source_and_argv_drops_plan_mode(self):
        result = self.dispatch()
        message, argv = result['message'], result['argv']
        marker, = backend.AGY_MARKER_RE.findall(message)
        self.assertTrue(message.endswith(backend.AGY_END_LABEL + marker + '\n'))
        self.assertGreater(message.index(marker), message.index('tail end'))
        self.assertEqual(marker, self.dispatch()['message'][-41:-1])  # deterministic
        self.assertEqual(result['message'], self.dispatch()['message'])
        self.assertNotIn('--mode', argv)
        self.assertIn('--disable-slash-commands', argv)
        settings = json.loads(argv[argv.index('--settings') + 1])
        self.assertEqual(settings['toolPermission'], 'strict')
        self.assertCountEqual(settings['permissions']['deny'], [
            'read_file(*)', 'write_file(*)', 'command(*)',
            'mcp(*)', 'read_url(*)', 'execute_url(*)',
        ])

    def test_dispatch_enforces_full_message_byte_limit(self):
        limit = 170_000
        sample_bytes = 166_000

        def use_source(character, size):
            encoded_character = character.encode('utf-8')
            count, remainder = divmod(size, len(encoded_character))
            self.use('Neutral review', [('source.txt', encoded_character * count + b'x' * remainder)])

        for character in ('x', '€'):
            with self.subTest(character=character):
                use_source(character, sample_bytes)
                with mock.patch.object(backend, 'AGY_MAX_MESSAGE_BYTES', 200_000):
                    overhead = len(self.dispatch()['message'].encode('utf-8')) - sample_bytes
                use_source(character, limit - overhead)
                message = self.dispatch()['message']
                self.assertEqual(len(message.encode('utf-8')), limit)
                self.assertTrue(self.visible_echoes(message)[-1].startswith('End marker: '))
                use_source(character, limit - overhead + 1)
                with self.assertRaisesRegex(ValueError, '170001 UTF-8 bytes.*170000 bytes'):
                    self.dispatch()
                self.engine.mutation.assert_not_called()

    def test_checkpoints_sit_beside_their_content_and_strip_to_exact_context(self):
        message = self.dispatch()['message']
        start = message.index('# Frozen collaboration context')
        head, frozen = message[:start], message[start:message.rindex(backend.AGY_END_LABEL)]
        # Instructions give only the count; no value is listed before the frozen source.
        self.assertIn('5 checkpoint lines, numbered 1 to 5', head)
        self.assertNotRegex(head, r'agy-(?:cp|end)-[0-9a-f]')
        lines = {int(n): message.index(f'{backend.AGY_CHECKPOINT_LABEL}{n}: ')
                 for n, _ in WITNESS_LINE.findall(message) if n}
        self.assertEqual(sorted(lines), [1, 2, 3, 4, 5])
        header = {name: message.index(f'--- Frozen source "{name}"') for name in ('source.txt', 'large.txt', 'tail.txt')}
        self.assertLess(message.index('"instructions": "Neutral review"'), lines[1])
        self.assertLess(lines[1], header['source.txt'])
        self.assertLess(message.index('frozen tail'), lines[2])
        self.assertLess(lines[2], header['large.txt'])
        # Short lines: each interior checkpoint follows the last line break within 32 KiB.
        self.assertLess(message.index('line 00454'), lines[3])  # bytes 32,760 of large.txt
        self.assertLess(lines[3], message.index('line 00455'))
        self.assertLess(message.index('line 00909'), lines[4])  # bytes 65,520
        self.assertLess(lines[4], message.index('line 00910'))
        self.assertLess(message.index('line 00999'), lines[5])
        self.assertLess(lines[5], header['tail.txt'])
        self.assertNotIn('Agents-Collab-Checkpoint', CHECKPOINT_FRAME.sub('', frozen))
        self.assert_exact_and_bounded(message)

    def test_cut_points_are_bounded_utf8_safe_and_prefer_line_breaks(self):
        span = backend.AGY_CHECKPOINT_SPAN
        self.assertEqual(backend.agy_cut_points(b'x' * span), [])
        self.assertEqual(backend.agy_cut_points(b'x' * (span + 1)), [span])
        self.assertEqual(backend.agy_cut_points(b'x' * 20000 + b'\n' + b'y' * 30000), [20001])
        # A line break only in the first half of the window does not stretch the interval.
        self.assertEqual(backend.agy_cut_points(b'x' * 1000 + b'\n' + b'y' * 60000), [span])
        # Three-byte characters: each limit falls inside a character and moves back to its start.
        euro = ('€' * 40000).encode()
        cuts = backend.agy_cut_points(euro)
        self.assertEqual(cuts, [32766, 65532, 98298])
        for begin, end in zip([0] + cuts, cuts + [len(euro)]):
            self.assertLessEqual(end - begin, span)
            euro[begin:end].decode('utf-8')

    def test_single_line_sealed_instructions_are_witnessed_and_restore_exactly(self):
        # Lead reproduction shape: one 100,100-character instructions line, multibyte, no hard breaks.
        instructions = 'Review é€\U0001F600 ' * 9100
        self.use(instructions, [('tail.txt', TAIL)])
        packet_bytes = (self.root / 'objects' / self.packet).read_bytes()  # the rendered packet section
        self.assertEqual(backend.context_sections(self.engine, self.packet, self.artifact)[0][1], packet_bytes)
        line, = [row for row in packet_bytes.split(b'\n') if b'"instructions"' in row]
        self.assertGreaterEqual(len(line), 64 * 1024)
        cuts = backend.agy_cut_points(packet_bytes)
        self.assertGreaterEqual(len(cuts), 4)
        self.assertTrue(all(packet_bytes[cut - 1:cut] != b'\n' for cut in cuts))  # all mid-line
        message = self.dispatch()['message']
        self.assert_exact_and_bounded(message)
        before_source = message[:message.index('--- Frozen source "tail.txt"')]
        self.assertEqual(len([n for n, _ in WITNESS_LINE.findall(before_source) if n]), len(cuts) + 1)
        # Remove 50,000 characters from the middle of the instructions line; the tail survives.
        begin = message.index('"instructions": "') + 30000
        visible = message[:begin] + message[begin + 50000:]
        echoes = self.visible_echoes(visible)
        self.assertTrue(visible.endswith(backend.AGY_END_LABEL + echoes[-1].split(': ')[1] + '\n'))
        self.assertIn('tail end', visible)
        self.assertLess(len(echoes), len(self.visible_echoes(message)))
        self.assert_refused(r'lacks position witness (?:Checkpoint \d+, )*Checkpoint \d+;', self.review(*echoes))
        self.engine.mutation.assert_not_called()

    def test_single_line_source_is_witnessed_and_restores_exactly(self):
        euro = ('€' * 40000).encode()  # 120,000 bytes, one line, no line break at all
        self.use('Neutral review', [('long.txt', euro), ('tail.txt', TAIL)])
        message = self.dispatch()['message']
        self.assert_exact_and_bounded(message)
        echoes = self.visible_echoes(message)
        # 1 after the packet, 2-4 inside long.txt, 5 after long.txt, then the end marker.
        self.assertEqual(len(echoes), 6)
        long_start = message.index('€')
        long_end = message.index('--- Frozen source "tail.txt"')
        inside = [int(n) for n, _ in WITNESS_LINE.findall(message[long_start:long_end]) if n]
        self.assertEqual(inside, [2, 3, 4, 5])
        # Drop about 44,600 bytes from inside the line, across checkpoints 2 and 3; the tail survives.
        visible = message[:long_start + 8000] + message[long_start + 23000:]
        echoes = self.visible_echoes(visible)
        self.assertTrue(visible.endswith(backend.AGY_END_LABEL + echoes[-1].split(': ')[1] + '\n'))
        self.assertIn('tail end', visible)
        self.assert_refused('lacks position witness Checkpoint 2, Checkpoint 3;', self.review(*echoes))
        self.engine.mutation.assert_not_called()

    def test_valid_witnesses_import_and_missing_wrong_or_repeated_refuse(self):
        echoes = self.visible_echoes(self.dispatch()['message'])
        self.assertEqual(len(echoes), 6)
        # Marker-like text quoted outside the verification array is not a witness entry.
        quoted = {'id': 'review-1-note', 'location': 'backend.py', 'scenario': 'Quotes agy-end-' + '0' * 32,
                  'evidence': 'Also agy-cp-' + '1' * 32, 'uncertainty': 'Low', 'recommendation': 'None',
                  'material': False}
        self.assertTrue(self.import_review(self.review('Read all sections', *echoes,
                                                       findings=[quoted]))['valid_review'])
        self.assertEqual(self.engine.mutation.call_count, 1)
        self.engine.mutation.reset_mock()
        marker = echoes[-1].split(': ')[1]
        wrong = next(m for m in ('agy-end-' + '0' * 32, 'agy-end-' + '1' * 32) if m != marker)
        wrong_category = {'category': 'reviewer_opinion', 'description': echoes[0], 'object': self.artifact}
        cases = {'lacks position witness End marker;': self.review(*echoes[:-1]),
                 'lacks position witness Checkpoint 3;': self.review(*echoes[:2], *echoes[3:]),
                 'lacks position witness Checkpoint 1, .*End marker': self.review('Read the packet'),
                 'wrong or malformed position witness': self.review(*echoes[:-1], 'End marker: ' + wrong),
                 r'entry: \["Checkpoint 1: agy-cp-[0-9a-f]{32}\."\]': self.review(echoes[0] + '.', *echoes[1:]),
                 'wrong or malformed position witness entry: .*Again': self.review(*echoes, 'Again ' + marker),
                 'category verified_observation': self.review(wrong_category, *echoes[1:]),
                 'repeats position witness Checkpoint 1;': self.review(*echoes, echoes[0]),
                 'no verification array': json.dumps({'assignment': 'review-1', 'verification': 'none'}).encode(),
                 'not strict JSON': b'{"assignment":"review-1","assignment":"review-1"}'}
        for reason, raw in cases.items():
            with self.subTest(reason=reason):
                self.assert_refused(reason, raw)
        self.engine.mutation.assert_not_called()

    def test_dropped_start_or_middle_with_tail_retained_refuses(self):
        message = self.dispatch()['message']
        frozen = message.index('# Frozen collaboration context')

        def line(number):
            return message.index(f'{backend.AGY_CHECKPOINT_LABEL}{number}: ')
        drops = {'Checkpoint 1': (frozen, line(2)),  # packet start through checkpoint 1
                 'Checkpoint 3': (message.index('line 00200'), message.index('line 00500'))}
        for missing, (begin, end) in drops.items():
            with self.subTest(missing=missing):
                visible = message[:begin] + message[end:]
                echoes = self.visible_echoes(visible)
                # The tail survives, so a single end marker would have passed.
                self.assertTrue(visible.endswith(backend.AGY_END_LABEL + echoes[-1].split(': ')[1] + '\n'))
                self.assertEqual(len(echoes), 5)
                self.assert_refused(f'lacks position witness {missing};', self.review(*echoes))
        self.engine.mutation.assert_not_called()

    def test_other_transports_keep_existing_import_and_message(self):
        self.use('Neutral review', [('large.txt', b'x' * 200_000)])
        self.state['assignments'][0]['requested']['transport'] = 'claude-cli'
        message = backend.render_dispatch(self.engine, argparse.Namespace(assignment='review-1'),
                                          self.state, 'claude-cli')['message']
        self.assertGreater(len(message.encode('utf-8')), backend.AGY_MAX_MESSAGE_BYTES)
        self.assertNotIn(backend.AGY_END_LABEL, message)
        self.assertNotIn(backend.AGY_CHECKPOINT_LABEL, message)
        self.assertTrue(self.import_review(b'{"assignment":"review-1"}')['valid_review'])
        self.engine.mutation.assert_called_once()

    def prepare(self, model, reasoning, transport='antigravity-cli'):
        """Recovery shape: the assignment is prepared, but its launch intent was never recorded."""
        assignment = self.state['assignments'][0]
        assignment.update(state='prepared', observations=[],
                          requested={'transport': transport, 'model': model, 'reasoning': reasoning})
        self.engine.mutation.reset_mock()
        self.engine.workflow_data = {'steps': []}
        return assignment

    def observe_launching(self, lead_effort):
        args = argparse.Namespace(command='observe', assignment='review-1', state='launching',
                                  lead_effort=lead_effort, invocation=None, process_start=None,
                                  exit_code=None, reconciled=False, absence_established=False,
                                  interface_model=None, interface_effort=None, reason=None,
                                  boundary_observations='Host dispatch has not occurred')
        return backend.run_bound(self.engine, args, self.state)

    def test_older_backend_refuses_oversized_new_and_recovered_launch_intents(self):
        self.use('Neutral review', [('large.txt', '€'.encode('utf-8') * 64_000)])
        assignment = self.prepare('gemini-example', 'inherit')
        self.state['spec'] = {}
        self.state['profile'] = {'agents': {'reviewer': assignment['requested']}}
        self.state['assignments'] = []
        args = argparse.Namespace(command='assignment', id='review-1', packet=self.packet,
                                  agent='reviewer', role='reviewer', lead_effort='high',
                                  output_destination=assignment['spec']['output_destination'])
        limit_error = r'Antigravity review message is \d+ UTF-8 bytes; the pre-dispatch limit is 170000 bytes.*agy_auto_chunks'
        with mock.patch.object(backend, 'read_capabilities', return_value={}):
            with self.assertRaisesRegex(ValueError, limit_error) as new:
                backend.run_bound(self.engine, args, self.state)
            self.state['assignments'] = [assignment]
            with self.assertRaisesRegex(ValueError, limit_error) as recovery:
                self.observe_launching('high')
        self.assertEqual(str(new.exception), str(recovery.exception))
        self.assertEqual((assignment['state'], assignment['observations']), ('prepared', []))
        self.engine.mutation.assert_not_called()
        self.assertNotIn('effort_resolution', self.engine.workflow_data)

    def test_chunked_dispatch_rechecks_capability_and_path(self):
        self.use('Review', [('source.txt', TAIL)], chunked=True)
        with mock.patch.object(backend, 'read_capabilities', return_value={}) as caps, \
                mock.patch.object(backend.shutil, 'which', return_value=None), \
                mock.patch.object(backend, 'version_output') as probe:
            with self.assertRaisesRegex(ValueError, 'verified chunked import'):
                self.dispatch()
            caps.return_value = {'agy_chunk_import': True}
            with self.assertRaisesRegex(ValueError, 'agy on PATH'):
                self.dispatch()
            probe.assert_not_called()
        self.engine.mutation.assert_not_called()

    def test_overflow_cleanup_ignores_only_a_sole_exited_darwin_leader(self):
        proc = mock.Mock(pid=12, returncode=None)
        with mock.patch.object(backend.subprocess, 'Popen', return_value=proc), \
                mock.patch.object(backend.selectors, 'DefaultSelector') as selector, \
                mock.patch.object(backend.os, 'read', return_value=b'x' * (backend.VERSION_PROBE_LIMIT + 1)), \
                mock.patch.object(backend.os, 'killpg', side_effect=PermissionError), \
                mock.patch.object(backend.subprocess, 'check_output') as ps, \
                mock.patch.object(backend.sys, 'platform', 'darwin'):
            selector.return_value.__enter__.return_value.select.return_value = [True]
            ps.return_value = b'12 12 Z+\n13 13 R\n'
            with self.assertRaisesRegex(subprocess.SubprocessError, 'output limit'):
                backend.version_output(['agy', '--version'])
            proc.wait.assert_called_once_with()
            proc.stdout.close.assert_called_once_with()
            for rows in (b'', b'12 12 R', b'12 12 Z\n13 12 S', b'13 12 Z'):
                ps.return_value = rows
                with self.assertRaises(PermissionError):
                    backend.version_output(['agy', '--version'])
            with mock.patch.object(backend.sys, 'platform', 'linux'), self.assertRaises(PermissionError):
                backend.version_output(['agy', '--version'])
            proc.wait.assert_called_once_with()

    def test_chunk_client_rejected_before_new_or_recovered_intent(self):
        for forced in (False, True):
            with self.subTest(forced=forced):
                data = b'small' if forced else b'x' * 170_000
                self.use('Review', [('source.txt', data)], chunked=forced)
                assignment = self.prepare('gemini-example', 'high')
                self.state['spec'] = {}
                self.state['profile'] = {'agents': {'reviewer': assignment['requested']}}
                args = argparse.Namespace(command='assignment', id='review-1', packet=self.packet,
                                          agent='reviewer', role='reviewer', lead_effort=None,
                                          output_destination=assignment['spec']['output_destination'])
                caps = {'agy_auto_chunks': True, 'agy_chunk_import': True}
                with mock.patch.object(backend, 'read_capabilities', return_value=caps), \
                        mock.patch.object(backend.shutil, 'which', return_value=sys.executable) as which, \
                        mock.patch.object(backend, 'version_output', return_value=b'9.9.9') as probe:
                    self.state['assignments'] = []
                    with self.assertRaisesRegex(ValueError, 'requires agy 1'):
                        backend.run_bound(self.engine, args, self.state)
                    probe.side_effect = subprocess.TimeoutExpired('agy', 1)
                    with self.assertRaises(subprocess.TimeoutExpired):
                        backend.run_bound(self.engine, args, self.state)
                    probe.side_effect = None
                    self.state['assignments'] = [assignment]
                    with self.assertRaisesRegex(ValueError, 'requires agy 1'):
                        self.observe_launching(None)
                    which.return_value = None
                    with self.assertRaisesRegex(ValueError, 'agy on PATH'):
                        self.observe_launching(None)
                    caps['agy_chunk_import'] = False
                    with self.assertRaisesRegex(ValueError, 'verified chunked import'):
                        self.observe_launching(None)
                    self.assertEqual(probe.call_count, 3)
                self.engine.mutation.assert_not_called()
                self.assertEqual((assignment['state'], assignment['observations']), ('prepared', []))

    def test_recovered_launch_chunks_only_above_complete_utf8_message_limit(self):
        # Leaves room under the limit for the measured overhead, which includes the review contract,
        # and has as many checkpoint spans as the sized sources below.
        data = b'x' * 164_000
        self.use('Neutral review', [('source.txt', data)])
        overhead = len(self.dispatch()['message'].encode()) - len(data)
        for delta in (-1, 0, 1):
            size = 170_000 - overhead + delta
            data = '€'.encode() * (size // 3) + b'x' * (size % 3)
            self.use('Neutral review', [('source.txt', data)])
            # The complete rendered message is exactly one byte below, at or above the limit.
            if delta <= 0:
                self.assertEqual(len(self.dispatch()['message'].encode()), 170_000 + delta)
            else:
                with self.assertRaisesRegex(ValueError, '170001 UTF-8 bytes'):
                    self.dispatch()
            assignment = self.prepare('gemini-example', 'high')
            capabilities = {'agy_auto_chunks': True, 'agy_chunk_import': True}
            with mock.patch.object(backend, 'read_capabilities', return_value=capabilities) as caps, \
                    mock.patch.object(backend.shutil, 'which', return_value=sys.executable), \
                    mock.patch.object(backend, 'version_output', return_value=b'1.5.31') as probe:
                self.observe_launching(None)
                self.assertEqual(probe.call_count, int(delta > 0))
            intent = self.engine.mutation.call_args.args[2]
            if delta <= 0:
                caps.assert_not_called()
                self.assertNotIn('agy_chunks', intent)
            else:
                caps.assert_called_once_with(self.engine.binary)
                self.assertIs(intent['agy_chunks'], True)
            self.assertEqual((assignment['state'], assignment['observations']), ('prepared', []))

    def test_recovery_launch_intent_refuses_incompatible_inherited_effort(self):
        assignment = self.prepare('gemini-example-low', 'inherit')
        with self.assertRaisesRegex(ValueError, 'model slug effort conflicts'):
            self.observe_launching('high')
        self.engine.mutation.assert_not_called()
        self.assertNotIn('effort_resolution', self.engine.workflow_data)
        self.assertEqual((assignment['state'], assignment['observations']), ('prepared', []))

    def test_recovery_launch_intent_requires_assignment_in_checked_record(self):
        self.state['assignments'] = []
        with self.assertRaisesRegex(ValueError, 'launching requires an assignment in the checked record'):
            self.observe_launching(None)
        # A concurrent prepare can make the assignment visible to the engine's later revision read.
        self.engine.mutation.assert_not_called()

    def test_recovery_launch_intent_with_matching_effort_records_and_dispatches_it(self):
        assignment = self.prepare('gemini-example-low', 'inherit')
        self.observe_launching('low')
        self.engine.mutation.assert_called_once()
        entity, action, intent = self.engine.mutation.call_args.args
        self.assertEqual((entity, action, intent['state']), ('assignment', 'observe', 'launching'))
        self.assertTrue(intent['reason'].startswith(backend.LEAD_EFFORT_PREFIX + 'low\n'))
        resolution = self.engine.workflow_data['effort_resolution']
        self.assertEqual((resolution['requested'], resolution['resolved'], resolution['policy']),
                         ('inherit', 'low', backend.LEAD_EFFORT_POLICY))
        # Once the engine records the intent, dispatch reads back the same resolution.
        assignment.update(state='launching', observations=[{'receipt': intent}])
        result = self.dispatch()
        self.assertEqual(result['effort_resolution'], resolution)
        self.assertEqual(result['argv'][-2:], ['--effort', 'low'])

    def test_recovery_launch_intent_keeps_interface_default_and_other_transports(self):
        for transport, reasoning, lead in (('antigravity-cli', 'interface-default', None),
                                           ('claude-cli', 'inherit', 'high')):
            with self.subTest(transport=transport):
                self.prepare('synthetic-low', reasoning, transport)
                self.observe_launching(lead)
                self.engine.mutation.assert_called_once()


@unittest.skipUnless(os.environ.get('AGENTS_COLLAB_TEST_BINARY'), 'set explicit real CLI for offline engine tests')
class AntigravityChunkImportTests(unittest.TestCase):
    def test_oversized_ordinary_packet_automatically_requires_complete_chunk_evidence(self):
        temp = tempfile.TemporaryDirectory()
        self.addCleanup(temp.cleanup)
        root = Path(temp.name).resolve()
        binary = Path(os.environ['AGENTS_COLLAB_TEST_BINARY']).resolve()
        repo = root / 'repo'
        repo.mkdir()
        source = 'fixture €🧪.txt'
        # A long multibyte line, then short lines: slice and witness cuts fall both inside the line, on
        # character boundaries, and after line breaks, so import checks both cut rules of the Python plan.
        lines = ''.join(f'line {i:05d} ' + 'y' * 60 + '\n' for i in range(3000))
        (repo / source).write_text('€🧪' * 58_000 + lines, encoding='utf-8')
        git(repo, 'init', '-q')
        git(repo, 'add', '.')
        commit(repo, 'base')
        records = root / 'records'
        records.mkdir()
        profile = json.loads((SCRIPTS.parent / 'examples/profile.example.json').read_text())
        profile['records_root'] = str(records)
        profile['agents']['reviewer'] = {'model': 'gemini-example', 'reasoning': 'high', 'transport': 'antigravity-cli'}
        profile['review']['candidates'] = ['reviewer']
        profile_path, config = root / 'profile.json', root / 'backend.json'
        profile_path.write_bytes(backend.encoded(profile))
        config.write_bytes(backend.encoded({'version': 1, 'mode': 'cli', 'binary': str(binary)}))
        home = root / 'home #%'
        home.mkdir()
        executable = root / 'agy'
        def install(version):
            executable.write_text(f'#!/bin/sh\n[ "$1" = --version ] && echo "{version}"\n')
            executable.chmod(0o755)

        env = {**os.environ, 'PATH': str(root) + os.pathsep + os.environ['PATH'], 'HOME': str(home)}

        def invoke(*args, refused=False):
            result = subprocess.run([sys.executable, '-B', str(SCRIPTS / 'backend.py'), '--config', str(config),
                                     '--profile', str(profile_path), *map(str, args)], env=env, capture_output=True)
            if refused:
                self.assertNotEqual(result.returncode, 0)
                self.assertIn(b'chunked dispatch requires agy', result.stderr)
                return
            self.assertEqual(result.returncode, 0, result.stderr.decode())
            return json.loads(result.stdout)

        record = invoke('start', '--repository', repo, '--project', 'example', '--task', 'chunk-test',
                        '--writer', 'current-session', '--reviewer', 'reviewer', '--scope', source,
                        '--boundary', 'Synthetic data', '--criterion', 'C1=Review the fixture')
        host = Path(record['host'])
        rec = ('--record', record['record'])
        instructions = host / 'instructions.txt'
        instructions.write_text('Inspect synthetic UTF-8 Ω and the evidence.', encoding='utf-8')
        packet = invoke('context', *rec, '--purpose', 'review', '--paths', source,
                        '--quiescence', 'Synthetic fixture', '--instructions', instructions,
                        '--output', host / 'frozen.txt')
        sealed = invoke('show', *rec)['record']
        self.assertNotEqual(sealed['schema_version'], 7)
        self.assertNotEqual(sealed['packets'][0]['spec']['access_policy'], backend.agy_chunks.ACCESS_POLICY)
        output = host / 'result.json'
        assign = ('--assignment', 'review-1')
        prepare = ('assignment', *rec, '--id', 'review-1', '--packet', packet['packet'],
                   '--agent', 'reviewer', '--role', 'reviewer', '--output-destination', output)
        install('9.9.9')
        invoke(*prepare, refused=True)
        self.assertEqual(invoke('show', *rec)['record'], sealed)
        install('1.6.4')
        invoke(*prepare)
        launched = invoke('show', *rec)['record']
        self.assertEqual(launched['schema_version'], 7)
        self.assertEqual(launched['packets'], sealed['packets'])
        self.assertIs(launched['assignments'][0]['observations'][0]['receipt']['agy_chunks'], True)
        # Recheck at dispatch even if assignment passed with another executable.
        install('9.9.9')
        invoke('agy-dispatch', *rec, *assign, refused=True)
        self.assertEqual(invoke('show', *rec)['record'], launched)
        install('1.5.24')
        dispatch = invoke('agy-dispatch', *rec, *assign)
        self.assertEqual(dispatch['mode'], 'agy-chunks-v1')
        turns = dispatch['turns']
        self.assertTrue(all(turn['bytes'] <= 170_000 for turn in turns))
        parts = [turn['message'].split('BEGIN FROZEN SLICE\n', 1)[1].rsplit('\nEND FROZEN SLICE\n', 1)[0]
                 for turn in turns[:-1]]
        self.assertTrue(any(part.endswith('y\n') for part in parts))  # a slice ends at a source line break
        self.assertTrue(any(part[-1] in '€🧪' for part in parts))  # a slice ends on a character boundary
        joined = ''.join(parts)
        self.assertIn('y\n\nAgents-Collab-Checkpoint ', joined)  # a witness follows a source line break
        self.assertRegex(joined, '[€🧪]\nAgents-Collab-Checkpoint ')  # a witness splits the long line
        witnesses = AntigravityMarkerTests.visible_echoes(joined)
        terminal = dispatch['final_output']['template']
        terminal.update(verdict='pass', limits='Synthetic', fresh_session='Synthetic', automatic_context='None',
                        tool_boundary='None', findings=[], verification=[
                            {'category': 'verified_observation', 'description': witness, 'object': packet['artifact']}
                            for witness in witnesses])
        output.write_bytes(backend.encoded(terminal))
        sent, received, envelope = (host / name for name in ('input.ndjson', 'output.ndjson', 'import.json'))
        envelope.write_bytes(backend.encoded({'result': str(output), 'input': str(sent), 'events': str(received)}))
        session = '22222222-2222-4222-8222-222222222222'
        revision = invoke('show', *rec)['revision']

        def assert_refused(action, path, message):
            result = subprocess.run([str(binary), 'review', action, *rec, '--input', str(path), '--key', 'attempt',
                                     '--expect', str(revision), '--actor', 'lead', '--json'], env=env, capture_output=True)
            self.assertNotEqual(result.returncode, 0, result.stdout.decode())
            self.assertIn(message, json.loads(result.stdout)['error']['message'])
            state = invoke('show', *rec)
            self.assertEqual((state['revision'], state['record']['reviews']), (revision, []))

        # Import before the host records reconciled completion and exit zero is premature.
        assert_refused('import-chunked', envelope, 'completed reviewer invocation required')
        invoke('observe', *rec, *assign, '--state', 'completed', '--invocation', session, '--exit-code', 0,
               '--interface-model', 'gemini-example', '--interface-effort', 'high', '--boundary-observations', 'Synthetic')
        revision = invoke('show', *rec)['revision']

        prompts = [{'event': 'user', 'message': {'content': turn['message']}} for turn in turns]
        events = [{'event': 'init', 'conversation_id': session,
                   'init': {'model': 'gemini-example', 'permission_mode': 'strict'}}]
        for index, turn in enumerate(turns, 1):
            events.extend([{'event': 'step_update', 'step_update': {'step_type': 'user_input', 'conversation_id': session}},
                           {'event': 'result', 'result': {'conversation_id': session, 'status': 'SUCCESS',
                            'num_turns': index, 'response': turn['ack'] or output.read_text()}}])

        def stream(path, rows):
            path.write_text(''.join(json.dumps(row, ensure_ascii=False) + '\n' for row in rows), encoding='utf-8')

        assert_refused('import', output, 'requires review import-chunked')
        stream(received, events)
        for invalid in (prompts[:1] + prompts[2:], [prompts[1], prompts[0], *prompts[2:]]):
            stream(sent, invalid)
            assert_refused('import-chunked', envelope, 'ordered frozen turn plan')
        stream(sent, prompts)
        stream(received, events[:-1])
        assert_refused('import-chunked', envelope, 'missing a chunk result or the final review')
        wrong = deepcopy(events)
        wrong[2]['result']['response'] = turns[1]['ack']
        stream(received, wrong)
        assert_refused('import-chunked', envelope, 'acknowledgement does not match')
        wrong = deepcopy(events)
        wrong[-1]['result']['conversation_id'] = 'other-session'
        stream(received, wrong)
        assert_refused('import-chunked', envelope, 'successful ordered turn result')
        # Stopped or ambiguous attempts. Events 2k-1 and 2k are turn k's input step and result.
        stopped = [prompts[:2], events[:4]]  # interrupted after sending chunk 2, before its result
        failed = deepcopy(events)
        failed[4]['result']['status'] = 'SYNTHETIC_QUOTA_EXHAUSTED'  # an unsuccessful middle chunk
        tool = {'event': 'step_update', 'step_update': {'step_type': 'tool_call', 'conversation_id': session}}
        # 1.5.31 can repeat the previous acknowledgement text on cancellation. An
        # ERROR result is not a new successful turn even when its text is correct.
        cancelled = deepcopy(events)
        cancelled[4]['result'].update(status='ERROR', error='stream input cancelled: context canceled')
        cases = [(stopped, 'ordered frozen turn plan'),
                 ((prompts, cancelled), 'successful ordered turn result'),
                 # Preserve the success, then repeat turn two as an error, as in the live stop.
                 ((prompts, events[:5] + [cancelled[4]] + events[5:]), 'successful ordered turn result'),
                 ((prompts, events[:4]), 'missing a chunk result or the final review'),
                 ((prompts, failed), 'successful ordered turn result'),
                 (([prompts[0], *prompts], events), 'ordered frozen turn plan'),  # a resent chunk
                 ((prompts + prompts[-1:], events), 'contains extra events'),  # a resent final turn
                 ((prompts, events[:3] + events[2:]), 'successful ordered turn result'),  # a repeated result
                 ((prompts, events[:4] + [tool] + events[4:]), 'unexpected step'),
                 ((prompts, events + events[-1:]), 'unexpected event after the Antigravity final result')]
        for (inputs, outputs), message in cases:
            with self.subTest(message=message, sent=len(inputs), received=len(outputs)):
                stream(sent, inputs)
                stream(received, outputs)
                assert_refused('import-chunked', envelope, message)
        stream(sent, prompts)
        stream(received, events)
        # The final review must still echo every witness of the plan.
        complete = output.read_bytes()
        output.write_bytes(backend.encoded({**terminal, 'verification': terminal['verification'][:-1]}))
        assert_refused('import-chunked', envelope, 'lacks a position witness')
        output.write_bytes(complete)

        database = home / '.gemini/antigravity-cli/conversations' / (session + '.db')
        assert_refused('import-chunked', envelope, 'needs the completed local generation database')
        database.parent.mkdir(parents=True)
        db = sqlite3.connect(database)
        self.addCleanup(db.close)
        db.execute('CREATE TABLE trajectory_meta (cascade_id TEXT)')
        db.execute('INSERT INTO trajectory_meta VALUES (?)', (session,))
        db.execute('CREATE TABLE gen_metadata (idx INTEGER PRIMARY KEY, data BLOB)')
        db.executemany('INSERT INTO gen_metadata VALUES (?, ?)', ((i, b'ack') for i in range(len(turns))))

        def generation(parts):
            db.execute('UPDATE gen_metadata SET data = ? WHERE idx = ?',
                       (b'\0'.join(turn['message'].encode() for turn in parts), len(turns) - 1))
            db.commit()

        generation(turns[:1] + turns[2:])
        assert_refused('import-chunked', envelope, 'lacks exact ordered turn 2')
        generation([turns[1], turns[0], *turns[2:]])
        assert_refused('import-chunked', envelope, 'lacks exact ordered turn 2')
        generation(turns)
        mismatch = 'does not match this conversation and turn count'
        for change, undo in ((('UPDATE trajectory_meta SET cascade_id = ?', ('33333333-3333-4333-8333-333333333333',)),
                              ('UPDATE trajectory_meta SET cascade_id = ?', (session,))),
                             (('INSERT INTO trajectory_meta VALUES (?)', (session,)),
                              ('DELETE FROM trajectory_meta WHERE rowid > 1', ())),
                             (('INSERT INTO gen_metadata VALUES (?, ?)', (len(turns), b'later turn')),
                              ('DELETE FROM gen_metadata WHERE idx = ?', (len(turns),)))):
            with self.subTest(change=change[0]):
                db.execute(*change)
                db.commit()
                assert_refused('import-chunked', envelope, mismatch)
                db.execute(*undo)
                db.commit()
        # Pending write-ahead data means the client may still be writing the conversation.
        wal = database.with_name(session + '.db-wal')
        wal.write_bytes(b'pending')
        assert_refused('import-chunked', envelope, 'needs the completed local generation database')
        wal.unlink()
        # A clean verdict still requires an explicit empty findings array, even when
        # the exact response bytes, position witnesses and generation record agree.
        incomplete = deepcopy(terminal)
        del incomplete['findings']
        output.write_bytes(backend.encoded(incomplete))
        malformed = deepcopy(events)
        malformed[-1]['result']['response'] = output.read_text()
        stream(received, malformed)
        assert_refused('import-chunked', envelope, 'missing field `findings`')
        output.write_bytes(complete)
        stream(received, events)
        success = invoke('import-review', *rec, '--input', output, '--agy-input', sent, '--agy-events', received)
        self.assertTrue(success['valid_review'])
        evidence = success['result']['result']['agy_chunk_evidence']
        self.assertEqual(evidence['turn_sha256'], [turn['sha256'] for turn in turns])
        state = invoke('show', *rec)
        self.assertEqual((state['revision'], len(state['record']['reviews'])), (revision + 1, 1))
        self.assertEqual(state['record']['reviews'][0]['id'], backend.safe.digest(output.read_bytes()))
        # The accepted import names its transport evidence as a registered object equal to the inline
        # evidence. Retained replay re-derives the turn plan from the frozen objects, so the record
        # verifies and the next mutation, which replays the same history, commits.
        committed = success['result']['result']
        self.assertEqual(state['record']['objects'][committed['agy_evidence_object']], 'review/agy-chunk-evidence')
        stored = (Path(record['record']) / 'objects' / committed['agy_evidence_object']).read_bytes()
        self.assertEqual(json.loads(stored), evidence)
        # Replay requires these exact bytes, the engine's compact key-sorted encoding of the inline
        # evidence; equal JSON in another encoding would not verify.
        self.assertEqual(stored, json.dumps(evidence, sort_keys=True, separators=(',', ':')).encode())
        self.assertEqual(evidence['invocation'], session)
        self.assertEqual(invoke('check', *rec)['integrity'], 'verified')
        reason = host / 'block.json'
        reason.write_bytes(backend.encoded({'reason': 'Synthetic stop'}))
        blocked = subprocess.run([str(binary), 'task', 'block', *rec, '--input', str(reason), '--key', 'stop',
                                  '--expect', str(revision + 1), '--actor', 'lead', '--json'],
                                 env=env, capture_output=True)
        self.assertEqual(blocked.returncode, 0, blocked.stdout.decode())
        self.assertEqual(invoke('check', *rec)['integrity'], 'verified')


FAKE = """#!/bin/sh
echo "$*" >> '{log}'
if [ "$1 $2" = "backend capabilities" ]; then
{capabilities}
fi
echo '{{"schema_version":1,"ok":true,"data":{{"revision":0,"result":{{}}}}}}'
"""
OLD = ('echo \'{"schema_version":1,"ok":false,"error":{"kind":"operation_rejected",'
       '"message":"--record required"}}\'; exit 1')


def caps(*transports):
    data = {'capabilities': 1, 'version': '0.1.2', 'transports': list(transports), 'writes': False}
    return "echo '" + json.dumps({'schema_version': 1, 'ok': True, 'data': data}) + "'; exit 0"


class CapabilityProbeTests(unittest.TestCase):
    def setUp(self):
        temp = tempfile.TemporaryDirectory()
        self.addCleanup(temp.cleanup)
        self.root = Path(temp.name).resolve()
        self.repo = self.root / 'repo'
        self.repo.mkdir()
        subprocess.run(['git', 'init', '-q', str(self.repo)], check=True)
        (self.repo / 'source.txt').write_text('source\n')
        subprocess.run(['git', '-C', str(self.repo), 'add', '.'], check=True)
        subprocess.run(['git', '-C', str(self.repo), '-c', 'user.name=Fixture', '-c',
                        'user.email=fixture@example.invalid', 'commit', '-qm', 'base'], check=True)
        (self.root / 'records').mkdir()
        self.log = self.root / 'calls.log'
        self.binary = self.root / 'fake-cli'
        self.config = self.root / 'backend.json'
        self.config.write_text(json.dumps({'version': 1, 'mode': 'cli', 'binary': str(self.binary)}))
        self.profile = self.root / 'profile.json'

    def run_start(self, capabilities, reviewers, task):
        self.binary.write_text(FAKE.format(log=self.log, capabilities=capabilities))
        self.binary.chmod(0o755)
        self.log.write_text('')
        p = json.loads((SCRIPTS.parent / 'examples/profile.example.json').read_text())
        p['records_root'] = str(self.root / 'records')
        p['agents']['writer'] = {'model': 'synthetic', 'transport': 'codex-native', 'reasoning': 'medium'}
        p['agents'].update(reviewers)
        p['review']['candidates'] = ['reviewer']
        self.profile.write_text(json.dumps(p))
        out, err = io.StringIO(), io.StringIO()
        with contextlib.redirect_stdout(out), contextlib.redirect_stderr(err):
            code = backend.main(['--config', str(self.config), '--profile', str(self.profile), 'start',
                                 '--repository', str(self.repo), '--project', 'fixture', '--task', task,
                                 '--writer', 'writer', '--reviewer', 'reviewer', '--scope', 'source.txt',
                                 '--criterion', 'C1=Check', '--boundary', 'Offline'])
        return code, err.getvalue(), self.log.read_text()

    EXTERNAL = {'reviewer': {'model': 'gemini-example', 'transport': 'antigravity-cli', 'reasoning': 'medium'},
                'second': {'model': 'grok-example', 'transport': 'grok-build-cli', 'reasoning': 'medium'}}

    def test_missing_transport_or_probe_fails_before_any_state(self):
        for name, capabilities in (('same-version-agy-only',
                                    caps('host', 'codex-native', 'claude-cli', 'antigravity-cli')),
                                   ('old-binary', OLD), ('unsuitable', "echo 'agents-collab 0.1.2'; exit 0")):
            with self.subTest(name=name):
                code, err, calls = self.run_start(capabilities, self.EXTERNAL, name)
                self.assertEqual(code, 1)
                self.assertIn('grok-build-cli', err)
                self.assertIn('Rebuild', err)
                self.assertNotIn('task create', calls)
                self.assertEqual(list((self.root / 'records').iterdir()), [])

    def test_new_skill_rejects_cursor_profile_before_touching_either_cli(self):
        reviewers = {"reviewer": {"model": "legacy-example", "transport": "cursor-cli",
                                 "reasoning": "interface-default"}}
        for capabilities in (OLD, caps("host", "codex-native", "cursor-cli")):
            with self.subTest(capabilities=capabilities):
                code, err, calls = self.run_start(capabilities, reviewers, "retired-cursor")
                self.assertEqual(code, 1)
                self.assertIn("cursor-cli is retired", err)
                self.assertIn("Explicitly configure an available reviewer", err)
                self.assertEqual(calls, "")
                self.assertEqual(list((self.root / "records").iterdir()), [])
        stored = self.profile.read_bytes()
        out, err = io.StringIO(), io.StringIO()
        with contextlib.redirect_stdout(out), contextlib.redirect_stderr(err):
            code = backend.main(["--config", str(self.root / "absent.json"), "--profile", str(self.profile),
                                 "writer-plan", "--writer-recipe", "unused"])
        self.assertEqual(code, 1)
        self.assertIn("cursor-cli is retired", err.getvalue())
        self.assertEqual(self.profile.read_bytes(), stored)

    def test_supported_backends_proceed(self):
        everything = caps('host', 'codex-native', 'claude-cli', 'antigravity-cli', 'grok-build-cli')
        code, err, calls = self.run_start(everything, self.EXTERNAL, 'full')
        self.assertEqual(code, 0, err)
        self.assertIn('task create', calls)
        native = {'reviewer': {'model': 'synthetic', 'transport': 'codex-native', 'reasoning': 'medium'}}
        code, err, calls = self.run_start(OLD, native, 'previous-profile')
        self.assertEqual(code, 0, err)
        self.assertNotIn('capabilities', calls)
        self.assertIn('task create', calls)


PROTOCOL = SCRIPTS.parent / 'references/review-protocol.md'


class ManualAntigravityBlockTests(unittest.TestCase):
    """Manual mode has no witness renderer or import gate, so it must block Antigravity review.

    These check the status entry point, the refused CLI renderer and the canonical procedure text.
    They do not observe a host following the procedure.
    """

    def setUp(self):
        temp = tempfile.TemporaryDirectory()
        self.addCleanup(temp.cleanup)
        self.root = Path(temp.name).resolve()
        self.config = self.root / 'absent-backend.json'  # absent selector: manual mode

    def invoke(self, *argv):
        out, err = io.StringIO(), io.StringIO()
        with contextlib.redirect_stdout(out), contextlib.redirect_stderr(err):
            code = backend.main(['--config', str(self.config), *argv])
        return code, out.getvalue(), err.getvalue()

    def test_manual_status_blocks_witnessed_transports_without_writes(self):
        code, out, err = self.invoke('status')
        self.assertEqual(code, 0, err)
        status = json.loads(out)
        self.assertEqual(status['mode'], 'manual')
        self.assertEqual(status['blocked_transports'],
                         ['antigravity-cli', 'grok-build-cli', 'freehand-cli', 'grok-build-writer',
                          'antigravity-cli-writer', 'cursor-cli'])
        self.assertIn('settings are absent', status['next_action'])
        self.assertIn('antigravity-cli', status['next_action'])
        self.assertIn('before writing its packet or invoking agy', status['next_action'])
        for kept in ('codex-native', 'claude-cli'):
            self.assertNotIn(kept, status['blocked_transports'])
        self.assertEqual(list(self.root.iterdir()), [])

    def test_retired_cursor_commands_fail_before_backend_selection(self):
        for command in ("cursor-preflight", "cursor-dispatch"):
            with self.subTest(command=command), \
                 mock.patch.object(backend, "selected_config", side_effect=AssertionError("backend lookup")), \
                 contextlib.redirect_stderr(io.StringIO()) as errors, self.assertRaises(SystemExit) as refused:
                backend.main(["--config", str(self.config), command])
            self.assertEqual(refused.exception.code, 2)
            self.assertIn("cursor-cli is retired", errors.getvalue())

    def test_manual_mode_refuses_the_antigravity_renderer_before_any_write(self):
        code, out, err = self.invoke('agy-dispatch', '--record', str(self.root / 'record'),
                                     '--assignment', 'review-1')
        self.assertEqual((code, out), (1, ''))
        error = json.loads(err)
        self.assertIn('manual mode', error['error'])
        self.assertEqual(error['fallback'], 'none')
        self.assertEqual(list(self.root.iterdir()), [])

    def test_procedure_blocks_manual_antigravity_at_its_first_action(self):
        text = PROTOCOL.read_text()
        agy = text[text.index('### Fresh Antigravity CLI review'):text.index('### Experimental chunked Antigravity review')]
        steps = re.split(r'\n(?=\d+\. )', agy)
        first = ' '.join(steps[1].split())
        self.assertTrue(first.startswith('1. **Require CLI records first.**'))
        for required in ('agy-dispatch', 'import-review', 'mode: manual', 'blocked_transports',
                         'before writing its packet or invoking `agy`'):
            self.assertIn(required, first)
        self.assertLess(agy.index('mode: manual'), agy.index('agy --help'))
        # No later text suggests an unwitnessed manual packet can be sent or imported.
        rest = ' '.join(''.join(steps[2:]).split())
        self.assertNotRegex(rest, r'(?i)manual')
        self.assertEqual([s.split('.', 1)[0] for s in steps[1:]], ['1', '2', '3', '4', '5', '6'])
        chunked = text[text.index('### Experimental chunked Antigravity review'):text.index('### Fresh Grok Build CLI review')]
        self.assertIn('Use a record CLI that advertises `agy_chunk_import`', ' '.join(chunked.split()))
        self.assertIn('--agy-input SENT_NDJSON --agy-events STDOUT_NDJSON', chunked)
        # Manual Claude CLI reviews remain documented.
        claude = text[text.index('### Fresh Claude CLI review'):text.index('### Fresh Antigravity CLI review')]
        self.assertIn('manual output contract', ' '.join(claude.split()))
        self.assertNotIn('### Fresh Cursor CLI review', text)


if __name__ == '__main__':
    unittest.main()
