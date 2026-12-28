"""Parse narrowly supported catalog entries and standard API terms. No network at import."""
import concurrent.futures
from decimal import Decimal
import json
import re
import subprocess

import radar
from radar_render import render

GPT = ('gpt-6.3-astra', 'gpt-6.2-sol', 'gpt-6.1-terra', 'gpt-6-luna')
CLAUDE = ('claude-opus-5-6', 'claude-sonnet-5-6', 'claude-haiku-5-5', 'claude-fable-5-2',
          'claude-opus-5-5-high', 'claude-sonnet-5-5-high')
GEMINI = ('gemini-4-neon-high', 'gemini-4-carbon-high', 'gemini-helium-high', 'gemini-4-hydrogen-high')
URLS = {
    **{mid: 'https://developers.openai.com/api/docs/models/' + mid for mid in GPT},
    **{mid: 'https://docs.cloud.google.com/gemini-enterprise-agent-platform/models/gemini/' + mid[7:-5]
       for mid in GEMINI},
    'vertex': 'https://cloud.google.com/vertex-ai/generative-ai/pricing',
    'claude': 'https://platform.claude.com/docs/en/models/overview',
    'claude-config': radar.CATALOGS['claude'],
    'haiku': 'https://www.anthropic.com/claude/haiku',
    'grok-4.7': 'https://docs.grok.com/developers/models/grok-4.7',
}
RATE = r'(\$(?:0|[1-9][0-9]{0,2})(?:\.[0-9]{1,6})?)'
TOKENS = r'([1-9][0-9]{0,2}(?:,[0-9]{3}){1,2})'


def require(ok):
    if not ok:
        raise ValueError('ambiguous or incomplete Radar source')


def one(pattern, text):
    match, = re.finditer(pattern, text, re.M)
    return match.groups()


def gpt(mid, text):
    one('^`' + re.escape(mid) + '`$', text)
    inputs, = one(r'^(Text, Image(?:, Audio)?)\nOutput$', text)
    context, = one('^' + TOKENS + ' context window$', text)
    output, = one('^' + TOKENS + ' max output tokens$', text)
    require(int(output.replace(',', '')) <= int(context.replace(',', '')))
    a, _, _, b = one(r'^Text tokens\nPer 1M tokens\nInput\n' + RATE + r'\nCached input\n' + RATE +
                     r'\nCache writes\n' + RATE + r'\nOutput\n' + RATE + '$', text)
    return context, output, inputs, a + ' / ' + b


def claude(mid, pages):
    text = pages['claude']
    require('All current models support text and image input, text output' in text)
    require('| Name | Context window | Max output | Input | Output |' in text)
    slug = mid[7:].removesuffix('-high')
    name, major, minor = slug.split('-')
    label = f'[Claude {name.title()} {major}.{minor}](https://platform.claude.com/docs/en/models/{slug}/overview)'
    tier = 'From ' if name == 'haiku' else ''
    ctx, out, a, b = one(r'^\| ' + re.escape(label) + r' \| ([1-9]\d?[MK]) tokens \| ([1-9]\d{0,2}K) tokens \| '
                         + tier + RATE + r' / MTok \| ' + tier + RATE + r' / MTok \|$', text)
    price = a + ' / ' + b
    if tier:
        clause = ' per million input tokens and ' + RATE + r' per million output tokens\.'
        x, y, u, v = one(r'Pricing for Haiku 5\.5 on the Claude Platform depends on prompt length\. '
                         'For prompts up to 100K tokens, it is ' + RATE + clause +
                         ' For prompts over 100K tokens, it is ' + RATE + clause, pages['haiku'])
        require((x, y) == (a, b))
        price = f'up to 100K prompt tokens: {price}. Above 100K: {u} / {v}'
    return ctx, out, 'Text, Image', price


