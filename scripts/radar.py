"""Render the reviewed Radar snapshot into buildless HTML. Offline, check-only by default."""
import argparse
import datetime as dt
from html import escape
import json
from pathlib import Path
import re

RADAR = Path(__file__).resolve().parents[1] / 'website' / 'radar'
CLAUDE = 'https://storage.googleapis.com/claude-code-dist-86c565f3-f756-42ad-8dfa-d59b1c096819/claude-code-releases/'
CHANNELS = {
    'freehand': {'PyPI': 'https://pypi.org/project/freehand-ai/'},
    'codex': {'npm latest': 'https://registry.npmjs.org/@openai%2fcodex/latest'},
    'claude': {'Latest': CLAUDE + 'latest', 'Stable': CLAUDE + 'stable'},
    'agy': {'macOS arm64': 'https://antigravity-cli-auto-updater-974169037036.us-central1.run.app/manifests/darwin_arm64.json'},
    'grok': {'Stable': 'grok update --check --json'},
}
CATALOGS = {
    'freehand': 'freehand models', 'codex': 'codex debug models',
    'claude': 'https://code.claude.com/docs/en/model-config',
    'agy': 'agy models', 'grok': 'grok models',
}


def version(value):
    if not isinstance(value, str) or not re.fullmatch(r'[0-9]+\.[0-9]+\.[0-9]+', value):
        raise ValueError('expected a three-part production version')
    return value


def fields(obj, expected):
    if not isinstance(obj, dict) or set(obj) != set(expected):
        raise ValueError(f'expected fields: {list(expected)}')


def unique(pairs):
    if len(dict(pairs)) != len(pairs):
        raise ValueError('duplicate JSON key')
    return dict(pairs)


def validate(data):
    fields(data, ['schemaVersion', 'checkedOn', 'scope', 'agents'])
    if type(data['schemaVersion']) is not int or data['schemaVersion'] != 1:
        raise ValueError('unsupported Radar schema')
    date = dt.date.fromisoformat(data['checkedOn'])
    if date.isoformat() != data['checkedOn'] or date > dt.datetime.now(dt.timezone.utc).date():
        raise ValueError('expected a completed UTC check date')
    fields(data['agents'], CHANNELS)
    for key, row in data['agents'].items():
        keys = ['name', 'releases', 'models', 'modelSource', 'note', 'study']
        if key != 'claude':
            keys.append('catalogVersion')
            version(row['catalogVersion'])
        fields(row, keys)
        fields(row['releases'], CHANNELS[key])
        for label, release in row['releases'].items():
            fields(release, ['source', 'version'])
            version(release['version'])
            if release['source'] != CHANNELS[key][label]:
                raise ValueError('unexpected release source')
        if row['modelSource'] != CATALOGS[key] or not re.fullmatch('[a-z0-9-]+', row['study']):
            raise ValueError('unexpected model source or study')
        if not isinstance(row['models'], list) or not row['models']:
            raise ValueError('expected model list')
        ids = set()
        for model in row['models']:
            expected = ['id', 'name', 'evidence']
            if model.get('evidence') == 'Probed':
                expected.append('probe')
            fields(model, expected)
            mid = model['id']
            if mid in ids or not re.fullmatch('[a-z0-9][a-z0-9.-]*', mid):
                raise ValueError('duplicate or invalid model ID')
            ids.add(mid)
            if model['evidence'] not in (('Documented', 'Probed') if key == 'claude' else ('Listed',)):
                raise ValueError('unknown evidence level')
            if model['evidence'] == 'Probed':
                probe = model['probe']
                fields(probe, ['model', 'channel', 'version', 'date'])
                release = row['releases'].get(probe['channel'])
                if (not release or probe['version'] != release['version'] or
                        probe['date'] != data['checkedOn'] or probe['model'] != mid):
                    raise ValueError('probe does not match model, release and check date')
        for value in [data['scope'], row['name'], row['note'], *(m['name'] for m in row['models'])]:
            if not isinstance(value, str) or not value.strip():
                raise ValueError('expected plain text')


def load():
    data = json.loads((RADAR / 'latest.json').read_text(encoding='utf-8'), object_pairs_hook=unique)
    validate(data)
    return data


def source(text, title):
    if text.startswith('https://'):
        return f'<a href="{escape(text)}">{title}</a>'
    return f'<code>{escape(text)}</code>'


def entry(key, row):
    name = escape(row['name'])
    releases = []
    for channel, release in row['releases'].items():
        label = escape(channel)
        link = source(release['source'], label) if key != 'grok' else label
        releases.append(f'<span><b>{release["version"]}</b> {link}</span>')
    models = []
    for model in row['models']:
        evidence = model['evidence']
        if evidence == 'Probed':
            evidence += ' on ' + model['probe']['version']
        models.append(f'<li>{escape(model["name"])} <small>{evidence}</small>'
                      f'<code>{model["id"]}</code></li>')
    checks = f'Model source: {source(row["modelSource"], "Claude Code model configuration")}'
    if 'catalogVersion' in row:
        checks += f' on {row["catalogVersion"]}'
    if key == 'grok':
        checks += f' · Release source: {source(row["releases"]["Stable"]["source"], "")}'
    return f'''      <section class="radar-row" aria-labelledby="{key}">
        <h2 id="{key}">{name} <code>{key}</code></h2>
        <div class="channels">{''.join(releases)}</div>
        <ul>{''.join(models)}</ul>
        <details>
          <summary>Notes &amp; sources for {name}</summary>
          <p>{escape(row['note'])}</p>
          <p>{checks} · <a href="../experiments/#{row['study']}">Earlier experiment</a></p>
        </details>
      </section>'''


def render(page, data):
    start, end = '<!-- radar:start -->', '<!-- radar:end -->'
    if page.count(start) != 1 or page.count(end) != 1 or page.index(end) < page.index(start):
        raise ValueError('missing or ambiguous Radar markers')
    date = data['checkedOn']
    header = f'''      <div class="radar-stamp">
        <span>Checked <time datetime="{date}">{date}</time> UTC</span>
        <a rel="noreferrer" href="https://t.me/AgentsCollabRadar">Subscribe on Telegram ↗</a>
        <a href="latest.json">View JSON ↗</a>
      </div>
      <p class="radar-limit">{escape(data['scope'])}</p>'''
    body = '\n'.join(entry(key, data['agents'][key]) for key in CHANNELS)
    return page.split(start)[0] + start + '\n' + header + '\n' + body + '\n      ' + end + page.split(end)[1]


if __name__ == '__main__':
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--write', action='store_true', help='refresh the snapshot block in the source page')
    args = parser.parse_args()
    path = RADAR / 'index.html'
    original = path.read_text(encoding='utf-8')
    rendered = render(original, load())
    if args.write:
        path.write_text(rendered, encoding='utf-8')
    elif rendered != original:
        raise SystemExit('Radar is out of sync. Review latest.json, then run scripts/radar.py --write.')
