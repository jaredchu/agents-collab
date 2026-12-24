"""Offline Radar contract and release-source failures; never runs a client."""
import contextlib
import copy
import datetime as dt
import tempfile
import shutil
from http.client import BadStatusLine, IncompleteRead
import io
import json
from pathlib import Path
import sys
import unittest
from unittest.mock import patch

sys.path.insert(0, str(Path(__file__).resolve().parents[1] / 'scripts'))
try:
    import radar
    import refresh_radar as refresh
    import check_radar_versions as check
finally:
    sys.path.pop(0)


class Radar(unittest.TestCase):
    def setUp(self):
        self.data = radar.load()
        self.page = (radar.RADAR / 'index.html').read_text(encoding='utf-8')

    def test_subscription_is_one_direct_public_link_without_referrer(self):
        link = '<a rel="noreferrer" href="https://t.me/AgentsCollabRadar">Subscribe on Telegram ↗</a>'
        for page in (self.page, radar.render(self.page.replace(link, ''), self.data)):
            self.assertEqual(page.count(link), 1)
            self.assertEqual(page.count('t.me/'), 1)
            self.assertNotIn('telegram.org', page)

    def test_snapshot_matches_buildless_page(self):
        self.assertEqual(radar.render(self.page, self.data), self.page)
        self.assertEqual(self.page.count('class="radar-row"'), 5)
        self.assertIn('href="latest.json"', self.page)
        self.assertNotIn('<script src=', self.page)
        self.assertIn(self.data['checkedOn'], self.page)
        for row in self.data['agents'].values():
            for model in row['models']:
                self.assertIn('<code>' + model['id'] + '</code>', self.page)
        self.data['agents']['agy']['note'] = '<script>alert(1)</script>'
        changed = radar.render(self.page, self.data)
        self.assertNotEqual(changed, self.page)
        self.assertIn('&lt;script&gt;', changed)
        self.assertNotIn('<script>alert', changed)

    def test_missing_rows_unknown_fields_source_swaps_and_previews_fail(self):
        for modify in [lambda rows: rows.pop('agy'),
                       lambda rows: rows['agy'].update(raw='unreviewed'),
                       lambda rows: rows['codex']['releases']['npm latest'].update(source='https://example.org'),
                       lambda rows: rows['claude']['releases']['Stable'].update(version='1.0.0-beta'),
                       lambda rows: rows['grok']['models'].append(rows['grok']['models'][0]),
                       lambda rows: rows['freehand']['models'][0].update(evidence='Certified')]:
            data = radar.load()
            modify(data['agents'])
            with self.assertRaises(ValueError):
                radar.validate(data)
        with self.assertRaises(ValueError):
            check.metadata('{"version":"1.0.0","version":"2.0.0"}')

    def test_probe_does_not_transfer_to_new_release_model_or_date(self):
        for field in ('version', 'model', 'date'):
            data = radar.load()
            row = data['agents']['claude']
            row['releases']['Latest']['version'] = '1.0.0'
            row['models'][0] = dict(name='Example', id='example', evidence='Probed', probe=dict(
                version='1.0.0', channel='Latest', model='example', date=data['checkedOn']))
            radar.validate(data)
            row['models'][0]['probe'][field] = 'different'
            with self.assertRaises(ValueError):
                radar.validate(data)

    def guide(self):
        return json.loads((radar.RADAR / 'freehand.json').read_text(encoding='utf-8'))

    def test_family_coverage_and_advice_for_every_client_model(self):
        rows = radar.guidance(self.data)
        self.assertEqual([len(rows[k]) for k in radar.CHANNELS], [4, 4, 4, 6, 2])
        self.assertEqual(rows['claude']['claude-fable-5-2']['status'], 'cost')
        self.assertIn('#fable-and-usage-credits', self.page)
        self.assertIn('Review unverified.', rows['claude']['claude-fable-5-2']['reason'])
        self.assertIn('../guide/#backend', self.page)
        self.assertIn('Antigravity 1.6.1', rows['agy']['gemini-4-neon-high']['reason'])
        self.assertIn('Grok Build 1.0.116', rows['grok']['grok-4.7']['reason'])
        self.assertEqual(rows['freehand']['gpt-6.3-astra']['status'], 'direct')
        self.assertEqual(rows['codex'], rows['freehand'])
        self.assertEqual({(k, mid) for k in rows for mid, entry in rows[k].items()
                          if entry['status'] == 'review'},
                         {('claude', 'claude-opus-5-6'), ('agy', 'gemini-4-neon-high'),
                          ('grok', 'grok-4.7')})
        self.assertEqual(self.page.count('class="fit '), 20)
        self.assertNotIn('highlights two models', self.page)

    def test_stale_missing_or_borrowed_guidance_is_rejected(self):
        for change in [lambda g: g.update(checkedOn='2020-01-01'),
                       lambda g: g['agents']['claude'].pop('claude-fable-5-2'),
                       lambda g: g['agents']['codex']['gpt-6.3-astra'].update(reason='Codex native'),
                       lambda g: g['agents']['claude']['claude-opus-5-6'].update(study='trio-review'),
                       lambda g: g['agents']['grok']['grok-4.7-build-fast'].update(status='review'),
                       lambda g: g['agents']['agy'].update(extra={}),
                       lambda g: g['agents']['claude']['claude-fable-5-2'].update(status='unknown')]:
            guide = self.guide()
            change(guide)
            with self.assertRaises(ValueError):
                radar.validate_guidance(self.data, guide)

    def test_reason_is_plain_text(self):
        guide = self.guide()
        guide['agents']['claude']['claude-haiku-5-5']['reason'] = '<img src=x>'
        with patch.object(radar, 'guidance', return_value=guide['agents']):
            page = radar.render(self.page, self.data)
        self.assertIn('&lt;img src=x&gt;', page)
        self.assertNotIn('<img src=x>', page)

    def facts(self):
        return json.loads((radar.RADAR / 'models.json').read_text(encoding='utf-8'))

    def test_corrected_scores_still_pass_the_publication_contract(self):
        files = {p.name: p.read_bytes() for p in radar.RADAR.iterdir() if p.is_file()}
        with tempfile.TemporaryDirectory() as tmp, patch.object(radar, 'RADAR', Path(tmp)):
            for name, content in files.items():
                (radar.RADAR / name).write_bytes(content)
            baseline = self.facts()
            for mid, item in baseline['models'].items():
                for index, row in enumerate(item['benchmarks']):
                    with self.subTest(mid=mid, score=index):
                        corrected = copy.deepcopy(baseline)
                        value = row['percent']
                        corrected['models'][mid]['benchmarks'][index]['percent'] = (
                            value - 0.5 if value > 1 else value + 0.5)
                        (radar.RADAR / 'models.json').write_text(json.dumps(corrected))
                        self.page = radar.render(files['index.html'].decode(), self.data)
                        self.assertNotEqual(self.page, files['index.html'].decode())
                        self.assertEqual(self.page, radar.render(self.page, self.data))
                        self.test_model_facts_match_every_row_and_keep_variants_separate()

    def test_model_facts_match_every_row_and_keep_variants_separate(self):
        models = radar.model_facts(self.data)
        self.assertEqual(len(models), 16)
        self.assertEqual(sum(len(f['benchmarks']) for f in models.values()), 30)
        self.assertEqual(self.page.count('class="api-spec"'), 20)
        self.assertEqual(self.page.count('class="benchmarks"'), 20)
        self.assertEqual(self.page.count('Sources for GPT-6.3 Astra'), 2)
        self.assertIn('href="models.json"', self.page)
        self.assertEqual(models['grok-4.7-build-fast'], dict(api=None, benchmarks=[]))
        self.assertIsNone(models['grok-4.7']['api']['output'])
        self.assertIn('Output: not verified', self.page)
        self.assertIn('up to 100K prompt tokens:', self.page)
        self.assertIn('Above 100K:', self.page)
        self.assertIn('No verified score for this variant', self.page)
        self.assertIn('per segment', models['gemini-4-neon-high']['api']['output'])
        self.assertEqual(models['claude-fable-5-2']['benchmarks'][0]['test'], 'Terminal-Bench 4.1')
        for name, facts in models.items():
            start = self.page.index('<code>' + name + '</code>', self.page.index('class="radar-row"'))
            item = self.page[start:self.page.index('</li>', start)]
            if facts['api']:
                self.assertIn(facts['api']['source'], item)
                self.assertIn(facts['api']['price'], item)
            for score in facts['benchmarks']:
                self.assertIn(facts['report'], item)
                self.assertIn(f'{score["test"]} <strong>{score["percent"]}%</strong>', item)

    def test_stale_facts_invalid_scores_and_untrusted_sources_fail(self):
        for change in [lambda f: f.update(checkedOn='2020-01-01'),
                       lambda f: f['models'].pop('gpt-6.2-sol'),
                       lambda f: f['models'].update(unlisted={}),
                       lambda f: f['models']['claude-opus-5-6'].update(report='javascript:bad'),
                       lambda f: f['models']['gpt-6.3-astra']['api'].update(source='https://developers.openai.com.bad/'),
                       lambda f: f['models']['grok-4.7'].update(conditions=''),
                       lambda f: f['models']['grok-4.7']['benchmarks'].extend(
                           f['models']['grok-4.7']['benchmarks'][:1])]:
            facts = self.facts()
            change(facts)
            with self.assertRaises(ValueError):
                radar.validate_models(self.data, facts)
        for invalid in (True, -1, 101, '0', float('nan')):
            facts = self.facts()
            facts['models']['claude-opus-5-6']['benchmarks'][0]['percent'] = invalid
            with self.assertRaises(ValueError):
                radar.validate_models(self.data, facts)

    def test_zero_score_and_html_are_rendered_safely(self):
        entry = self.facts()['models']['claude-opus-5-6']
        entry['benchmarks'][0].update(test='<bad>', percent=0)
        entry['api']['inputs'] = '<bad>'
        entry['conditions'] = '<bad>'
        result = radar.reference('<bad>', entry)
        self.assertNotIn('<bad>', result)
        self.assertEqual(result.count('&lt;bad&gt;'), 4)
        self.assertIn('0%', result)

    def test_stable_is_not_latest_and_local_is_not_remote(self):
        with patch.object(check, 'fetch', return_value='1.2.3') as fetch:
            self.assertEqual(check.target('claude', 'Stable', None), '1.2.3')
            fetch.assert_called_once_with(radar.CLAUDE + 'stable')
        result = dict(error=None, channel='stable', currentVersion='1.2.3', latestVersion='1.2.4')
        self.assertEqual(check.target('grok', 'Stable', result), '1.2.4')
        for invalid in (None, dict(result, channel='nightly'), dict(result, error='timeout')):
            with self.assertRaises(ValueError):
                check.target('grok', 'Stable', invalid)

    def test_disagreement_prerelease_and_yanked_package_are_not_updates(self):
        npm = json.dumps(dict(name='@openai/codex', version='1.2.3'))
        release = dict(tag_name='rust-v1.2.3', draft=False, prerelease=False)
        for response in (dict(release, tag_name='rust-v1.2.4'), dict(release, prerelease=True)):
            with patch.object(check, 'fetch', side_effect=[npm, json.dumps(response)]), self.assertRaises(ValueError):
                check.target('codex', 'npm latest', None)
        package = dict(info=dict(name='freehand-ai', version='1.2.3', yanked=True))
        with patch.object(check, 'fetch', return_value=json.dumps(package)), self.assertRaises(ValueError):
            check.target('freehand', 'PyPI', None)

    def test_invalid_snapshot_stops_before_requests_and_returns_unverified(self):
        errors = io.StringIO()
        with patch.object(check, 'load', side_effect=ValueError('private diagnostic')), \
                patch.object(check, 'fetch') as fetch, contextlib.redirect_stderr(errors):
            self.assertEqual(check.main([]), 2)
        fetch.assert_not_called()
        self.assertNotIn('private diagnostic', errors.getvalue())

    def test_failure_keeps_previous_data_and_reports_other_channels(self):
        before = json.dumps(self.data)
        for fault, code in [(OSError('private diagnostic'), 2), (BadStatusLine('private diagnostic'), 2),
                            (IncompleteRead(b'private diagnostic'), 2), ('1.0.0', 1)]:
            out = io.StringIO()
            with patch.object(check, 'target', side_effect=[fault] + ['0.0.1'] * 5), contextlib.redirect_stdout(out):
                self.assertEqual(check.compare(self.data, None), code)
            self.assertNotIn('private diagnostic', out.getvalue())
            self.assertIn('grok / Stable: review', out.getvalue())
            self.assertEqual(json.dumps(self.data), before)