def gemini(mid, pages):
    text = pages[mid]
    base = mid[:-5]
    one(r'^\| Model ID \| `' + base + r'` \| \|\n\| Modalities \| [^\n]+Text +Input and output +photo +Image +Input only +mic +Audio +Input only +videocam +Video +Input only \| \|$', text)
    ctx, = one(r'^\| Token limits \| Context window \| ' + TOKENS + r' \|\n\| Maximum output tokens \| \1 \|$', text)
    title = base.replace('-', ' ').title()
    output = '65,536 per segment'
    if title == 'Gemini 4 Carbon':
        title += '  (Starting December 1, 2026),  Gemini 4 Carbon Cyber Permissive'
        require('65,536 output tokens when streaming (or 32,768 tokens when non-streaming)' in ' '.join(text.split()))
        output = '65,536 streaming or 32,768 non-streaming per segment'
    else:
        require(re.search(r'(?:single foreground segment generates up to 65,536 output tokens|65,536-token single-segment limit)',
                          ' '.join(text.lower().split())) and '32,768 tokens when non-streaming' not in text)
    table = pages['vertex'].split('## Gemini 4\nStandard ModelPriorityBatch / Deferred\n')
    require(len(table) == 2)
    rows = table[1].split('\n## ', 1)[0]
    require('| Model | Type | Region | Price (/1M tokens) |' in rows)
    a, b = one(r'^\| ' + re.escape(title) + r' \| Input \(text, image, video, audio\) \| Global \| ' + RATE +
               r' \| [^\n]*\n\|  \|  \| Non-global \| [^\n]*\n\|  \| Text output \(response and reasoning\) \| Global \| ' + RATE + r' \| N/A \| N/A \|$', rows)
    return ctx + ' shared', output, 'Text, Image, Audio, Video', a + ' / ' + b


def grok(text):
    one(r'^# Grok 4\.7\ngrok-4\.7$', text)
    ctx, a, b = one(r'^Modalities\n:   Text, Image → Text\nContext window\n:   ' + TOKENS +
                    r' tokens\nInput\n:   ' + RATE + r' / 1M tokens\nOutput\n:   ' + RATE + r' / 1M tokens$', text)
    for label, rate in [('Input', a), ('Output', b)]:
        one(r'^\| ' + label + r' tokens \| ' + re.escape(rate) + r' / 1M tokens \|$', text)
    return ctx, None, 'Text, Image', a + ' / ' + b


def api_values(mid, pages):
    if mid in GPT:
        return gpt(mid, pages[mid])
    if mid in CLAUDE:
        return claude(mid, pages)
    if mid in GEMINI:
        return gemini(mid, pages)
    require(mid == 'grok-4.7')
    return grok(pages[mid])


def change_api(mid, old, pages):
    expected = {'source': URLS['claude' if mid in CLAUDE else mid]}
    if mid in GEMINI or mid == 'claude-haiku-5-5':
        expected['priceSource'] = URLS['vertex' if mid in GEMINI else 'haiku']
    require({k: old[k] for k in old if k in ('source', 'priceSource')} == expected)
    fields = ('context', 'output', 'inputs', 'price')
    new = dict(zip(fields, api_values(mid, pages)), **expected)
    # A new tier, unit, modality or dramatic numeric change needs a human.
    for k in fields:
        before, after = old[k], new[k]
        if before == after:
            continue
        require(k != 'inputs' and before and after)
        pattern = r'\$\d+(?:\.\d+)?' if k == 'price' else r'[0-9,]+'
        require(re.sub(pattern, '#', before) == re.sub(pattern, '#', after))
        equivalent = True
        for prev, value in zip(re.findall(pattern, before), re.findall(pattern, after)):
            def number(n):
                return Decimal(n.strip('$').replace(',', ''))
            require(0 < number(prev) / 2 <= number(value) <= number(prev) * 2)
            equivalent = equivalent and number(prev) == number(value)
        if equivalent:
            new[k] = before
    return new


