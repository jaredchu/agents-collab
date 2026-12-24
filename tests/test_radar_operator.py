"""Synthetic operator checks. No model clients, network, grants or Telegram account."""
import copy
import json
from pathlib import Path
import sys
import tempfile
import unittest
from unittest.mock import Mock, patch

sys.path.insert(0, str(Path(__file__).resolve().parents[1] / 'scripts'))
try:
    import radar
    import radar_delivery as delivery
    import radar_operator as op
    import radar_sources as src
finally:
    sys.path.pop(0)


class Sources(unittest.TestCase):
    def test_selected_catalog_rejects_empty_partial_private_and_regressed_ids(self):
        rows = radar.catalog(radar.load())['agents']
        for ids in ([], ['internal-project'], ['gpt-6-luna'], rows['freehand']['ids'] * 2):
            altered = copy.deepcopy(rows)
            altered['freehand']['ids'] = ids
            with self.assertRaises(ValueError):
                radar.validate_rows(altered, rows)
        new = ['gpt-6.1-sol', 'gpt-6.4-sol', 'gpt-6.4-secret', 'gpt-6.1-sol\nsecret']
        self.assertEqual(radar.newest(new, 'codex'), {'sol': ((6, 4), 'gpt-6.4-sol')})
        self.assertFalse(radar.newest(['grok-4.7-private', 'gemini-helium-low'], 'grok'))

    def test_discovery_does_not_silently_keep_old_version(self):
        config = '| Anthropic API | Opus 6 | Sonnet 5.6 | Haiku 5.5 |\nFable 5.2 requires Claude Code v2'
        pages = {'claude-config': config, 'claude': ' '.join('/models/' + mid + '/overview'
                 for mid in ('opus-6', 'sonnet-5-6', 'haiku-5-5', 'fable-5-2'))}
        responses = {'grok': '  * grok-4.7 (default)\n  - grok-5\n  - grok-5-build-fast',
                     'agy': 'gemini-4-neon-high\ngemini-4.5-neon-high\nclaude-opus-5-5-high\n'
                            'claude-opus-6-high\nclaude-opus-6-low\ngemini-pro-orchestrator-neon',
                     'freehand': 'gpt-6.3-astra',
                     'codex': '{"models":[{"slug":"gpt-6.3-astra","visibility":"list"}]}'}

        def fake(key, arg, *args):
            return '1.0.0' if arg == '--version' else responses[key]

        rows = src.discover(pages, fake)
        self.assertEqual(rows['grok']['ids'], ['grok-5', 'grok-5-build-fast'])
        self.assertEqual(rows['agy']['ids'], ['claude-opus-6-high', 'gemini-4.5-neon-high'])
        self.assertIn('claude-opus-6', rows['claude']['ids'])
        for k, mid in [('agy', 'gemini-4.6.1-neon-high'), ('grok', '  - grok-5.1.7'),
                       ('agy', 'claude-opus-6-1-2-high'), ('freehand', 'gpt-6.4.0-astra')]:
            with patch.dict(responses, {k: responses[k] + '\n' + mid}), self.assertRaises(ValueError):
                src.discover(pages, fake)

    def test_opus_matches_exact_id_unit_and_clause(self):
        mid = 'claude-opus-5-6'
        text = ('All current models support text and image input, text output\n'
                '| Name | Context window | Max output | Input | Output |\n'
                '| [Claude Opus 5.6](https://platform.claude.com/docs/en/models/opus-5-6/overview) '
                '| 1M tokens | 128K tokens | $4 / MTok | $20 / MTok |\n')
        self.assertEqual(src.claude(mid, {'claude': text})[-1], '$4 / $20')
        api = dict(source=src.URLS['claude'], context='1M', output='128K', inputs='Text, Image', price='$4 / $20')
        self.assertEqual(src.change_api(mid, api, {'claude': text.replace('$4', '$4.00')}), api)
        for bad in [text * 2, text.replace('MTok', 'KTok'), text.replace('$4', 'From $4'),
                    text.replace('opus-5-6', 'opus-5-7')]:
            with self.assertRaises(ValueError):
                src.claude(mid, {'claude': bad})

    def test_standard_not_cached_and_no_partial_prices(self):
        mid = src.GPT[0]
        text = ('`' + mid + '`\nText, Image, Audio\nOutput\n1,050,000 context window\n'
                '128,000 max output tokens\nText tokens\nPer 1M tokens\nInput\n$8.00\nCached input\n'
                '$0.40\nCache writes\n$10.00\nOutput\n$40.00\n')
        old = dict(source=src.URLS[mid], context='1,050,000', output='128,000',
                   inputs='Text, Image, Audio', price='$7.00 / $40.00')
        self.assertEqual(src.change_api(mid, old, {mid: text})['price'], '$8.00 / $40.00')
        for bad in [text * 2, text.replace('$8.00', '$0.00'), text.replace('1M', '100K'),
                    text.replace('$8.00', '$999.00'), text.replace('Text tokens', 'Batch'),
                    text.replace('gpt-6', 'custom'), text.replace('Output\n$40.00', 'Output\n$40.00 if eligible')]:
            with self.assertRaises(ValueError):
                src.change_api(mid, old, {mid: bad})

    def test_no_facts_inherited_by_build_fast(self):
        with self.assertRaises(ValueError):
            src.api_values('grok-4.7-build-fast', {})

    def test_google_match_only_global_standard_and_adjacent_rows(self):
        key = 'gemini-4-neon-high'
        details = ('65,536-token single-segment limit\n| Model ID | `gemini-4-neon` | |\n'
                   '| Modalities | description  Text    Input and output    photo  Image    Input only'
                   '    mic  Audio    Input only    videocam  Video    Input only | |\n'
                   '| Token limits | Context window | 1,048,576 |\n| Maximum output tokens | 1,048,576 |')
        table = ('## Gemini 4\nStandard ModelPriorityBatch / Deferred\n| Model | Type | Region | Price (/1M tokens) |\n'
                 '| Gemini 4 Neon | Input (text, image, video, audio) | Global | $3.00 | $0.15 | $3.75 |\n'
                 '|  |  | Non-global | $3.30 | $0.165 | $4.125 |\n'
                 '|  | Text output (response and reasoning) | Global | $15.00 | N/A | N/A |')
        self.assertEqual(src.gemini(key, {key: details, 'vertex': table})[-1], '$3.00 / $15.00')
        for bad in [table.replace('Global', 'Regional'), table.replace('Standard', 'Batch'),
                    table.replace('4 Neon', '4 Neon Cyber Permissive'), table.replace('Non-global', 'Other model')]:
            with self.assertRaises(ValueError):
                src.gemini(key, {key: details, 'vertex': bad})


