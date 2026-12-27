"""Release-only checks for the Pages workflow. Run from the checkout root."""

import hashlib
import json
import os
import re
import subprocess
import sys
import tempfile
from html.parser import HTMLParser
from pathlib import Path

ZIP = 'agents-collab-skill.zip'
DOWNLOADS = 'https://agents-collab.com/downloads/'
RELEASES = 'https://github.com/jaredchu/agents-collab/releases/download/'


class ReleaseLinks(HTMLParser):
    def __init__(self):
        super().__init__()
        self.tags = set()

    def handle_starttag(self, tag, attrs):
        href = dict(attrs).get('href') or ''
        if tag == 'a' and href.startswith(RELEASES) and href.endswith('/' + ZIP):
            version = href[len(RELEASES):-(len(ZIP) + 1)]
            if not re.fullmatch(r'v[0-9]+\.[0-9]+\.[0-9]+(?:-[A-Za-z0-9.-]+)?', version):
                raise ValueError('Unexpected release ZIP tag')
            self.tags.add(version)


def release_tag(page):
    links = ReleaseLinks()
    links.feed(page)
    links.close()
    if len(links.tags) != 1:
        raise ValueError('Expected one distinct release ZIP tag on the homepage')
    return links.tags.pop()


def request(url, *options, headers=None):
    # Disable curlrc. Redirects are allowed only for the public GitHub asset.
    with tempfile.TemporaryDirectory() as tmp:
        body = Path(tmp) / 'body'
        command = ['curl', '-q', '--silent', '--show-error', '--proto', '=https',
                   '--max-time', '45', '--max-filesize', '10485760', '--output', str(body),
                   '--write-out', '%{http_code}', *options, url]
        result = subprocess.run(command, input=headers, stdout=subprocess.PIPE, check=True)
        if result.stdout != b'200':
            raise ValueError(f'Expected HTTP 200, got {result.stdout!r}')
        return body.read_bytes()


def prepare(before):
    tag = release_tag(Path('dist/index.html').read_text(encoding='utf-8'))
    if before is not None:
        if not re.fullmatch('[0-9a-f]{40}', before):
            raise ValueError('Missing or invalid push base')
        previous = subprocess.check_output(['git', 'show', before + ':website/index.html'])
        if release_tag(previous.decode('utf-8')) == tag:
            return
    asset = request(f'{RELEASES}{tag}/{ZIP}', '--location', '--proto-redir', '=https')
    expected = hashlib.sha256(asset).hexdigest()
    if not asset or asset != (Path('dist/downloads') / ZIP).read_bytes():
        raise ValueError('Checked ZIP differs from the published GitHub release')
    print(f'{tag} release ZIP SHA-256: {expected}')
    with open(os.environ['GITHUB_OUTPUT'], 'a', encoding='utf-8') as output:
        print(f'sha256={expected}', file=output)


def purge_and_verify(expected):
    zone = os.environ.pop('CLOUDFLARE_ZONE_ID')
    token = os.environ.pop('CLOUDFLARE_PURGE_TOKEN')
    if not re.fullmatch('[0-9a-f]{64}', expected):
        raise ValueError('Invalid release digest')
    if not re.fullmatch('[0-9a-f]{32}', zone) or not re.fullmatch(r'[!-~]+', token):
        raise ValueError('Missing or invalid Cloudflare purge configuration')
    payload = {'files': [DOWNLOADS + ZIP, DOWNLOADS + 'SHA256SUMS']}
    response = request(f'https://api.cloudflare.com/client/v4/zones/{zone}/purge_cache',
                       '--header', '@-', '--header', 'Content-Type: application/json',
                       '--data', json.dumps(payload),
                       headers=f'Authorization: Bearer {token}\n'.encode('ascii'))
    if json.loads(response).get('success') is not True:
        raise ValueError('Cloudflare did not confirm the targeted purge')
    print('Cloudflare confirmed the two-file purge')
    observed = hashlib.sha256(request(DOWNLOADS + ZIP)).hexdigest()
    print(f'Stable ZIP HTTP 200, SHA-256: {observed}')
    if observed != expected:
        raise ValueError('Stable ZIP differs from the GitHub release')


if __name__ == '__main__':
    if sys.argv[1:] == ['prepare']:
        prepare(os.environ['BEFORE'] if os.environ['GITHUB_EVENT_NAME'] == 'push' else None)
    elif sys.argv[1:] == ['verify']:
        purge_and_verify(os.environ['RELEASE_SHA256'])
    else:
        sys.exit('Expected prepare or verify')
