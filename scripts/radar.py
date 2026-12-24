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
    'grok': {'Stable': 'https://x.ai/cli/stable'},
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
    fields(data, ['schemaVersion', 'checkedOn', 'releasesCheckedOn', 'scope', 'agents'])
    if type(data['schemaVersion']) is not int or data['schemaVersion'] != 1:
        raise ValueError('unsupported Radar schema')
    date = dt.date.fromisoformat(data['checkedOn'])
    if date.isoformat() != data['checkedOn'] or date > dt.datetime.now(dt.timezone.utc).date():
        raise ValueError('expected a completed UTC check date')
    releases = dt.date.fromisoformat(data['releasesCheckedOn'])
    if (releases.isoformat() != data['releasesCheckedOn'] or
            not date <= releases <= dt.datetime.now(dt.timezone.utc).date()):
        raise ValueError('invalid release snapshot date')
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


# Evidence follows the tested route, not a display name or a similar client.
STUDIES = {
    ('freehand', 'gpt-6.3-astra'): ('direct', 'astra-freehand-model-comparison'),
    ('claude', 'claude-opus-5-6'): ('review', 'opus-56-review'),
    ('agy', 'gemini-4-neon-high'): ('review', 'trio-review'),
    ('grok', 'grok-4.7'): ('review', 'trio-review'),
}
COST_CHECKS = {('claude', 'claude-fable-5-2'): CATALOGS['claude'] + '#fable-and-usage-credits'}
LABELS = {'direct': 'Good fit · direct', 'review': 'Good fit · reviewer',
          'trial': 'Try in Freehand', 'unknown': 'Review unverified', 'cost': 'Check cost first'}


def guidance(data):
    guide = json.loads((RADAR / 'freehand.json').read_text(encoding='utf-8'), object_pairs_hook=unique)
    validate_guidance(data, guide)
    return guide['agents']


def validate_guidance(data, guide):
    fields(guide, ['schemaVersion', 'checkedOn', 'agents'])
    if (type(guide['schemaVersion']) is not int or guide['schemaVersion'] != 1
            or guide['checkedOn'] != data['checkedOn']):
        raise ValueError('Freehand guidance needs a matching review date and supported schema')
    rows = guide['agents']
    fields(rows, CHANNELS)
    for key, row in data['agents'].items():
        fields(rows[key], [m['id'] for m in row['models']])
        for mid, advice in rows[key].items():
            # Codex lists the same IDs, but the advice concerns direct Freehand use only.
            if key == 'codex':
                if advice != rows['freehand'].get(mid):
                    raise ValueError('Codex advice needs the same ID and advice in Freehand')
                continue
            study = STUDIES.get((key, mid))
            fields(advice, ['status', 'reason', 'study'] if study else ['status', 'reason'])
            if not isinstance(advice['reason'], str) or not advice['reason'].strip():
                raise ValueError('missing Freehand rationale')
            if study:
                if (advice['status'], advice['study']) != study:
                    raise ValueError('wrong role or evidence for this model')
            elif key == 'freehand':
                if advice['status'] != 'trial':
                    raise ValueError('untested direct model')
            elif advice['status'] != ('cost' if (key, mid) in COST_CHECKS else 'unknown'):
                raise ValueError('unverified external review')


# The same ID can appear in several catalogs. Different variants never inherit facts.
PUBLISHERS = ('developers.openai.com', 'platform.claude.com', 'www.anthropic.com',
              'docs.cloud.google.com', 'cloud.google.com', 'deepmind.google',
              'docs.grok.com', 'x.ai')


def check_link(url):
    if not isinstance(url, str) or not url.startswith(tuple(f'https://{host}/' for host in PUBLISHERS)):
        raise ValueError('expected a public model source')


def check_text(value):
    if not isinstance(value, str) or not value.strip():
        raise ValueError('missing model detail')


def snapshot_date(value, data):
    day = dt.date.fromisoformat(value)
    if (day.isoformat() != value or value < data['checkedOn'] or
            day > dt.datetime.now(dt.timezone.utc).date()):
        raise ValueError('invalid observation date')


def check_observed(ok):
    if not ok:
        raise ValueError('unexpected catalog selection')