class Publish(unittest.TestCase):
    def test_source_hold_only_announces_already_deployed_data(self):
        files = {k: (radar.RADAR / k).read_bytes() for k in op.FILES}
        data = radar.load()
        expected = delivery.summary(data, radar.catalog(data), radar.model_facts(data))
        with tempfile.TemporaryDirectory() as tmp, patch.object(radar, 'RADAR'), \
                patch.object(op, 'head', return_value='current'), patch.object(op, 'deployed', return_value=True), \
                patch.object(op, 'snapshot', return_value=files), patch.object(op, 'live') as live, \
                patch.object(op, 'publish') as push, patch.object(delivery, 'deliver', return_value='held') as post, \
                patch.object(src, 'collect', side_effect=ValueError):
            for apply in (False, True):
                with self.assertRaises(ValueError):
                    op.operate(Path(tmp), None, apply)
            self.assertEqual(live.call_count, 2)
            push.assert_not_called()
            post.assert_called_once()
            self.assertEqual(post.call_args.args[1:3], ('current', expected))

    def test_deploy_skipped_is_not_success(self):
        job = dict(name='check-and-deploy', conclusion='success', steps=[
            dict(name='Deploy checked build to Cloudflare Pages', conclusion='success'),
            dict(name='Verify live files match checked build', conclusion='success')])
        self.assertTrue(op.checked_job(job))
        for state in ('skipped', 'failure', None):
            job['steps'][-1]['conclusion'] = state
            self.assertFalse(op.checked_job(job))

    def test_commit_scope_compare_and_swap(self):
        before = {k: b'a' for k in op.FILES}
        out = dict(before, **{'index.html': b'b', 'models.json': b'c'})
        with patch.object(op, 'gh') as gh, patch.object(op, 'head', return_value='new'):
            gh.return_value = {'data': {'createCommitOnBranch': {'commit': {'oid': 'new'}}}}
            with self.assertRaises(ValueError):
                op.publish('old', before, dict(out, **{'freehand.json': b'other'}))
            gh.assert_not_called()
            self.assertEqual(op.publish('old', before, out), 'new')
            arg = gh.call_args.args[1]['variables']['input']
            self.assertEqual(arg['expectedHeadOid'], 'old')
            self.assertEqual([x['path'] for x in arg['fileChanges']['additions']],
                             ['website/radar/index.html', 'website/radar/models.json'])

    def test_mismatching_live_or_newer_main(self):
        with patch.object(op.subprocess, 'run') as curl, patch.object(op, 'head', return_value='b'):
            curl.return_value.stdout = b'old200'
            with self.assertRaises(ValueError):
                op.live('b', {'index.html': b'new'})
            with self.assertRaises(ValueError):
                op.live('a', {'index.html': b'old'})


