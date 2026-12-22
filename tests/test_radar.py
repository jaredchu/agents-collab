"""Offline Radar contract and release-source failures; never runs a client."""
import contextlib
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


if __name__ == '__main__':
    unittest.main()
