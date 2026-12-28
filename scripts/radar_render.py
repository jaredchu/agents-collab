"""Render one fixed public page in a fresh Chrome process. No account or delivery code."""
from importlib.metadata import version
from pathlib import Path
import subprocess
import sys
import tempfile
from urllib.parse import urldefrag, urljoin


PRICING = 'https://cloud.google.com/vertex-ai/generative-ai/pricing'
# Keep the cited URL as provenance; accept only the reviewed final document.
REDIRECTS = {
    PRICING: 'https://cloud.google.com/model-garden/pricing',
    'https://x.ai/news/grok-4-7#model-improvements': 'https://spacexsi.com/news/grok-4-7#model-improvements',
    **{'https://docs.cloud.google.com/gemini-enterprise-agent-platform/models/gemini/' + slug:
       'https://docs.cloud.google.com/gemini/platform/models/gemini/' + slug
       for slug in ('4-neon', '4-carbon', '4-hydrogen', 'helium')},
}


def render(url):
    # The operator supplies only constants from URLS and REPORTS, never page links.
    root = Path(__file__).resolve().parent
    python = root / '.local/renderer/bin/python'
    with tempfile.TemporaryDirectory(dir=root) as tmp:
        env = dict(HOME=tmp, TMPDIR=tmp, PATH='/usr/bin:/bin', LANG='en_US.UTF-8')
        result = subprocess.run([python, '-IB', root / 'radar_render.py', url], env=env,
                                stdin=subprocess.DEVNULL, capture_output=True, check=True,
                                timeout=65, encoding='utf-8')
        if not result.stdout.strip():
            raise ValueError('empty provider page')
        return result.stdout


def standard_panel(doc):
    heading, = [h for h in doc.select('h2') if h.get_text(strip=True) == 'Gemini 4']
    group = next(parent for parent in heading.parents if parent.select_one('[role=tab]'))
    tabs = group.select('[role=tab]')
    panels = group.select('[role=tabpanel]')
    active, *others = panels
    if (len(group.select('h2')) != 1
            or [t.get_text(strip=True) for t in tabs] != ['Standard Model', 'Priority', 'Batch / Deferred']
            or len(panels) != 3 or len({t['id'] for t in tabs}) != 3
            or [p['aria-labelledby'] for p in panels] != [t['id'] for t in tabs]
            or [t['aria-selected'] for t in tabs] != ['true', 'false', 'false']
            or [p['data-tab-panel-active'] for p in panels] != ['true', 'false', 'false']):
        raise ValueError('ambiguous pricing tier')
    for panel in others:
        panel.decompose()
    table, = group.select('table')
    if table.find_parent(role='tabpanel') is not active:
        raise ValueError('unbound pricing table')
    return group


def markdown(html, url):
    from bs4 import BeautifulSoup
    from markdownify import MarkdownConverter
    doc = BeautifulSoup(html, 'html.parser')
    for link in doc.select('a[href]'):
        link['href'] = urljoin(url, link['href'])
    if url == 'https://platform.claude.com/docs/en/models/overview':
        # Markdown loses icon-only access labels. Keep visible notices too.
        for badge in doc.select('td a[href*="/models/mythos-"] + button[aria-label]'):
            for icon in badge.select('[aria-hidden=true][data-cds=Icon]'):
                icon.decompose()
            badge.insert_before(' ' + badge['aria-label'])
    if url == REDIRECTS[PRICING]:
        doc = standard_panel(doc)
    if url.startswith('https://www.anthropic.com/claude/'):
        # Responsive headings duplicate the next data row's label, not its values.
        for row in doc.select('tr[aria-hidden=true]'):
            first, *empty = row.find_all(['th', 'td'], recursive=False)
            following = row.find_next_sibling('tr')
            if (first.name != 'th' or not empty or any(cell.get_text(strip=True) for cell in empty)
                    or not following or not following.th
                    or first.get_text(strip=True) != following.th.get_text(strip=True)):
                raise ValueError('unexpected benchmark label')
            row.decompose()
    text = MarkdownConverter(heading_style='ATX', strip=['img']).convert_soup(doc)
    return '\n'.join(line.rstrip() for line in text.splitlines() if line.strip())


def verify(response, target, current):
    if (not response or response.status != 200 or response.url != urldefrag(target).url
            or current != target
            or response.headers.get('content-type', '').split(';')[0].strip().lower() != 'text/html'):
        raise ValueError('unverified provider response')


def check_versions():
    requirements = Path(__file__).with_name('radar-requirements.txt')
    for line in requirements.read_text(encoding='utf-8').splitlines():
        name, expected = line.split('==')
        if version(name) != expected:
            raise ValueError('renderer package version mismatch')


def collect(url):
    check_versions()
    from playwright.sync_api import sync_playwright
    target = REDIRECTS.get(url, url)
    with sync_playwright() as pw:
        browser = pw.chromium.launch(channel='chrome', headless=True, chromium_sandbox=True)
        try:
            page = browser.new_page(accept_downloads=False, service_workers='block', locale='en-US')
            page.route('**/*', lambda route: route.abort() if route.request.resource_type in
                       {'image', 'media', 'font'} else route.continue_())
            response = page.goto(url, wait_until='load', timeout=35000)
            verify(response, target, page.url)
            html = page.evaluate('''() => {
                const root = document.body.cloneNode(true);
                for (const el of root.querySelectorAll('script,style,noscript,svg,template,iframe,nav,footer'))
                    el.remove();
                return root.innerHTML;
            }''')
            if page.url != target or len(html) > 5000000:
                raise ValueError('unexpected provider document')
            return markdown(html, target)
        finally:
            browser.close()


if __name__ == '__main__':
    print(collect(sys.argv[1]))