class Delivery(unittest.TestCase):
    def setUp(self):
        tmp = tempfile.TemporaryDirectory()
        self.addCleanup(tmp.cleanup)
        self.ledger = Path(tmp.name).resolve() / 'ledger'
        self.old = dict(versions={'Freehand': '0.1.0'}, ids={'freehand': []}, api={})
        self.new = dict(self.old, versions={'Freehand': '0.1.1'})
        delivery.initialize(self.ledger, self.old)
        self.sender = Mock(return_value=42)
        self.preflight = Mock(return_value=self.sender)
        self.verify = Mock()

    def dispatch(self, value, sha='a'):
        return delivery.deliver(self.ledger, sha, value, self.preflight, self.verify)

    def test_single_send_even_when_another_commit_has_same_public_values(self):
        self.assertEqual(self.dispatch(self.old), 'unchanged')
        self.preflight.assert_not_called()
        self.assertTrue(self.dispatch(self.new).endswith('/42'))
        self.assertEqual(self.dispatch(self.new, 'b'), 'unchanged')
        self.sender.assert_called_once()
        self.assertIn('0.1.0 → 0.1.1', self.sender.call_args.args[0])

    def test_bot_must_be_in_administrator_list(self):
        creator = {'user': {'id': 123}, 'status': 'creator'}
        bot = {'user': {'id': 456}, 'status': 'administrator'}
        delivery.administrators([creator, bot], 456)
        for bad in [[creator], [creator, bot, bot], [creator, dict(bot, user={'id': 1})]]:
            with self.assertRaises(ValueError):
                delivery.administrators(bad, 456)

    def test_failed_live_or_channel_check_before_claim(self):
        for stop in [self.verify, self.preflight]:
            stop.side_effect = ValueError
            with self.assertRaises(ValueError):
                self.dispatch(self.new)
            stop.side_effect = None
        self.sender.assert_not_called()
        self.dispatch(self.new)
        self.sender.assert_called_once()

    def test_unknown_delivery_blocks_later_sends_and_missing_ledger_fails(self):
        self.sender.side_effect = TimeoutError
        with self.assertRaises(TimeoutError):
            self.dispatch(self.new)
        with self.assertRaises(ValueError):
            self.dispatch(self.new, 'b')
        self.ledger.unlink()
        with self.assertRaises(ValueError):
            self.dispatch(self.new)
        self.sender.assert_called_once()
        self.assertFalse(self.ledger.exists())