def newest(ids, key):
    # Match public families only. Unexpected version shapes on a tracked route
    # must stop discovery even when the old, parseable version is still listed.
    filtered = {}
    for mid in ids:
        if key in ('codex', 'freehand') and (m := re.fullmatch(r'gpt-(.+)-(astra|terra|sol|luna)', mid)):
            raw, family = m.groups()
        elif key == 'grok' and mid.startswith('grok-'):
            raw = mid[5:]
            family = 'base'
            if raw.endswith('-build-fast'):
                raw, family = raw[:-11], 'build-fast'
            elif not re.fullmatch(r'[0-9.]+', raw) and '-' in raw and not re.fullmatch(r'[0-9.-]+', raw):
                continue  # Other Grok product variants are not the base model.
        elif key == 'agy' and (m := re.fullmatch(r'gemini-(?:(.+)-)?(neon|carbon|hydrogen|helium)-high', mid)):
            raw, family = m.groups()
            if not raw:
                check_observed(family == 'helium')
        elif key in ('agy', 'claude') and (m := re.fullmatch(
                r'claude-(opus|sonnet|haiku|fable)-(.+)' + ('-high' if key == 'agy' else ''), mid)):
            family, raw = m.groups()
            raw = raw.replace('-', '.')
        else:
            continue
        if raw is None:
            version_tuple = (0, 0)
        else:
            check_observed(re.fullmatch(r'[1-9][0-9]?(?:\.(?:0|[1-9][0-9]?))?', raw))
            major, _, minor = raw.partition('.')
            version_tuple = (int(major), int(minor or 0))
        if family in filtered:
            best, chosen = filtered[family]
            check_observed(version_tuple != best or chosen == mid)
            if version_tuple <= best:
                continue
        filtered[family] = (version_tuple, mid)
    return filtered


def validate_rows(rows, prior):
    fields(rows, CHANNELS)
    for k, row in rows.items():
        fields(row, ['ids'] if k == 'claude' else ['ids', 'version'])
        if k != 'claude':
            version(row['version'])
        selected = newest(row['ids'], k)
        old = newest(prior[k]['ids'], k)
        check_observed(old and set(old) == set(selected) and row['ids'] == sorted(x[1] for x in selected.values()))
        check_observed(all(selected[f][0] >= old[f][0] for f in old))
    check_observed(rows['freehand']['ids'] == rows['codex']['ids'])


def catalog(data):
    doc = json.loads((RADAR / 'catalog.json').read_text(encoding='utf-8'), object_pairs_hook=unique)
    fields(doc, ['schemaVersion', 'observedOn', 'agents'])
    if type(doc['schemaVersion']) is not int or doc['schemaVersion'] != 1:
        raise ValueError('invalid catalog')
    snapshot_date(doc['observedOn'], data)
    prior = {k: {'ids': [m['id'] for m in a['models']]} for k, a in data['agents'].items()}
    validate_rows(doc['agents'], prior)
    return doc


def observations(doc, data):
    rows = []
    for key, agent in data['agents'].items():
        checked = {model['id'] for model in agent['models']}
        row = doc['agents'][key]
        label = 'provider documentation' if key == 'claude' else 'catalog on ' + row['version']
        entries = ', '.join(f'<code>{escape(mid)}</code>' + (' (not reviewed)' if mid not in checked else '')
                            for mid in row['ids'])
        rows.append(f'<li><strong>{escape(agent["name"])}</strong> · {escape(label)}: {entries}</li>')
    return ('<details class="catalog"><summary>Observed models · ' + doc['observedOn'] +
            '</summary><p>Newest observed version per tracked family. A single account or provider document, '
            'not a guarantee of access. New IDs have no recommendation until reviewed. '
            '<a href="catalog.json">Catalog JSON</a></p><ul>' + ''.join(rows) + '</ul></details>')


def validate_models(data, facts):
    fields(facts, ['schemaVersion', 'checkedOn', 'apiCheckedOn', 'benchmarksCheckedOn', 'models'])
    snapshot_date(facts['benchmarksCheckedOn'], data)
    snapshot_date(facts['apiCheckedOn'], data)
    if (type(facts['schemaVersion']) is not int or facts['schemaVersion'] != 1
            or facts['checkedOn'] != data['checkedOn']):
        raise ValueError('model facts need a matching date and supported schema')
    ids = {model['id'] for row in data['agents'].values() for model in row['models']}
    fields(facts['models'], sorted(ids))
    for row in facts['models'].values():
        scores = row['benchmarks']
        if not isinstance(scores, list):
            raise ValueError('expected benchmark list')
        keys = ['api', 'benchmarks']
        if scores:
            keys.extend(['conditions', 'report'])
            check_text(row['conditions'])
            check_link(row['report'])
            if 'method' in row:
                keys.append('method')
                check_link(row['method'])
        fields(row, keys)
        tests = set()
        for score in scores:
            fields(score, ['test', 'percent'])
            check_text(score['test'])
            percent = score['percent']
            if (score['test'] in tests or type(percent) not in (int, float)
                    or not 0 <= percent <= 100):
                raise ValueError('invalid or duplicated benchmark')
            tests.add(score['test'])
        api = row['api']
        if api is not None:
            keys = ['source', 'context', 'output', 'inputs', 'price']
            if 'priceSource' in api:
                keys.append('priceSource')
                check_link(api['priceSource'])
            fields(api, keys)
            check_link(api['source'])
            for key in ('context', 'output', 'inputs', 'price'):
                if api[key] is not None:
                    check_text(api[key])


def model_facts(data):
    facts = json.loads((RADAR / 'models.json').read_text(encoding='utf-8'), object_pairs_hook=unique)
    validate_models(data, facts)
    return facts['models']


