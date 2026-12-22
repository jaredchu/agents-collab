"""Compare official release targets with Radar. No repository writes or installs."""
import argparse
from http.client import HTTPException
import json
import sys
from urllib.request import urlopen

from radar import CHANNELS, load, unique, version

INVALID = (ValueError, OSError, KeyError, TypeError, AttributeError, RecursionError)


def fetch(url):
    with urlopen(url, timeout=12) as response:
        body = response.read(2_000_001)
        if len(body) > 2_000_000 or response.geturl() != url:
            raise ValueError('unexpected size or redirect')
        return body.decode('utf-8').strip()


def metadata(raw):
    return json.loads(raw, object_pairs_hook=unique)


def github(repo, prefix):
    info = metadata(fetch(f'https://api.github.com/repos/{repo}/releases/latest'))
    tag = info['tag_name']
    if info['draft'] is not False or info['prerelease'] is not False or not tag.startswith(prefix):
        raise ValueError('unexpected release tag or track')
    return version(tag[len(prefix):])


def target(agent, channel, grok):
    url = CHANNELS[agent][channel]
    if agent == 'grok':
        if grok is None or grok['channel'] != 'stable' or grok['error'] is not None:
            raise ValueError('missing or unsuccessful stable check')
        return version(grok['latestVersion'])
    if agent == 'freehand':
        info = metadata(fetch('https://pypi.org/pypi/freehand-ai/json'))['info']
        if info['name'] != 'freehand-ai' or info['yanked'] is not False:
            raise ValueError('unexpected package or yanked release')
        return version(info['version'])
    if agent == 'agy':
        return version(metadata(fetch(url))['version'])
    if agent == 'codex':
        info = metadata(fetch(url))
        if info['name'] != '@openai/codex':
            raise ValueError('unexpected package')
        values = {version(info['version']), github('openai/codex', 'rust-v')}
    elif channel == 'Latest':
        values = {version(fetch(url)), github('anthropics/claude-code', 'v')}
    else:
        return version(fetch(url))
    if len(values) != 1:
        raise ValueError('sources disagree')
    return values.pop()


def compare(data, grok):
    status = 0
    for agent, channels in CHANNELS.items():
        for channel in channels:
            previous = data['agents'][agent]['releases'][channel]['version']
            try:
                current = target(agent, channel, grok)
            except INVALID + (HTTPException,) as error:
                # Do not echo response bodies, local paths or account information.
                print(f'{agent} / {channel}: unverified ({type(error).__name__})')
                status = 2
                continue
            if current != previous:
                print(f'{agent} / {channel}: review {previous} -> {current}')
                status = max(status, 1)
            else:
                print(f'{agent} / {channel}: matches {current}')
    return status


def main(argv=None):
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--grok-stdin', action='store_true', help='read grok update --check --json from stdin')
    args = parser.parse_args(argv)
    try:
        snapshot = load()
    except INVALID:
        print('Cannot verify the local Radar snapshot.', file=sys.stderr)
        return 2
    grok = None
    if args.grok_stdin:
        try:
            raw = sys.stdin.buffer.read(65537)
            if len(raw) <= 65536:
                grok = metadata(raw)
        except INVALID:
            pass  # Report an unverified Grok channel, still check the public sources.
    return compare(snapshot, grok)


if __name__ == '__main__':
    raise SystemExit(main())
