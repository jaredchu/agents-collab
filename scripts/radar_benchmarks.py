"""Bounded refresh of attributed benchmark observations. Never infer missing scores."""
import concurrent.futures
import hashlib
import json
import re
import subprocess
from decimal import Decimal

from radar_sources import require, run

ANTHROPIC = ('opus', 'sonnet', 'haiku')
CARDS = ('gemini-4-neon', 'gemini-4-carbon', 'gemini-4-hydrogen', 'gemini-helium')
REPORTS = {**{k: 'https://www.anthropic.com/claude/' + k for k in ANTHROPIC},
           **{k: f'https://deepmind.google/models/model-cards/{k}/' for k in CARDS},
           'grok-4-7': 'https://x.ai/news/grok-4-7#model-improvements'}
METHODS = {k: f'https://deepmind.google/models/evals-methodology/{k}/' for k in CARDS}
METHOD_SHA = {
    'gemini-4-neon': 'c260182978984944d5b7c8ce1012ecdcb10f184296b2469e4f356527499f56f0',
    'gemini-4-carbon': 'f6bb6fdc2406db5229e8d2fdf82f8844b6e9da3a5b90c58e6b72d398af81e549',
    'gemini-4-hydrogen': 'e6ef1f92efbce0a02975e0f7fd495b7c04114ba81bf9c12d7be6204f826c58d0',
    'gemini-helium': 'eab3fae4f293f172131c00996b21f83facf63d4edc0b23d9e139ecda5f551bba',
}
# Explicit report, model column, ordered rows (Terminal first). Merged category
# cells in the Google tables omit one or two columns on subsequent rows.
ANT_ROWS = ('Agentic codingTerminal-Bench 4.1', 'Agentic codingFrontierCode 2.0 Main')
EARLY = ('Agentic codingTerminal-Bench 4.0', 'Agentic codingFrontierCode 1.1 (Main)')
HELIUM = 'Terminal-Bench 4.1 | Cheating adjusted'
SELECT = {
    'claude-opus-5-6': ('opus', 'Opus 5.6', ANT_ROWS),
    'claude-opus-5-5-high': ('opus', 'Opus 5.5', ANT_ROWS),
    'claude-fable-5-2': ('opus', 'Fable 5.2', ANT_ROWS),
    'gpt-6.3-astra': ('opus', 'GPT-6.3 Astra', ANT_ROWS),
    'claude-sonnet-5-6': ('sonnet', 'Sonnet 5.6', ANT_ROWS),
    'claude-sonnet-5-5-high': ('sonnet', 'Sonnet 5.5', ANT_ROWS),
    'gpt-6.2-sol': ('sonnet', 'GPT-6.2 Sol', ANT_ROWS),
    'claude-haiku-5-5': ('haiku', 'Haiku 5.5', EARLY),
    'gpt-6-luna': ('haiku', 'GPT-6 Luna', EARLY),
    'gemini-4-neon-high': ('gemini-4-neon', 'Gemini 4 Neon',
                           ('Terminal-bench 4.1 | Cheating adjusted accuracy', 'FrontierCode 2.0 | Main score')),
    'gemini-4-carbon-high': ('gemini-4-carbon', 'Gemini 4 Carbon',
                             ('Terminal-Bench 4.0 (AA) | ', 'FrontierSWE 2 | ')),
    'gemini-4-hydrogen-high': ('gemini-4-hydrogen', 'Gemini 4 Hydrogen',
                               ('Terminal-Bench 4.1 | Cheating-adjusted', 'Agentic coding | SWE-sweep | ')),
    'gemini-helium-high': ('gemini-helium', 'Gemini Helium', (HELIUM, 'Antigravity CLI')),
    'gpt-6.1-terra': ('gemini-helium', 'GPT-6.1 Terra', (HELIUM, 'Agentic coding | SWE-sweep | mini-SWE')),
    'grok-4.7': ('grok-4-7', 'Grok 4.7xHigh',
                 ('Multi-hour terminal workTerminal-Bench 4.0', 'Software engineeringCursorBench 4.0')),
}
# Fingerprints cover the reviewed method text, headers, effort markers and
# surrounding comparison cells. Only the selected percentages may vary.
PINS = {
    'opus': 'e3f6ed7448c60bd3fbbcc42af49a89a10b5e3e5966102fb7e26dd003ed16f21a',
    'sonnet': '4f5f5fbade389c3e3f8a090588f6853506ece5fdf7eaeb76b2ae31fcaeff40c2',
    'haiku': '53f9b8fb61983d6d91b947b206d8db4940ec5a2c16713ee3fb422868fd4ff1ba',
    'gemini-4-neon': '808bc27dd6af839aa80d713f456b608b7dd0831c685a66669623f71c7b649bfe',
    'gemini-4-carbon': '0f2094290c73124d22953a7e631cf575945d5e96e478007231a5d93a457583d7',
    'gemini-4-hydrogen': 'f3c1ccdbd6050f347d32ccaac5d7217df70ae1087136f16de07845c0725e7bac',
    'gemini-helium': '3ddda4ada93e0c60adf8e673e2534bdafa448852e97188e4e1215d4624d8c961',
    'grok-4-7': 'a3e08f07b799c543f2af9ab69b1dea56d3a4e331c892e4f99564306050ad79a8',
}
SCHEMA_PIN = '9ea2e557c3bcda4ea098869c54ad1e53d957a305a7d3313135aa87a016aa0d51'


