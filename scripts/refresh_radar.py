"""Refresh release targets only. Run in a disposable checkout; never deploy from here."""
import copy
import datetime as dt
import json
import re

import check_radar_versions as check
import radar

GROK_MIRROR = 'https://storage.googleapis.com/grok-build-public-artifacts/cli/stable'


def releases():
    # The Grok Build installer uses /cli/stable, not the separate unified CLI feed.
    grok = radar.version(check.fetch(radar.CHANNELS['grok']['Stable']))
    if grok != radar.version(check.fetch(GROK_MIRROR)):
        raise ValueError('Grok Build stable sources disagree')
    result = {'grok': {'Stable': grok}}
    for agent, channels in radar.CHANNELS.items():
        if agent != 'grok':
            result[agent] = {name: check.target(agent, name, None) for name in channels}
    return result


def parts(value):
    if not re.fullmatch(r'(?:0|[1-9][0-9]{0,8})(?:\.(?:0|[1-9][0-9]{0,8})){2}', value):
        raise ValueError('expected a canonical production version')
    return tuple(map(int, value.split('.')))


def updated(current, targets, today):
    radar.validate(current)
    radar.fields(targets, radar.CHANNELS)
    data = copy.deepcopy(current)
    for agent, channels in radar.CHANNELS.items():
        radar.fields(targets[agent], channels)
        for channel in channels:
            release = data['agents'][agent]['releases'][channel]
            old = parts(release['version'])
            new = parts(targets[agent][channel])
            if new < old or new[0] != old[0]:
                raise ValueError(f'{agent} {channel}: rollback or major change needs review')
            release['version'] = targets[agent][channel]
    if parts(targets['claude']['Stable']) > parts(targets['claude']['Latest']):
        raise ValueError('Claude Stable ahead of Latest')
    if data != current:
        data['releasesCheckedOn'] = today
    radar.validate(data)  # A future release-bound probe must not move with a version.
    return data


def main():
    current = radar.load()
    page = radar.RADAR / 'index.html'
    original = page.read_text(encoding='utf-8')
    if radar.render(original, current) != original:
        raise ValueError('review existing page drift before refreshing')
    targets = releases()
    data = updated(current, targets, dt.datetime.now(dt.timezone.utc).date().isoformat())
    if data == current:
        print('All six release channels unchanged.')
        return
    rendered = radar.render(original, data)
    (radar.RADAR / 'latest.json').write_text(
        json.dumps(data, ensure_ascii=False, indent=2) + '\n', encoding='utf-8')
    page.write_text(rendered, encoding='utf-8')


if __name__ == '__main__':
    main()
