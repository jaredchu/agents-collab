"""No external services, operator runs, or Chrome sessions."""
import importlib.util
from pathlib import Path
import subprocess
import sys
from types import SimpleNamespace
import unittest
from unittest.mock import patch

sys.path.insert(0, str(Path(__file__).resolve().parents[1] / 'scripts'))
try:
    import radar_benchmarks as benchmarks
    import radar_render as renderer
    import radar_sources as sources
finally:
    sys.path.pop(0)


class Renderer(unittest.TestCase):
    def test_dependency_drift_stops_before_browser_import(self):
        with patch.object(renderer, 'version', return_value='unexpected'), \
                self.assertRaisesRegex(ValueError, 'package version mismatch'):
            renderer.collect(renderer.PRICING)

    def test_public_sources_use_only_renderer(self):
        with patch.object(sources, 'run', side_effect=AssertionError), \
                patch.object(sources, 'render', side_effect=lambda url: url) as render:
            self.assertEqual(sources.collect(), sources.URLS)
            self.assertEqual(render.call_count, 13)
        with patch.object(benchmarks, 'render', return_value='report') as render:
            self.assertEqual(benchmarks.fetch('opus'), 'report')
            render.assert_called_once_with(benchmarks.REPORTS['opus'])

    def test_method_failure_precedes_render(self):
        with patch.object(benchmarks.subprocess, 'run', return_value=SimpleNamespace(stdout=b'wrong')), \
                patch.object(benchmarks, 'render') as render, self.assertRaises(ValueError):
            benchmarks.fetch(benchmarks.CARDS[0])
        render.assert_not_called()

    def test_no_inherited_account_environment_or_fallback(self):
        with patch.object(renderer.subprocess, 'run', return_value=SimpleNamespace(stdout=' ')) as run:
            with self.assertRaises(ValueError):
                renderer.render(renderer.PRICING)
            args, opts = run.call_args
            self.assertEqual(args[0][1], '-IB')
            self.assertEqual(set(opts['env']), {'HOME', 'TMPDIR', 'PATH', 'LANG'})
            self.assertFalse(Path(opts['env']['HOME']).exists())
            self.assertTrue(opts['check'])
            run.side_effect = subprocess.TimeoutExpired('render', 65)
            with self.assertRaises(subprocess.TimeoutExpired):
                renderer.render(renderer.PRICING)
            self.assertEqual(run.call_count, 2)

    def test_document_identity_includes_redirect_and_fragment(self):
        target = renderer.REDIRECTS[benchmarks.REPORTS['grok-4-7']]
        response = SimpleNamespace(status=200, url=target.split('#')[0],
                                   headers={'content-type': 'text/html; charset=utf-8'})
        renderer.verify(response, target, target)
        for current in (target + '-other', response.url, benchmarks.REPORTS['grok-4-7']):
            with self.assertRaises(ValueError):
                renderer.verify(response, target, current)
        for field, value in [('url', 'https://example.invalid/'), ('headers', {}), ('status', 403)]:
            with patch.object(response, field, value), self.assertRaises(ValueError):
                renderer.verify(response, target, target)


@unittest.skipUnless(importlib.util.find_spec('markdownify') and importlib.util.find_spec('bs4'),
                     'install renderer dependencies for conversion fixtures')
class Documents(unittest.TestCase):
    def test_mythos_access_label_survives_conversion(self):
        url = sources.URLS['claude']
        rows = []
        for version, cost in [('5.2', 8), ('5.1', 10), ('5', 10)]:
            slug = version.replace('.', '-')
            rows.append(
                f'<tr><td><span><a href="/docs/en/models/mythos-{slug}/overview">Claude Mythos {version}</a>'
                f'<button aria-label="Claude Mythos {version} (Verification required)">'
                '<span aria-hidden="true" data-cds="Icon">glyph</span></button></span></td>'
                '<td>1M <small>tokens</small></td><td>128K tokens</td>'
                f'<td>${cost} / MTok</td><td>${cost * 5} / MTok</td></tr>')
        html = '<table>' + ''.join(rows) + '</table><p>"mythos"</p>'
        pages = {mid: '' for mid in sources.GPT}
        pages.update({'claude-config': 'Fable 5.2', 'claude': renderer.markdown(html, url)})
        self.assertNotIn('glyph', pages['claude'])
        self.assertNotIn('claude-mythos', sources.candidates(pages))
        for changed in (html.replace('Verification required', 'Public', 1), html.replace('aria-label', 'title', 1),
                        html.replace('</button>', 'Now public</button>', 1)):
            pages['claude'] = renderer.markdown(changed, url)
            self.assertIn('claude-mythos', sources.candidates(pages))
        other = html.replace('mythos', 'opus').replace('Mythos', 'Opus')
        self.assertNotIn('Verification required', renderer.markdown(other, url))

    def test_pricing_tier_must_be_bound_and_unambiguous(self):
        url = renderer.REDIRECTS[renderer.PRICING]
        html = '<div><h2>Gemini 4</h2>'
        for i, label in enumerate(['Standard Model', 'Priority', 'Batch / Deferred']):
            selected = 'false' if i else 'true'
            html += f'<button role="tab" id="t{i}" aria-selected="{selected}">{label}</button>'
        for i in range(3):
            active = 'false' if i else 'true'
            html += (f'<div role="tabpanel" aria-labelledby="t{i}" data-tab-panel-active="{active}">'
                     f'<table><tr><td>amount{i}</td></tr></table></div>')
        html += '</div>'
        result = renderer.markdown(html, url)
        self.assertIn('amount0', result)
        self.assertNotIn('amount1', result)
        self.assertNotIn('amount2', result)
        for bad in [html * 2, html.replace('t1"', 't2"'), html.replace('Standard Model', 'Discount'),
                    html.replace('aria-labelledby="t0"', 'aria-labelledby="t1"'),
                    html.replace('active="true"', 'active="false"'),
                    html.replace('selected="true"', 'selected="false"')]:
            with self.assertRaises(ValueError):
                renderer.markdown(bad, url)

    def test_only_matching_empty_labels_are_removed(self):
        url = benchmarks.REPORTS['haiku']
        html = ('<table><tr aria-hidden="true"><th>Task</th><th></th><td></td></tr>'
                '<tr><th>Task</th><td>77%</td></tr></table>')
        result = renderer.markdown(html, url)
        self.assertEqual(result.count('Task'), 1)
        self.assertIn('77%', result)
        for bad in [html.replace('Task', 'Other', 1), html.replace('<td></td>', '<td>88%</td>')]:
            with self.assertRaises(ValueError):
                renderer.markdown(bad, url)