# Reviewed Dec 28, 2026. Only these model-index rows, not the family in general.
# A review is a source change, never an automatic acknowledgement on first sight.
REVIEWED_MYTHOS = [
    f'| [Claude Mythos {version}](https://platform.claude.com/docs/en/models/mythos-{version.replace(".", "-")}/overview)'
    f' Claude Mythos {version} (Verification required) | 1M tokens | 128K tokens | ${price} / MTok | ${output} / MTok |'
    for version, price, output in [('5', 10, 50), ('5.1', 10, 50), ('5.2', 8, 40)]
]


def mythos_unchanged(pages):
    config = pages.get('claude-config', '').strip().lower()
    # Ignore the standalone API enum, not prose. Keep duplicates for comparison.
    mentions = [line.strip() for line in pages['claude'].splitlines()
                if 'mythos' in line.lower() and line.strip() != '"mythos"']
    return bool(config) and 'mythos' not in config and sorted(mentions) == sorted(REVIEWED_MYTHOS)


def candidates(pages):
    """Return local review hints from public pages, never CLI aliases or availability claims."""
    links = re.findall(r'/models/([a-z]{2,24})-[0-9]+(?:-[0-9]+)?/overview', pages['claude'])
    known = {mid.split('-')[1] for mid in CLAUDE}
    hints = {'claude-' + family for family in set(links) - known}
    if mythos_unchanged(pages):
        hints.discard('claude-mythos')
    elif 'claude-config' in pages:
        # A removal or a changed URL format can also eliminate every link.
        hints.add('claude-mythos')
    for mid in GPT:
        hints.update(re.findall(r'/api/docs/models/(gpt-[0-9]{1,2}(?:\.[0-9]{1,2})?-[a-z]{2,24})(?=[/\s)#?])', pages[mid]))
    def order(mid):
        version = re.match(r'gpt-([0-9]+)(?:\.([0-9]+))?', mid)
        return (-int(version[1]), -int(version[2] or 0), mid) if version else (0, 0, mid)
    return sorted(hints - set(GPT), key=order)


def discover(pages, run):
    config = pages['claude-config']
    names = one(r'^\| Anthropic API \| Opus ([0-9]+(?:\.[0-9]+)?) \| Sonnet ([0-9]+(?:\.[0-9]+)?) \| Haiku ([0-9]+(?:\.[0-9]+)?) \|$', config)
    fable, = one(r'^Fable ([0-9]+(?:\.[0-9]+)?) requires Claude Code v', config)
    docs = [f'claude-{k}-{v.replace(".", "-")}' for k, v in zip(('opus', 'sonnet', 'haiku', 'fable'), (*names, fable))]
    require(all('/models/' + mid[7:] + '/overview' in pages['claude'] for mid in docs))
    rows = {'claude': {'ids': sorted(docs)}}
    for key in ('freehand', 'codex', 'agy', 'grok'):
        v, = one(r'^(?:freehand |codex-cli |grok )?([0-9]+\.[0-9]+\.[0-9]+)(?: \([a-f0-9]+\) \[stable\])?$', run(key, '--version').strip())
        text = run(*radar.CATALOGS[key].split(), *(['--provider', 'openai-responses'] if key == 'freehand' else []))
        if key == 'codex':
            ids = [m['slug'] for m in json.loads(text)['models'] if m['visibility'] == 'list']
        elif key == 'grok':
            ids = re.findall(r'^\s*[*-] (grok-\S+)', text, re.M)
        else:
            ids = [line.split()[0] for line in text.splitlines() if line.strip()]
        rows[key] = {'version': v, 'ids': sorted(x[1] for x in radar.newest(ids, key).values())}
    require(rows['freehand']['ids'] == rows['codex']['ids'])
    return {k: rows[k] for k in radar.CHANNELS}


def run(*args):
    return subprocess.run(args, capture_output=True, timeout=65, check=True, text=True).stdout


def collect():
    def get(key):
        return render(URLS[key])
    with concurrent.futures.ThreadPoolExecutor(3) as pool:
        return dict(zip(URLS, pool.map(get, URLS)))
