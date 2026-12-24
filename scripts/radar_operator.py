"""Pinned local Radar operator. Public sources in; strictly scoped data commit and verified digest out."""
import argparse
import base64
import datetime as dt
import fcntl
import json
import os
from pathlib import Path
import re
import subprocess
import tempfile
import time

import radar
import radar_benchmarks as benchmarks
import radar_delivery as delivery
import radar_sources as sources
from radar_sources import require

REPO = 'jaredchu/agents-collab'
FILES = ('index.html', 'latest.json', 'catalog.json', 'models.json', 'freehand.json', 'fit.css')
EDITABLE = {'index.html', 'catalog.json', 'models.json'}
ROOT = Path(__file__).resolve().parent


def gh(route, payload=None):
    args = ['gh', 'api', '--hostname', 'github.com', route]
    body = None
    if payload:
        args.extend(['--input', '-'])
        body = json.dumps(payload).encode()
    out = subprocess.run(args, input=body, capture_output=True, check=True, timeout=35)
    return json.loads(out.stdout)


def repo(route):
    return gh(f'repos/{REPO}/' + route)


def head():
    sha = repo('git/ref/heads/main')['object']['sha']
    require(re.fullmatch('[a-f0-9]{40}', sha))
    return sha


def checked_job(job):
    steps = {s['name']: s['conclusion'] for s in job['steps']}
    return (job['name'] == 'check-and-deploy' and job['conclusion'] == 'success' and
            all(steps.get(s) == 'success' for s in ('Deploy checked build to Cloudflare Pages',
                                                   'Verify live files match checked build')))


def deployed(sha):
    runs = repo(f'actions/workflows/deploy-site.yml/runs?branch=main&head_sha={sha}&per_page=10')
    for run in runs['workflow_runs']:
        if (run['head_sha'] == sha and run['head_branch'] == 'main' and run['event'] in ('push', 'workflow_dispatch')
                and run['path'] == '.github/workflows/deploy-site.yml' and run['conclusion'] == 'success'):
            jobs = repo(f"actions/runs/{int(run['id'])}/jobs")['jobs']
            if any(checked_job(job) for job in jobs):
                return True
    return False


def live(sha, files):
    for name, content in files.items():
        url = delivery.LINK + ('' if name == 'index.html' else name)
        # Use curl for the public edge's normal user agent. No redirects or token.
        data = subprocess.run(['/usr/bin/curl', '-qfsS', '--max-time', '20', '-H', 'Cache-Control: no-cache',
                               '-w', '%{http_code}', url], check=True, capture_output=True).stdout
        require(data == content + b'200')
    require(head() == sha)


def snapshot(sha):
    # Never clone, import or execute remote code. Require the reviewed operator version.
    tree = repo(f'git/trees/{sha}?recursive=1')
    require(not tree['truncated'])
    index = {x['path']: x for x in tree['tree']}

    def read(path):
        item = index[path]
        require(item['mode'] == '100644' and item['size'] < 500000)
        return base64.b64decode(repo('git/blobs/' + item['sha'])['content'])

    for name in ('radar.py', 'radar_delivery.py', 'radar_sources.py', 'radar_benchmarks.py', 'radar_operator.py',
                 'radar_render.py', 'radar-requirements.txt'):
        require((ROOT / name).read_bytes() == read('scripts/' + name))
    return {name: read('website/radar/' + name) for name in FILES}


def publish(sha, before, after):
    require(set(before) == set(after) == set(FILES))
    changes = {k for k in FILES if after[k] != before[k]}
    require(changes <= EDITABLE and 'index.html' in changes and len(changes) > 1)
    # Server-side expected head: concurrent changes must be reverified, never rebased.
    payload = {'branch': {'repositoryNameWithOwner': REPO, 'branchName': 'main'},
               'message': {'headline': 'Refresh verified Radar observations, API terms and external scores'},
               'expectedHeadOid': sha,
               'fileChanges': {'additions': [{'path': 'website/radar/' + k,
                                               'contents': base64.b64encode(after[k]).decode()}
                                              for k in sorted(changes)]}}
    result = gh('graphql', {'query': '''mutation($input:CreateCommitOnBranchInput!){
      createCommitOnBranch(input:$input){commit{oid}}}''', 'variables': {'input': payload}})
    new = result['data']['createCommitOnBranch']['commit']['oid']
    require(new == head())
    return new