def trial_hint(facts):
    """Triage a first exercise, never label an exact client/role as tested."""
    terminal = [s for s in facts['benchmarks'] if s['test'] in ('Terminal-Bench 4.0', 'Terminal-Bench 4.1')]
    if len(terminal) != 1:
        return 'Unknown', 'No matching terminal score. No estimate.'
    value = terminal[0]['percent']
    # Coarse, deliberately conservative task suggestions, not calibrated probabilities.
    if value >= 60:
        return 'Multi-step trial', 'Consider a small multi-file exercise with tests.'
    if value >= 40:
        return 'Bounded trial', 'Consider a single bug with a reproducible test.'
    return 'Narrow trial', 'Consider a single diff for inspection.'


def reference(name, facts):
    api = facts['api']
    notes = []
    limits = 'API specifications not verified for this ID.'
    if api:
        context, output, inputs, price = (escape(api[k] or 'not verified')
                                          for k in ('context', 'output', 'inputs', 'price'))
        limits = (f'Context: {context}<br>Output: {output}<br>'
                  f'Input: {inputs}<br>USD per 1M in / out: {price}')
        notes.append(source(api['source'], 'API specifications'))
        if 'priceSource' in api:
            notes.append(source(api['priceSource'], 'Pricing'))
    results = 'No verified score for this variant.'
    if facts['benchmarks']:
        results = '<br>'.join(f'{escape(score["test"])} <strong>{score["percent"]}%</strong>'
                              for score in facts['benchmarks'])
        notes.extend([escape(facts['conditions']), source(facts['report'], 'Benchmark report')])
        if 'method' in facts:
            notes.append(source(facts['method'], 'Method (PDF)'))
    details = ''
    if notes:
        details = (f'<details class="fact-notes"><summary>Sources for {escape(name)}</summary>'
                   f'<p>{" · ".join(notes)}</p></details>')
    title, advice = trial_hint(facts)
    hint = (f'<details class="fact-notes"><summary>Estimate · {title}</summary>'
            f'<p>Low confidence. Reviewed role, read-only and cost limits come first. {advice} <a href="#trial-rule">Why this suggestion?</a></p></details>'
            if title != 'Unknown' else '<br>Estimate unavailable')
    return (f'<div class="api-spec">{limits}</div>'
            f'<div class="benchmarks">{results}{details}{hint}</div>')


def entry(key, row, advice, facts):
    name = escape(row['name'])
    releases = []
    for channel, release in row['releases'].items():
        label = escape(channel)
        link = source(release['source'], label)
        releases.append(f'<span><b>{release["version"]}</b> {link}</span>')
    models = []
    for model in row['models']:
        evidence = model['evidence']
        if evidence == 'Probed':
            evidence += ' on ' + model['probe']['version']
        item = advice[model['id']]
        status = item['status']
        label = LABELS[status]
        if 'study' in item:
            label = f'<a href="../experiments/#{item["study"]}">{label}</a>'
        elif status == 'cost':
            label = f'<a href="{COST_CHECKS[key, model["id"]]}">{label}</a>'
        models.append(f'<li><div>{escape(model["name"])} <small>{evidence}</small>'
                      f'<code>{model["id"]}</code></div>'
                      f'<div class="fit {status}"><strong>{label}</strong> '
                      f'{escape(item["reason"])}</div>'
                      f'{reference(model["name"], facts[model["id"]])}</li>')
    checks = f'Model source: {source(row["modelSource"], "Claude Code model configuration")}'
    if 'catalogVersion' in row:
        checks += f' on {row["catalogVersion"]}'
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
    releases = data['releasesCheckedOn']
    observed = catalog(data)
    dates = json.loads((RADAR / 'models.json').read_text(encoding='utf-8'))
    api_date = dates['apiCheckedOn']
    scores_date = dates['benchmarksCheckedOn']
    modified = max(releases, observed['observedOn'], api_date, scores_date)
    head, rest = page.split(start)
    head, count = re.subn(r'"dateModified":"[0-9]{4}-[0-9]{2}-[0-9]{2}"',
                          f'"dateModified":"{modified}"', head)
    if count != 1:
        raise ValueError('missing or ambiguous Radar modification date')
    header = f'''      <div class="radar-stamp">
        <span>CLI releases · <time datetime="{releases}">{releases}</time> UTC</span>
        <span>API terms · <time datetime="{api_date}">{api_date}</time> UTC</span>
        <span>External scores · <time datetime="{scores_date}">{scores_date}</time> UTC</span>
        <span>Models &amp; guidance · <time datetime="{date}">{date}</time> UTC</span>
        <a rel="noreferrer" href="https://t.me/AgentsCollabRadar">Subscribe on Telegram ↗</a>
        <a href="latest.json">View JSON ↗</a>
      </div>
      <p class="radar-limit">{escape(data['scope'])}</p>
      {observations(observed, data)}'''
    advice = guidance(data)
    facts = model_facts(data)
    body = '\n'.join(entry(key, data['agents'][key], advice[key], facts) for key in CHANNELS)
    return head + start + '\n' + header + '\n' + body + '\n      ' + end + rest.split(end)[1]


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
        raise SystemExit('Radar is out of sync. Review latest.json, freehand.json and models.json, then run scripts/radar.py --write.')
