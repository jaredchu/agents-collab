"""Offline cell alignment, uncertainty, publication and legacy receipt tests."""
import copy
import json
from pathlib import Path
import sys
import tempfile
import unittest
from unittest.mock import patch

sys.path.insert(0, str(Path(__file__).resolve().parents[1] / 'scripts'))
try:
    import radar
    import radar_benchmarks as b
    import radar_delivery as delivery
    import radar_operator as op
    import radar_sources as src
finally:
    sys.path.pop(0)


OPUS = '''# Example
## Benchmarks
|  | Opus 5.6 | Opus 5.5 | Fable 5.2 | GPT-6.3 Astra | Other |
| Agentic codingFrontierCode 2.0 Main | 45%Xhigh effort | 22% | 56%Xhigh effort | 47% | 32% |
| Agentic codingTerminal-Bench 4.1 | 66% | 15% | 42% | 71% | 18% |
Method A
## Next'''


class Evidence(unittest.TestCase):
    def setUp(self):
        self.facts = json.loads((radar.RADAR / 'models.json').read_text())

    def test_schema_and_report_identities(self):
        models = self.facts['models']
        self.assertEqual(b.schema(models), b.SCHEMA_PIN)
        self.assertEqual(set(b.SELECT), {k for k, row in models.items() if row['benchmarks']})
        for mid, (key, _, rows) in b.SELECT.items():
            self.assertEqual(len(rows), len(models[mid]['benchmarks']))
            self.assertEqual(b.REPORTS[key], models[mid]['report'])
            self.assertEqual(b.METHODS.get(key), models[mid].get('method'))
        models['gpt-6.3-astra']['conditions'] = 'wrong effort'
        self.assertNotEqual(b.schema(models), b.SCHEMA_PIN)

    def test_only_selected_scores_may_change(self):
        scores, pin = b.read_table('opus', OPUS)
        self.assertEqual(scores['gpt-6.3-astra'], ['71', '47'])
        self.assertEqual(b.read_table('opus', OPUS.replace('66%', '63.4%'))[1], pin)
        for prev, value in [('Method A', 'Method B'), ('18%', '19%')]:
            self.assertNotEqual(b.read_table('opus', OPUS.replace(prev, value))[1], pin)
        for prev, value in [('Xhigh', 'Low'), ('4.1', '4.0'), ('66%', '—'), ('66%', '102%'), ('Opus 5.5', 'Opus 5.6')]:
            with self.assertRaises(ValueError):
                b.read_table('opus', OPUS.replace(prev, value))

    def test_merged_category_and_distinct_harnesses(self):
        doc = '''# Card
## Evaluation
| Category | Benchmark | Notes | Gemini Helium | Another | GPT-6.1 Terra |
| Agentic coding | SWE-sweep | mini-SWE | **1.1%** | 9.5% | 4.4% |
| Antigravity CLI | 8.8% | 9.9% | — |
| Terminal-Bench 4.1 | Cheating adjusted | 33.0% | 22.0% | 11.0% |
## Next'''
        scores, _ = b.read_table('gemini-helium', doc)
        self.assertEqual(scores['gemini-helium-high'], ['33.0', '8.8'])
        self.assertEqual(scores['gpt-6.1-terra'], ['11.0', '4.4'])
        with self.assertRaises(ValueError):
            b.read_table('gemini-helium', doc.replace(' | 22.0%', ''))

    def test_atomic_updates(self):
        old = copy.deepcopy(self.facts)
        mid = 'claude-opus-5-6'
        value = old['models'][mid]['benchmarks'][0]['percent']
        def apply(delta, digest):
            with patch.object(b, 'REPORTS', {'opus': ''}), patch.object(b, 'read_table', return_value=(
                    {mid: [str(value + delta), str(old['models'][mid]['benchmarks'][1]['percent'])]}, digest)):
                b.refresh(self.facts, {'opus': ''}, '2026-12-25')
        for delta, pin in [(6, b.PINS['opus']), (1, 'other')]:
            with self.assertRaises(ValueError):
                apply(delta, pin)
            self.assertEqual(old, self.facts)
        apply(0, b.PINS['opus'])
        self.assertEqual(old, self.facts)
        apply(-1, b.PINS['opus'])
        self.assertEqual(self.facts['benchmarksCheckedOn'], '2026-12-25')
        self.assertEqual(self.facts['models'][mid]['benchmarks'][0]['percent'], value - 1)
        self.assertEqual(old['apiCheckedOn'], self.facts['apiCheckedOn'])

    def test_estimate_never_fills_an_unknown(self):
        for score, title in [(39.9, 'Narrow trial'), (40, 'Bounded trial'), (60, 'Multi-step trial')]:
            facts = dict(benchmarks=[dict(test='Terminal-Bench 4.1', percent=score)])
            self.assertEqual(radar.trial_hint(facts)[0], title)
        self.assertEqual(radar.trial_hint({'benchmarks': []})[0], 'Unknown')
        self.assertEqual(radar.trial_hint({'benchmarks': [dict(test='Other', percent=99)]})[0], 'Unknown')

    def test_december_24_receipt_anchor_does_not_track_future_scores(self):
        launch = {
            'gpt-6.3-astra': [67.3, 44.1],
            'gpt-6.2-sol': [61.5, 43.8],
            'gpt-6.1-terra': [53.3, 6.2],
            'gpt-6-luna': [16.4, 42.4],
            'claude-opus-5-6': [73.0, 57.6],
            'claude-sonnet-5-6': [67.9, 52.1],
            'claude-haiku-5-5': [39.2, 46.4],
            'claude-fable-5-2': [68.0, 50.2],
            'claude-opus-5-5-high': [69.2, 47.3],
            'claude-sonnet-5-5-high': [68.8, 42.2],
            'gemini-4-neon-high': [65.2, 46.2],
            'gemini-4-carbon-high': [65.2, 61.2],
            'gemini-helium-high': [60.0, 18.9],
            'gemini-4-hydrogen-high': [57.0, 13.5],
            'grok-4.7': [37.6, 46.3],
            'grok-4.7-build-fast': [],
        }
        models = self.facts['models']
        self.assertEqual(set(models), set(launch))
        for mid, values in launch.items():
            self.assertEqual(len(values), len(models[mid]['benchmarks']))
            for row, value in zip(models[mid]['benchmarks'], values):
                row['percent'] = value
        data = radar.load()
        self.assertEqual(delivery.summary(data, radar.catalog(data), models)['scores'], delivery.INITIAL_SCORES)

    def test_no_backfill_message_for_legacy_receipt(self):
        old = dict(versions={}, ids={}, api={})
        current = dict(old, scores=delivery.INITIAL_SCORES)
        self.assertIsNone(delivery.message(old, current))
        changed = dict(current, scores='new')
        self.assertIn('External coding', delivery.message(old, changed))
        self.assertIsNone(delivery.message(changed, changed))

    def test_public_candidates_not_added_to_tracked_lists(self):
        pages = {mid: '' for mid in src.GPT}
        pages['claude'] = '/models/opus-8/overview /models/other-6/overview'
        pages[src.GPT[0]] = '/api/docs/models/gpt-7-light/'
        self.assertEqual(src.candidates(pages), ['gpt-7-light', 'claude-other'])
        pages[src.GPT[0]] = ' '.join(f'/api/docs/models/gpt-{i}-future/' for i in range(1, 51))
        self.assertEqual(src.candidates(pages)[0], 'gpt-50-future')
        self.assertEqual(len(src.candidates(pages)), 51)
        self.assertFalse(radar.newest(['gpt-7-light'], 'codex'))

    def test_mythos_requires_exact_reviewed_evidence(self):
        rows = [
            f'| [Claude Mythos {v}](https://platform.claude.com/docs/en/models/{slug}/overview) '
            f'Claude Mythos {v} (Verification required) | 1M tokens | 128K tokens | {cost} |'
            for v, slug, cost in [('5.2', 'mythos-5-2', '$8 / MTok | $40 / MTok'),
                                  ('5.1', 'mythos-5-1', '$10 / MTok | $50 / MTok'),
                                  ('5', 'mythos-5', '$10 / MTok | $50 / MTok')]
        ]
        index = '\n'.join(rows + ['"mythos"', '/models/other-6/overview'])
        pages = {mid: '' for mid in src.GPT}
        pages.update({'claude': index, 'claude-config': 'Fable 5.2',
                      src.GPT[0]: '/api/docs/models/gpt-7-light/'})
        self.assertEqual(src.candidates(pages), ['gpt-7-light', 'claude-other'])
        self.assertEqual(src.candidates(dict(pages, claude='\n'.join(reversed(rows)))), ['gpt-7-light'])
        for changed in (index + '\n/models/mythos-5-3/overview', index.replace(rows[0], ''),
                        index + '\n' + rows[0], index.replace('Verification required', 'Public', 1),
                        index.replace('$8', '$9'), index.replace('128K', '256K'),
                        index + '\nMythos is now public.', 'All links removed'):
            with self.subTest(index=changed):
                self.assertIn('claude-mythos', src.candidates(dict(pages, claude=changed)))
        for config in ('Use `claude-mythos-5-2`', 'MYTHOS', ''):
            pages['claude-config'] = config
            self.assertIn('claude-mythos', src.candidates(pages))
        del pages['claude-config']
        self.assertIn('claude-mythos', src.candidates(pages))
        self.assertFalse(any('mythos' in mid for mid in src.CLAUDE))

    def test_report_hold_keeps_verified_site_and_fails_slot(self):
        files = {k: (radar.RADAR / k).read_bytes() for k in op.FILES}
        data = radar.load()
        cat = radar.catalog(data)
        published = delivery.summary(data, cat, radar.model_facts(data))
        with tempfile.TemporaryDirectory() as tmp, patch.object(radar, 'RADAR'), \
                patch.object(op, 'head', return_value='main'), patch.object(op, 'deployed', return_value=True), \
                patch.object(op, 'snapshot', return_value=files), patch.object(op, 'live'), \
                patch.object(op, 'publish') as push, patch.object(delivery, 'deliver') as post, \
                patch.object(src, 'collect', return_value={}), patch.object(src, 'candidates', return_value=[]), \
                patch.object(src, 'discover', return_value=cat['agents']), patch.object(b, 'collect', side_effect=ValueError), \
                patch.object(src, 'change_api', side_effect=lambda mid, item, pages: item):
            with self.assertRaises(ValueError):
                op.operate(Path(tmp), None, True)
            push.assert_not_called()
            self.assertEqual(post.call_args.args[1:3], ('main', published))