def prepare(files, pages, rows, today, reports=None):
    for name, content in files.items():
        (radar.RADAR / name).write_bytes(content)
    data = radar.load()
    page = files['index.html'].decode()
    require(radar.render(page, data) == page)
    cat = radar.catalog(data)
    facts = json.loads(files['models.json'], object_pairs_hook=radar.unique)
    radar.validate_rows(rows, cat['agents'])
    if rows != cat['agents']:
        cat.update(agents=rows, observedOn=today)
    expected = set(sources.GPT + sources.CLAUDE + sources.GEMINI + ('grok-4.7',))
    require({mid for mid, row in facts['models'].items() if row['api']} == expected)
    changed = False
    for mid, item in facts['models'].items():
        if item['api'] is not None:
            new = sources.change_api(mid, item['api'], pages)
            if item['api'] != new:
                changed = True
                item['api'] = new
    if changed:
        facts['apiCheckedOn'] = today
    if reports is not None:
        benchmarks.refresh(facts, reports, today)
    out = dict(files)
    for name, obj in [('catalog.json', cat), ('models.json', facts)]:
        if obj != json.loads(files[name]):
            out[name] = (json.dumps(obj, indent=2, ensure_ascii=False) + '\n').encode()
            (radar.RADAR / name).write_bytes(out[name])
    out['index.html'] = radar.render(page, data).encode()
    require(radar.render(out['index.html'].decode(), data).encode() == out['index.html'])
    return out, delivery.summary(data, cat, facts['models'])


def operate(state, credentials, apply):
    sha = head()
    require(deployed(sha))
    files = snapshot(sha)
    live(sha, files)
    def notify(revision, confirmed, values):
        result = delivery.deliver(state / 'delivery.sqlite3', revision, values,
                                  lambda: delivery.channel(credentials, state / 'channel.pin'),
                                  lambda: live(revision, confirmed))
        print('Verified', revision, result, flush=True)

    with tempfile.TemporaryDirectory(dir=state) as work:
        radar.RADAR = Path(work)
        for name, content in files.items():
            (radar.RADAR / name).write_bytes(content)
        data = radar.load()
        page = files['index.html'].decode()
        require(radar.render(page, data) == page)
        published = delivery.summary(data, radar.catalog(data), radar.model_facts(data))
        try:
            pages = sources.collect()
            hints = sources.candidates(pages)
            print('Public documentation candidates for review only:', hints[:30],
                  'total:', len(hints), 'omitted:', max(0, len(hints) - 30), flush=True)
            rows = sources.discover(pages, sources.run)
            today = dt.datetime.now(dt.timezone.utc).date().isoformat()
            out, summary = prepare(files, pages, rows, today)
        except Exception:
            # The prior deployed data, never a partial collection. Still fail the slot.
            if apply:
                notify(sha, files, published)
            raise
        # A benchmark hold must not block a separately verified release or price update.
        try:
            reports = benchmarks.collect()
            out, summary = prepare(files, pages, rows, today, reports)
            held = False
        except Exception:
            held = True
            print('Benchmark refresh held; inspect report bindings and methods.', flush=True)
    if not apply:
        require(not held)
        print('Verified snapshot; changed files:', sorted(k for k in out if out[k] != files[k]))
        return
    if out != files:
        sha = publish(sha, files, out)
        for _ in range(30):
            time.sleep(15)
            require(head() == sha)
            if deployed(sha):
                break
        else:
            raise RuntimeError('deployment not confirmed')
        require(snapshot(sha) == out)
    live(sha, out)
    notify(sha, out, summary)
    require(not held)


if __name__ == '__main__':
    os.umask(0o077)
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('state', type=Path)
    parser.add_argument('--apply', type=Path, metavar='PRIVATE_SETTINGS')
    args = parser.parse_args()
    try:
        state = args.state.resolve(strict=True)
        require(state.stat().st_uid == os.getuid() and not state.stat().st_mode & 0o077)
        with (state / 'operator.lock').open('a') as lock:
            fcntl.flock(lock, fcntl.LOCK_EX | fcntl.LOCK_NB)
            operate(state, args.apply, bool(args.apply))
    except Exception as exc:
        # Never echo external text, request URLs with credentials or raw command output.
        raise SystemExit('Radar hold: ' + type(exc).__name__ + '; inspect evidence before retrying.') from None