def sha(text):
    return hashlib.sha256(text.encode()).hexdigest()


def schema(models):
    return sha(json.dumps({mid: [v.get('report'), v.get('method'), v.get('conditions'),
                                 [b['test'] for b in v['benchmarks']]] for mid, v in models.items()}, sort_keys=True))


def section(key, page):
    title = ('## Benchmarks' if key in ANTHROPIC else '## Evaluation' if key in CARDS else
             '## [Model Improvements](https://spacexsi.com/news/grok-4-7#model-improvements)')
    _, rest = page.split('\n' + title + '\n')
    text, _ = rest.split('\n## ', 1)
    return text.splitlines()


def single(lines, prefix):
    pos, = [i for i, line in enumerate(lines) if line.startswith(prefix)]
    return pos


def read_table(key, page):
    lines = section(key, page)
    scores = {}
    for mid, (source, name, labels) in SELECT.items():
        if key != source:
            continue
        values = []
        for label in labels:
            if key == 'grok-4-7':
                require(lines[1] == name)
                pos = single(lines, label) + 1
                row, idx = [lines[pos]], 0
            else:
                header = '|  | ' if key in ANTHROPIC else '| Category | Benchmark | Notes | '
                cols = lines[single(lines, header)][len(header):-2].split(' | ')
                require(cols.count(name) == 1)
                pos = single(lines, '| ' + label + ' | ')
                row = lines[pos].split(' | ')
                require(len(row) == len(cols) + len(label.split(' | ')))
                idx = len(row) - len(cols) + cols.index(name)
            score = re.fullmatch(r'(?:\*\*)?([0-9]{1,3}(?:\.[0-9]{1,2})?)%(?:\*\*)?(?:Xhigh effort)?(?: \|)?', row[idx])
            require(score and Decimal(score[1]) <= 100)
            values.append(score[1])
            row[idx] = row[idx][:score.start(1)] + '@' + row[idx][score.end(1):]
            lines[pos] = ' | '.join(row)
        scores[mid] = values
    return scores, sha('\n'.join(lines))


def refresh(facts, reports, today):
    models = facts['models']
    require(schema(models) == SCHEMA_PIN and set(reports) == set(REPORTS))
    updates = []
    for key, page in reports.items():
        scores, digest = read_table(key, page)
        require(digest == PINS[key])
        for mid, values in scores.items():
            for item, value in zip(models[mid]['benchmarks'], values):
                old = Decimal(str(item['percent']))
                if old != Decimal(value):
                    require(abs(old - Decimal(value)) <= 5)
                    updates.append((item, value))
    # Hold unusual batch revisions, even if the row structure still matches.
    require(len(updates) <= 3)
    if updates:
        facts['benchmarksCheckedOn'] = today
        for item, value in updates:
            item['percent'] = float(value)


def fetch(key):
    if key in METHODS:
        pdf = subprocess.run(['/usr/bin/curl', '-qfsSL', '--proto', '=https', '--max-time', '30',
                              '--max-filesize', '4000000', METHODS[key]], check=True, capture_output=True).stdout
        require(hashlib.sha256(pdf).hexdigest() == METHOD_SHA[key])
    return run('browser-act', 'stealth-extract', REPORTS[key], '--content-type', 'markdown')


def collect():
    with concurrent.futures.ThreadPoolExecutor(3) as pool:
        return dict(zip(REPORTS, pool.map(fetch, REPORTS)))