class ReleaseRefresh(unittest.TestCase):
    def setUp(self):
        self.data = radar.load()
        self.targets = {key: {channel: release['version'] for channel, release in row['releases'].items()}
                        for key, row in self.data['agents'].items()}
        self.today = dt.datetime.now(dt.timezone.utc).date().isoformat()

    def test_structured_page_date_tracks_release_not_model_review(self):
        page = (radar.RADAR / 'index.html').read_text(encoding='utf-8')
        dates = [self.data['releasesCheckedOn'], radar.catalog(self.data)['observedOn'],
                 json.loads((radar.RADAR / 'models.json').read_text())['apiCheckedOn']]
        dates.append(json.loads((radar.RADAR / 'models.json').read_text())['benchmarksCheckedOn'])
        old = '"dateModified":"' + max(dates) + '"'
        self.assertEqual(page.count(old), 1)
        self.assertEqual(radar.render(page.replace(old, '"dateModified":"2000-01-01"'), self.data), page)
        for invalid in [page.replace(old, ''), page.replace(old, old + ',' + old)]:
            with self.assertRaises(ValueError):
                radar.render(invalid, self.data)

    def test_exact_release_change_only_and_quiet_rerun(self):
        expected = copy.deepcopy(self.data)
        for key, versions in self.targets.items():
            for name, old in versions.items():
                major, minor, patch_no = refresh.parts(old)
                value = f'{major}.{minor}.{patch_no + 1}'
                versions[name] = value
                expected['agents'][key]['releases'][name]['version'] = value
        expected['releasesCheckedOn'] = self.today
        result = refresh.updated(self.data, self.targets, self.today)
        self.assertEqual(result, expected)
        self.assertEqual(refresh.updated(result, self.targets, self.today), result)
        self.assertEqual(self.data, radar.load())

    def test_reject_rollback_jump_unknown_or_missing_channels(self):
        for value in ['0.0.0', '99.0.0', '01.2.3', '1.2.3-rc', '1.2.3\n', '1.2.3; echo']:
            with self.subTest(value=value), self.assertRaises(ValueError):
                refresh.updated(self.data, dict(self.targets, grok={'Stable': value}), self.today)
        for targets in [dict(self.targets, codex={}), dict(self.targets, extra={}),
                        dict(self.targets, claude=dict(self.targets['claude'], Stable='2.999999.0'))]:
            with self.assertRaises(ValueError):
                refresh.updated(self.data, targets, self.today)
        for date in ['2000-01-01', '9999-01-01']:
            with self.assertRaises(ValueError):
                radar.validate(dict(self.data, releasesCheckedOn=date))

    def test_grok_stable_mirrors_and_other_five_channels_required(self):
        with patch.object(check, 'fetch', side_effect=['1.0.116', '1.0.117']), self.assertRaises(ValueError):
            refresh.releases()
        with patch.object(check, 'fetch', return_value=self.targets['grok']['Stable']) as fetch, \
                patch.object(check, 'target', side_effect=lambda a, c, _: self.targets[a][c]) as target:
            self.assertEqual(refresh.releases(), self.targets)
            self.assertEqual([call.args[0] for call in fetch.call_args_list], [
                'https://x.ai/cli/stable', 'https://storage.googleapis.com/grok-build-public-artifacts/cli/stable'])
            self.assertEqual(target.call_count, 5)

    def test_staged_tree_no_writes_on_hold_or_quiet_day(self):
        with tempfile.TemporaryDirectory() as tmp:
            root = shutil.copytree(radar.RADAR, Path(tmp) / 'radar')
            with patch.object(radar, 'RADAR', root):
                def files():
                    return {p.name: p.read_bytes() for p in root.iterdir() if p.is_file()}
                before = files()
                with patch.object(refresh, 'releases', side_effect=OSError), self.assertRaises(OSError):
                    refresh.main()
                with patch.object(refresh, 'releases', return_value=self.targets):
                    refresh.main()
                    self.assertEqual(before, files())
                    old = refresh.parts(self.targets['codex']['npm latest'])
                    self.targets['codex']['npm latest'] = f'{old[0]}.{old[1]}.{old[2] + 1}'
                    refresh.main()
                    after = files()
                    self.assertEqual({k for k in before if before[k] != after[k]}, {'index.html', 'latest.json'})
                    self.assertIn('Models &amp; guidance', after['index.html'].decode())
                    refresh.main()
                    self.assertEqual(after, files())
                    (root / 'index.html').write_text(after['index.html'].decode().replace('CLI releases', 'drift'))
                    with self.assertRaises(ValueError):
                        refresh.main()


if __name__ == '__main__':
    unittest.main()
