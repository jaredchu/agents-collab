"""Checks for public repository content, the website sources and the build script.

Run from the repository root:

    python3 -m unittest discover -s tests -v

Privacy guards use generic patterns plus optional maintainer-supplied terms.
To add private identifiers without committing them, point the environment
variable AGENTS_COLLAB_PRIVATE_TERMS_FILE at a UTF-8 file outside this
repository containing one literal term per line (blank lines and lines starting
with '#' are ignored). Matches are reported by file and line, never by term.

Temporary files use the system temporary area (TMPDIR is honoured).
No network, credentials or model calls. Python 3.9+, standard library only.
"""

import hashlib
import html
import importlib.util
import json
import os
import re
import shutil
import subprocess
import sys
import tempfile
import unittest
import zipfile
from pathlib import Path

REPO = Path(__file__).resolve().parent.parent
PACKAGE = REPO / "skills" / "agents-collab"
WEBSITE = REPO / "website"
TRIO = REPO / "evals" / "trio-review" / "2026-12-20"
OPUS_REVIEW = REPO / "evals" / "opus-56-review" / "2026-12-22"
STREAM = REPO / "evals" / "grok-stream-timing" / "2026-12-20"
DOC_EXAMPLE = REPO / "docs" / "examples" / "writer-review.profile.example.json"
PAGES = ("index.html", "guide/index.html", "research/index.html",
         "radar/index.html", "experiments/index.html", "story/index.html")
INSTALL_PAGES = ("index.html", "guide/index.html")
PREVIEW = "v0.2.0-preview.18"
PREVIEW_ZIP_SHA256 = "b060c104fb189716c478aa42864a49a4958dad3cc1b5094b910f8673226b3b60"
PREVIEW_CLI = "agents-collab-0.1.12-darwin-arm64.tar.gz"
PREVIEW_CLI_SHA256 = "c918963661cf89a235ddcc7540bbeab86e804610dcdc7f2c41dfbfed3d613652"
INSTALL_WRAPPER = re.compile(
    rb'<code id="install-command"><!--email_off-->(npx skills add [^<\r\n]+)'
    rb'<!--/email_off--></code>'
)
REPO_URL = "https://github.com/jaredchu/agents-collab"
LICENSE_URL = REPO_URL + "/blob/main/LICENSE"
PACKAGE_FILE_COUNT = 26
TEXT_SUFFIXES = {".csv", ".md", ".json", ".yaml", ".yml", ".py", ".html", ".css", ".js", ".txt"}

_previous_flag = sys.dont_write_bytecode
sys.dont_write_bytecode = True
try:
    def _load(name, path):
        spec = importlib.util.spec_from_file_location(name, path)
        module = importlib.util.module_from_spec(spec)
        spec.loader.exec_module(module)
        return module

    vp = _load("validate_profile", PACKAGE / "scripts" / "validate_profile.py")
    build = _load("build_website", REPO / "scripts" / "build_website.py")
finally:
    sys.dont_write_bytecode = _previous_flag


# --- privacy guards ------------------------------------------------------------

# Generic signs of private material: absolute home/volume paths, e-mail
# addresses and credential-shaped tokens. Assembled from pieces so this file
# does not match itself if it is ever scanned.
GENERIC_PRIVATE = re.compile(
    "|".join((
        r"/" + r"Users/[^/\s\"'<>]+",
        r"/" + r"home/[^/\s\"'<>]+",
        r"/" + r"Volumes/",
        r"[A-Za-z]:\\" + r"Users\\",
        r"[A-Za-z0-9._%+-]+@(?!example\.(?:com|org|net)\b)[A-Za-z0-9-]+\.[A-Za-z0-9.-]+",
        r"\bsk-[A-Za-z0-9_-]{16,}",
        r"\bgh[pousr]_[A-Za-z0-9]{20,}",
        r"-----BEGIN [A-Z ]*PRIVATE KEY-----",
    ))
)
# A public Skills CLI repo@tag source can resemble an email address.
PUBLIC_PREVIEW_INSTALL_SOURCE = re.compile(
    r"(?<=npx skills add )jaredchu/agents-collab@v[0-9]+\.[0-9]+\.[0-9]+-preview\.[0-9]+"
    r"(?= --skill agents-collab\b)"
)
ATTRIBUTION_FILES = {
    "skills/agents-collab/references/commit-attribution.md",
    "skills/agents-collab/scripts/commit_attribution.py",
}
PUBLIC_ATTRIBUTION_EMAILS = (
    "noreply@openai.com",
    "267193182+codex@users.noreply.github.com",
    "noreply@anthropic.com",
    "81847+claude@users.noreply.github.com",
    "200291788+gemini-code-assist@users.noreply.github.com",
    "261865991+grok-by-xai[bot]@users.noreply.github.com",
)
PUBLIC_ATTRIBUTION_PATTERN = re.compile(
    r"(?<![\w.%+\[\]-])(?:"
    + "|".join(map(re.escape, PUBLIC_ATTRIBUTION_EMAILS))
    + r")(?![\w.-])"
)


def private_terms_pattern(terms_file):
    """Compile literal terms from a maintainer file; None if no usable terms."""
    if not terms_file:
        return None
    lines = Path(terms_file).read_text(encoding="utf-8").splitlines()
    terms = [line.strip() for line in lines if line.strip() and not line.lstrip().startswith("#")]
    if not terms:
        return None
    return re.compile("|".join(re.escape(term) for term in terms), re.IGNORECASE)


def public_files():
    """Files that are or will be public, excluding this tests/ directory."""
    roots = [REPO / name for name in ("README.md", "AGENTS.md", "CONTRIBUTING.md", "LICENSE")]
    roots += [REPO / name for name in ("docs", "website", "skills", "scripts")]
    roots.extend((TRIO, STREAM, OPUS_REVIEW))
    for root in roots:
        candidates = [root] if root.is_file() else sorted(root.rglob("*")) if root.is_dir() else []
        for path in candidates:
            if (path.is_file() and (path.suffix in TEXT_SUFFIXES or path.name == "LICENSE")
                    and "__pycache__" not in path.parts):
                yield path


def scan(pattern, text):
    """Return 1-based line numbers where pattern matches."""
    return [number for number, line in enumerate(text.splitlines(), 1) if pattern.search(line)]


class PrivacyGuards(unittest.TestCase):
    def test_generic_pattern_with_synthetic_identifiers(self):
        hits = ("/" "Users/alex-example/notes", "/" "home/sample-owner/work",
                "/" "Volumes/Archive/x", "C:\\" "Users\\sample\\x",
                "owner-sample@" "acme-client.test", "sk-" "abcdefghijklmnop1234",
                "ghp_" "abcdefghijklmnopqrstuvwx")
        for text in hits:
            with self.subTest(hit=text):
                self.assertIsNotNone(GENERIC_PRIVATE.search(text))
        misses = ("~/.config/agents-collab/profile.json", "~/.local/state/agents-collab",
                  "/usr/bin/env python3", "/var/tmp/agents-collab-records",
                  "maintainer@example.com", "git stash push -- path", "$agents-collab")
        for text in misses:
            with self.subTest(miss=text):
                self.assertIsNone(GENERIC_PRIVATE.search(text))

    def test_private_terms_file_mechanism(self):
        with tempfile.TemporaryDirectory(prefix="agents-collab-terms-") as tmp:
            terms = Path(tmp) / "terms.txt"
            terms.write_text("# synthetic\nclient-acme\n\nOwner Sample\n", encoding="utf-8")
            pattern = private_terms_pattern(str(terms))
        self.assertEqual(scan(pattern, "fine\nnotes for CLIENT-ACME\nowner sample here"), [2, 3])
        self.assertEqual(scan(pattern, "a generic owner and a sample client"), [])
        self.assertIsNone(private_terms_pattern(None))

    def test_public_files_have_no_private_markers(self):
        extra = private_terms_pattern(os.environ.get("AGENTS_COLLAB_PRIVATE_TERMS_FILE"))
        for path in public_files():
            text = path.read_text(encoding="utf-8")
            rel = path.relative_to(REPO).as_posix()
            with self.subTest(file=rel):
                generic_text = PUBLIC_PREVIEW_INSTALL_SOURCE.sub("", text)
                if rel in ATTRIBUTION_FILES:
                    generic_text = PUBLIC_ATTRIBUTION_PATTERN.sub("", generic_text)
                self.assertEqual(scan(GENERIC_PRIVATE, generic_text), [], "generic private marker")
                if extra is not None:
                    # Report line numbers only, never the matched private term.
                    self.assertEqual(scan(extra, text), [], "maintainer-listed private term")


# --- license ----------------------------------------------------------------------

LICENSE_FILE = REPO / "LICENSE"
PACKAGE_LICENSE = PACKAGE / "LICENSE"
MIT_PERMISSION = (
    "Permission is hereby granted, free of charge, to any person obtaining a copy\n"
    "of this software and associated documentation files (the \"Software\"), to deal\n"
    "in the Software without restriction, including without limitation the rights\n"
    "to use, copy, modify, merge, publish, distribute, sublicense, and/or sell\n"
    "copies of the Software, and to permit persons to whom the Software is\n"
    "furnished to do so, subject to the following conditions:\n"
    "\n"
    "The above copyright notice and this permission notice shall be included in all\n"
    "copies or substantial portions of the Software.\n"
)
MIT_WARRANTY_START = "THE SOFTWARE IS PROVIDED \"AS IS\", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR\n"
# Statements that were true before the owner selected the MIT License.
STALE_LICENSE = re.compile(
    r"(?i)license (?:pending|is not chosen|not decided|not chosen)"
    r"|(?:have|has) not been chosen|not (?:yet )?(?:chosen|decided|selected)\b[^.]*license"
    r"|license[^.]*not (?:yet )?(?:chosen|decided|selected)|no license (?:is granted|has been|file exists)")


class License(unittest.TestCase):
    def test_root_license_is_canonical_mit(self):
        text = LICENSE_FILE.read_text(encoding="utf-8")
        self.assertTrue(text.startswith("MIT License\n\nCopyright (c) 2026 Jared Chu\n\n"))
        self.assertIn(MIT_PERMISSION, text)
        self.assertIn(MIT_WARRANTY_START, text)
        self.assertTrue(text.endswith("DEALINGS IN THE\nSOFTWARE.\n"))
        self.assertNotIn("\r", text)

    def test_package_license_is_identical(self):
        self.assertEqual(PACKAGE_LICENSE.read_bytes(), LICENSE_FILE.read_bytes())

    def test_package_includes_license_and_helper_scripts(self):
        for name in ("LICENSE", "scripts/agy_chunks.py", "scripts/validate_profile.py", "scripts/setup_profile.py",
                     "scripts/commit_attribution.py", "references/commit-attribution.md",
                     "scripts/scheduled_worker.py", "references/scheduled-worker.md",
                     "scripts/agy_writer_macos/run.sh", "scripts/agy_writer_macos/make-receipt.py"):
            with self.subTest(file=name):
                self.assertIn(name, build.PACKAGE_FILES)
        self.assertEqual(len(build.PACKAGE_FILES), PACKAGE_FILE_COUNT)
        self.assertEqual(len(set(build.PACKAGE_FILES)), len(build.PACKAGE_FILES))

    def test_documents_state_the_license_and_link_it(self):
        docs = [REPO / "README.md", REPO / "CONTRIBUTING.md", REPO / "docs" / "guide.md",
                REPO / "docs" / "history.md", REPO / "docs" / "project-context.md"]
        for path in docs:
            text = path.read_text(encoding="utf-8")
            with self.subTest(file=path.relative_to(REPO).as_posix()):
                self.assertIn("MIT", text)
                self.assertIn(REPO_URL, text)
                self.assertIsNone(STALE_LICENSE.search(text))
        readme = (REPO / "README.md").read_text(encoding="utf-8")
        self.assertIn("](LICENSE)", readme)
        self.assertIn("](skills/agents-collab/LICENSE)", readme)

    def test_stale_pattern_with_synthetic_statements(self):
        for text in ("Repository owner and license pending; no license is granted yet.",
                     "No license has been chosen yet.", "The license is not chosen yet.",
                     "Public owner and license are not decided."):
            with self.subTest(hit=text):
                self.assertIsNotNone(STALE_LICENSE.search(text))
        for text in ("Licensed under the MIT License.", "Publication is still pending.",
                     "The skill is MIT-licensed; deployment is not verified."):
            with self.subTest(miss=text):
                self.assertIsNone(STALE_LICENSE.search(text))


# --- documentation ----------------------------------------------------------------

class Documentation(unittest.TestCase):
    def test_freehand_writer_procedure_survives_cursor_retirement(self):
        protocol = (PACKAGE / "references/review-protocol.md").read_text(encoding="utf-8")
        self.assertNotIn("### Fresh Cursor CLI review", protocol)
        self.assertIn("## FreeHand CLI writer", protocol)
        writer = protocol.split("## FreeHand CLI writer", 1)[1].split("\n## ", 1)[0]
        self.assertIn("freehand-dispatch", writer)
        for page in ("guide.md", "model-reference.md"):
            text = (REPO / "docs" / page).read_text(encoding="utf-8")
            self.assertIn("review-protocol.md#freehand-cli-writer", text)

    def test_relative_markdown_links_resolve(self):
        link = re.compile(r"\]\(([^)\s]+)\)")
        docs = [REPO / "README.md", REPO / "CONTRIBUTING.md", REPO / "AGENTS.md"]
        docs += sorted((REPO / "docs").rglob("*.md"))
        docs += sorted(TRIO.rglob("*.md"))
        docs += sorted(STREAM.rglob("*.md"))
        docs += sorted(OPUS_REVIEW.rglob("*.md"))
        for path in docs:
            for target in link.findall(path.read_text(encoding="utf-8")):
                if re.match(r"[a-z]+:", target) or target.startswith("#"):
                    continue
                with self.subTest(file=path.name, target=target):
                    self.assertTrue((path.parent / target.split("#")[0]).exists())

    def test_trio_review_offline_replay(self):
        run = subprocess.run([sys.executable, "-B", str(TRIO / "replay.py")],
                             cwd=REPO, capture_output=True, text=True, timeout=30)
        self.assertEqual(run.returncode, 0, run.stderr)

    def test_doc_example_needs_real_model_ids(self):
        data = json.loads(DOC_EXAMPLE.read_text(encoding="utf-8"))
        paths = sorted(issue.path for issue in vp.validate_profile(data))
        self.assertEqual(paths, ["agents.reviewer.model", "agents.writer.model"])
        data["agents"]["writer"]["model"] = "vendor-a-model-1"
        data["agents"]["reviewer"]["model"] = "vendor-b-model-2"
        self.assertEqual(vp.validate_profile(data), [])

    def test_freehand_project_install_preserves_existing_skill(self):
        guide = (REPO / "docs/guide.md").read_text(encoding="utf-8")
        setup = guide.split("### Freehand setup", 1)[1].split("### ", 1)[0]
        snippet = setup.split("<<'PYTHON'\n", 1)[1].split("\nPYTHON", 1)[0]
        with tempfile.TemporaryDirectory() as tmp:
            dest = Path(tmp) / ".agents/skills/agents-collab"
            cmd = [sys.executable, "-B", "-c", snippet, str(REPO)]
            subprocess.run(cmd, cwd=tmp, check=True)
            for name in build.PACKAGE_FILES:
                self.assertEqual((dest / name).read_bytes(), (PACKAGE / name).read_bytes())
            skill = dest / "SKILL.md"
            self.assertRegex(skill.read_text(encoding="utf-8"), r"(?m)^description: .*Freehand")
            skill.write_text("existing installation", encoding="utf-8")
            self.assertNotEqual(subprocess.run(cmd, cwd=tmp, capture_output=True).returncode, 0)
            self.assertEqual(skill.read_text(encoding="utf-8"), "existing installation")

    def test_setup_wizard_command_is_documented(self):
        command = "python3 .agents/skills/agents-collab/scripts/setup_profile.py"
        for path in (REPO / "README.md", REPO / "docs" / "guide.md",
                     WEBSITE / "guide" / "index.html"):
            with self.subTest(file=path.relative_to(REPO).as_posix()):
                self.assertIn(command, path.read_text(encoding="utf-8"))

    def test_website_guide_embeds_the_same_example(self):
        page = (WEBSITE / "guide" / "index.html").read_text(encoding="utf-8")
        match = re.search(r'<code id="profile-writer-review">(.*?)</code>', page, re.S)
        self.assertIsNotNone(match, "guide example block missing")
        embedded = json.loads(html.unescape(match.group(1)))
        self.assertEqual(embedded, json.loads(DOC_EXAMPLE.read_text(encoding="utf-8")))


# --- website sources --------------------------------------------------------------

class Website(unittest.TestCase):
    def read(self, rel):
        return (WEBSITE / rel).read_text(encoding="utf-8")

    def test_pages_have_accessible_structure(self):
        for rel in PAGES:
            with self.subTest(page=rel):
                text = self.read(rel)
                self.assertRegex(text, r'<html lang="en"')
                self.assertRegex(text, r'<meta name="viewport"')
                self.assertRegex(text, r"<title>[^<]+</title>")
                self.assertEqual(len(re.findall(r"<h1[\s>]", text)), 1)
                self.assertIn('<main id="main"', text)
                self.assertIn('href="#main"', text)
                self.assertIn('aria-current="page"', text)

    def test_every_page_links_to_every_section(self):
        targets = ("guide/", "radar/", "research/", "experiments/", "story/")
        for rel in PAGES:
            text = self.read(rel)
            for target in targets:
                with self.subTest(page=rel, target=target):
                    self.assertRegex(text, r'href="(\.\./)*' + re.escape(target) + '"')

    def test_no_external_dependencies_forms_or_tracking(self):
        banned = re.compile(r"<form|<iframe|<input|googletagmanager|google-analytics"
                            r"|plausible\.io|gtag\(|fonts\.googleapis|document\.cookie", re.I)
        external_asset = re.compile(
            r'<(?:script|img)[^>]+src="(?:https?:)?//'
            r'|<link(?=[^>]*rel="(?:stylesheet|icon|apple-touch-icon|preload|modulepreload|prefetch|preconnect|dns-prefetch)")'
            r'[^>]+href="(?:https?:)?//', re.I)
        for path in sorted(WEBSITE.rglob("*")):
            if path.is_file() and path.suffix in {".html", ".css", ".js"}:
                text = path.read_text(encoding="utf-8")
                with self.subTest(file=path.name):
                    self.assertIsNone(banned.search(text))
                    self.assertIsNone(external_asset.search(text))
                    self.assertNotRegex(text, r"@import\s+url\(\s*['\"]?https?:")

    def test_internal_links_resolve_in_sources(self):
        # downloads/ is generated by the build and checked there.
        self.assertEqual(build.check_links(WEBSITE, skip_prefixes=("downloads/",)), [])

    def test_freehand_preview_links_and_instructions(self):
        release = f"{REPO_URL}/releases/tag/{PREVIEW}"
        downloads = f"{REPO_URL}/releases/download/{PREVIEW}/"
        for rel in PAGES:
            page = self.read(rel)
            with self.subTest(page=rel):
                self.assertIn(f'href="{release}"', page)
                self.assertNotIn("npx skills add", page)
                self.assertNotRegex(page, r"<!--/?email_off-->")
                if rel in INSTALL_PAGES:
                    for name in ("agents-collab-skill.zip", "SHA256SUMS"):
                        self.assertIn(f'href="{downloads}{name}"', page)
                    self.assertIn('id="review-prompt">Read the agents-collab skill', page)
        self.assertIn('href="guide/#install"', self.read("index.html"))
        guide = self.read("guide/index.html")
        self.assertIn(downloads + PREVIEW_CLI, guide)
        previous = (REPO / "docs/releases/v0.2.0-preview.17.md").read_text(encoding="utf-8")
        if PREVIEW_CLI_SHA256 in previous:
            self.assertNotIn("Both archives changed.", guide)
        self.assertIn("/blob/main/docs/guide.md#add-an-experimental-grok-build-writer", guide)
        self.assertIn("### Add an experimental Grok Build writer\n",
                      (REPO / "docs/guide.md").read_text(encoding="utf-8"))
        self.assertIn("finding_identity: 1", guide)
        self.assertIn("freehand skills", guide)
        for name in ("README.md", "docs/guide.md"):
            text = (REPO / name).read_text(encoding="utf-8")
            self.assertIn(downloads + "agents-collab-skill.zip", text)
            self.assertIn(downloads + "SHA256SUMS", text)

    def test_published_preview_assets_and_setup_links(self):
        # Check the released pair, not a ZIP rebuilt from a later development tree.
        notes_path = f"docs/releases/{PREVIEW}.md"
        notes = (REPO / notes_path).read_text(encoding="utf-8")
        self.assertIn(f"{PREVIEW_ZIP_SHA256}  agents-collab-skill.zip\n"
                      f"{PREVIEW_CLI_SHA256}  {PREVIEW_CLI}\n", notes)
        prefix = f"{REPO_URL}/releases/download/{PREVIEW}/"
        for name in ("agents-collab-skill.zip", PREVIEW_CLI, "SHA256SUMS"):
            self.assertIn(f"({prefix}{name})", notes)
        for name in ("README.md", "CHANGELOG.md"):
            self.assertIn(f"({notes_path})", (REPO / name).read_text(encoding="utf-8"))
        cli = (REPO / "docs/cli.md").read_text(encoding="utf-8")
        self.assertIn(f"(releases/{PREVIEW}.md#downloads)", cli)
        self.assertIn(f"/releases/tag/{PREVIEW}", self.read("llms.txt"))
        for name in ("README.md", "docs/guide.md", "docs/cli.md", notes_path,
                     "website/index.html", "website/guide/index.html"):
            with self.subTest(file=name):
                text = (REPO / name).read_text(encoding="utf-8")
                for tag in re.findall(r"/releases/download/([^/]+)/", text):
                    self.assertEqual(tag, PREVIEW)

    def test_preview_zip_instructions_preserve_existing_skill(self):
        page = self.read("guide/index.html")
        match = re.search(r'<code id="install-command">(.*?)</code>', page, re.S)
        self.assertIsNotNone(match)
        command = html.unescape(match.group(1))
        self.assertIn(command, (REPO / "docs/guide.md").read_text(encoding="utf-8"))
        snippet = command.split("<<'PYTHON'\n", 1)[1].split("\nPYTHON", 1)[0]
        self.assertEqual(snippet.count(PREVIEW_ZIP_SHA256), 1)
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            dest = root / ".agents/skills/agents-collab"
            archive = root / "fixture.zip"
            with zipfile.ZipFile(archive, "w") as package:
                package.writestr("agents-collab/SKILL.md", b"fixture")

            def install(code):
                return subprocess.run([sys.executable, "-B", "-c", code, str(archive)],
                                      cwd=root, capture_output=True)

            self.assertNotEqual(install(snippet).returncode, 0)
            self.assertFalse(dest.exists())
            # Pin the synthetic archive instead of downloading a release in tests.
            fixture = snippet.replace(PREVIEW_ZIP_SHA256, hashlib.sha256(archive.read_bytes()).hexdigest())
            self.assertEqual(install(fixture).returncode, 0)
            skill = dest / "SKILL.md"
            self.assertEqual(skill.read_bytes(), b"fixture")
            skill.write_bytes(b"existing")
            self.assertNotEqual(install(fixture).returncode, 0)
            self.assertEqual(skill.read_bytes(), b"existing")

    def test_page_descriptions_match_the_content_map(self):
        manifest = json.loads(self.read("manifest.json"))
        pages = {entry["url"]: entry for entry in manifest["pages"]}
        for rel in PAGES:
            with self.subTest(page=rel):
                url = manifest["url"] + rel.removesuffix("index.html")
                text = self.read(rel)
                description = pages[url]["description"]
                self.assertIn(f'<meta name="description" content="{description}">', text)
                self.assertIn(f'<meta property="og:description" content="{description}">', text)
                self.assertIn(f'<meta name="twitter:description" content="{description}">', text)
                data = json.loads(re.search(r'<script type="application/ld\+json">(.*?)</script>', text)[1])
                page, = (item for item in data["@graph"] if item.get("@id") == url + "#page")
                self.assertEqual(page["url"], url)
                self.assertIn(page["@type"], ("WebPage", "CollectionPage"))
                self.assertEqual(page["description"], description)

    @unittest.skipUnless(shutil.which("bash"), "requires Bash for the deployment comparison")
    def test_live_comparison_allows_only_expected_wrapper_removal(self):
        helper = REPO / "scripts" / "compare_website_response.sh"
        with tempfile.TemporaryDirectory(prefix="agents-collab-response-") as tmp:
            root = Path(tmp)
            body = root / "response.html"
            for rel in INSTALL_PAGES:
                # Historical pages needed a narrow Cloudflare exception. Current
                # Freehand pages have no email-like command to transform.
                page = (WEBSITE / rel).read_bytes()
                live = root / "dist" / rel
                live.parent.mkdir(parents=True, exist_ok=True)
                live.write_bytes(page)
                for served, expected in ((page, 0), (page.replace(PREVIEW.encode(), b"changed", 1), 1)):
                    body.write_bytes(served)
                    result = subprocess.run(
                        ["bash", "-c", 'set -euo pipefail; source "$1"; matches_live "$2" "$3"',
                         "--", str(helper), f"dist/{rel}", str(body)], cwd=root, capture_output=True, timeout=5,
                    )
                    self.assertEqual(result.returncode, expected)
                page = (b'<title>Legacy</title><code id="install-command"><!--email_off-->'
                        b'npx skills add sample/example@v1<!--/email_off--></code>')
                command, = INSTALL_WRAPPER.findall(page)
                stripped = INSTALL_WRAPPER.sub(rb'<code id="install-command">\1</code>', page)
                changed_command = stripped.replace(command, command + b" --offline", 1)
                changed_page = stripped.replace(b"<title>", b"<title>Changed ", 1)
                self.assertNotEqual(changed_command, stripped)
                self.assertNotEqual(changed_page, stripped)

                for path, served, expected, case in (
                    (f"dist/{rel}", page, 0, "identical"),
                    (f"dist/{rel}", stripped, 0, "both comments removed"),
                    (f"dist/{rel}", page.replace(b"<!--email_off-->", b"", 1), 1,
                     "only opening comment removed"),
                    (f"dist/{rel}", page.replace(b"<!--/email_off-->", b"", 1), 1,
                     "only closing comment removed"),
                    (f"dist/{rel}", changed_command, 1, "command changed"),
                    (f"dist/{rel}", changed_page, 1, "unrelated page change"),
                    ("dist/story/index.html", stripped, 1, "unlisted route"),
                ):
                    with self.subTest(page=rel, case=case):
                        file = root / path
                        file.parent.mkdir(parents=True, exist_ok=True)
                        file.write_bytes(page)
                        body.write_bytes(served)
                        result = subprocess.run(
                            ["bash", "-c", 'set -euo pipefail; source "$1"; matches_live "$2" "$3"',
                             "--", str(helper), path, str(body)],
                            cwd=root, capture_output=True, timeout=5,
                        )
                        self.assertEqual(result.returncode, expected, result.stderr.decode())

    def test_repository_and_license_links(self):
        allowed = {
            REPO_URL,
            LICENSE_URL,
            REPO_URL + "/releases/tag/v0.1.1",
            REPO_URL + "/releases/tag/v0.2.0-preview.13",
            REPO_URL + f"/releases/tag/{PREVIEW}",
            REPO_URL + f"/releases/download/{PREVIEW}/agents-collab-skill.zip",
            REPO_URL + f"/releases/download/{PREVIEW}/{PREVIEW_CLI}",
            REPO_URL + "/blob/main/evals/opus-56-review/2026-12-22/results.md",
            REPO_URL + "/blob/main/evals/opus-56-review/2026-12-22/protocol.md",
            REPO_URL + "/blob/main/evals/opus-56-review/2026-12-22/runs.csv",
            REPO_URL + "/blob/main/evals/opus-56-review/2026-12-22/scoring.md",
            REPO_URL + "/blob/main/evals/grok-stream-timing/2026-12-20/results.md",
            REPO_URL + "/blob/main/evals/grok-stream-timing/2026-12-20/measurements.csv",
            REPO_URL + "/blob/main/docs/guide.md#freehand-setup",
            REPO_URL + f"/blob/{PREVIEW}/docs/guide.md#migrate-an-existing-cursor-profile",
            REPO_URL + "/blob/main/docs/guide.md#add-an-experimental-freehand-reviewer",
            REPO_URL + "/blob/main/docs/guide.md#add-an-experimental-grok-build-writer",
            REPO_URL + f"/blob/{PREVIEW}/skills/agents-collab/references/scheduled-worker.md",
            REPO_URL + f"/releases/download/{PREVIEW}/SHA256SUMS",
            REPO_URL + "/blob/v0.1.1/skills/agents-collab/references/backend.md#explicit-opt-in-for-routine-tasks",
            REPO_URL + f"/blob/{PREVIEW}/skills/agents-collab/references/backend.md#explicit-opt-in-for-routine-tasks",
            REPO_URL + f"/blob/{PREVIEW}/docs/cli.md#subscription-status",
            REPO_URL + f"/blob/{PREVIEW}/docs/cli.md#run-and-complete-an-authenticated-grok-writer-proposal",
            REPO_URL + "/blob/fcc9bbc472356149c1f2f74f0d450b7c5f224ae2"
            "/docs/experiments.md#5-matched-review-effort-pilot",
            REPO_URL + "/blob/28d458ef7f04296c532613543277289986c85777"
            "/docs/verification-history.md#observed-neon-import-boundary-on-preview8",
            REPO_URL + "/blob/1e7ca3fdbb4d155c610402839bf3ef94035721c3"
            "/docs/experiments.md#8-freehand-reviewer-transport-pilot",
            REPO_URL + "/blob/main/evals/opus-astra-review/2026-12-11/freehand-rerun.md",
            REPO_URL + "/blob/main/evals/opus-astra-review/2026-12-11/freehand-rerun.json",
        }
        for rel in PAGES:
            with self.subTest(page=rel):
                text = self.read(rel)
                # Every page links the selected repository and its LICENSE, and
                # no unrelated repository location for this project. Study
                # links point to checked report locations or approved docs.
                self.assertIn(f'href="{REPO_URL}"', text)
                self.assertIn(f'href="{LICENSE_URL}"', text)
                for ref in re.findall(r'href="(https?://github\.com/[^"]*agents-collab[^"]*)"', text):
                    study_ref = re.fullmatch(
                        re.escape(REPO_URL) + r"/blob/(?:main|[0-9a-f]{40})/evals/automatic-routing/"
                        r"[0-9]{4}-[0-9]{2}-[0-9]{2}/(?:protocol\.md|report\.md|runs\.jsonl|evidence\.json)", ref
                    )
                    quality_ref = re.fullmatch(
                        re.escape(REPO_URL) + r"/(?:blob/(?:main|[0-9a-f]{40})/evals/quality/"
                        r"[0-9]{4}-[0-9]{2}-[0-9]{2}/report\.md"
                        r"|tree/main/evals/quality/[0-9]{4}-[0-9]{2}-[0-9]{2}/artifacts)", ref
                    )
                    cli_ref = re.fullmatch(
                        re.escape(REPO_URL) + r"/(?:blob/(?:main|[0-9a-f]{40})/evals/cli-usefulness/"
                        r"[0-9]{4}-[0-9]{2}-[0-9]{2}/(?:protocol\.md|report\.md|results\.json)"
                        r"|tree/main/evals/cli-usefulness/[0-9]{4}-[0-9]{2}-[0-9]{2}/artifacts)", ref
                    )
                    astra_ref = re.fullmatch(
                        re.escape(REPO_URL) + r"/blob/(?:main|[0-9a-f]{40})/evals/"
                        r"(?:astra-review-transport|opus-astra-review|astra-freehand-model-comparison)/"
                        r"[0-9]{4}-[0-9]{2}-[0-9]{2}/(?:protocol\.md|fixtures\.json|results\.md)", ref
                    )
                    trio_ref = re.fullmatch(
                        re.escape(REPO_URL) + r"/blob/main/evals/trio-review/2026-12-20/(?:results\.md|fixtures\.json)", ref
                    )
                    self.assertTrue(ref in allowed or study_ref or quality_ref or cli_ref or astra_ref or trio_ref, ref)
                self.assertNotRegex(text, r'href="[^"]*(?:OWNER|your-org|example-org)')
                self.assertNotIn('href="#"', text)
                self.assertIn("MIT License", text)
                # The license choice is made; stale "pending" statements must go.
                self.assertIsNone(STALE_LICENSE.search(text))


# --- build script -------------------------------------------------------------------

class BuildScript(unittest.TestCase):
    def test_package_zip_is_exact_and_reproducible(self):
        with tempfile.TemporaryDirectory(prefix="agents-collab-build-") as tmp:
            first = build.build_package_zip(Path(tmp) / "a.zip")
            second = build.build_package_zip(Path(tmp) / "b.zip")
            self.assertEqual(first, second)
            with zipfile.ZipFile(Path(tmp) / "a.zip") as archive:
                names = archive.namelist()
                self.assertEqual(sorted(names),
                                 sorted("agents-collab/" + n for n in build.PACKAGE_FILES))
                for name in build.PACKAGE_FILES:
                    with self.subTest(file=name):
                        self.assertEqual(archive.read("agents-collab/" + name),
                                         (PACKAGE / name).read_bytes())
                # The MIT notice travels with every download.
                self.assertEqual(archive.read("agents-collab/LICENSE"),
                                 (REPO / "LICENSE").read_bytes())

    def test_packaged_finding_id_guidance_matches_cli_guide(self):
        with tempfile.TemporaryDirectory() as tmp:
            path = Path(tmp) / "skill.zip"
            build.build_package_zip(path)
            with zipfile.ZipFile(path) as archive:
                reference = archive.read("agents-collab/references/backend.md").decode("utf-8")
        guide = (REPO / "docs/cli.md").read_text(encoding="utf-8")
        for name, text in (("skill", reference), ("CLI", guide)):
            with self.subTest(document=name):
                section = text.split("### Finding identity\n", 1)[1].split("\n##", 1)[0]
                rule = " ".join(section.split())
                self.assertIn("1–40 ASCII characters", rule)
                self.assertIn("Start with a letter or digit, then use letters, digits, `_` or `-`", rule)
                self.assertIn("`finding-1` is valid and `finding.1` is not", rule)

    def test_packaged_freehand_writer_preflight_precedes_launch(self):
        with tempfile.TemporaryDirectory() as tmp:
            path = Path(tmp) / "skill.zip"
            build.build_package_zip(path)
            with zipfile.ZipFile(path) as archive:
                skill = archive.read("agents-collab/SKILL.md").decode("utf-8")
                backend = archive.read("agents-collab/references/backend.md").decode("utf-8")
                protocol = archive.read("agents-collab/references/review-protocol.md").decode("utf-8")
        link = "review-protocol.md#freehand-cli-writer"
        self.assertIn(link, skill.split("`assignment`", 1)[0])
        dispatch = backend.split("#### FreeHand dispatch", 1)[1].split("`freehand-dispatch", 1)[0]
        self.assertIn(link, dispatch)
        writer = protocol.split("## FreeHand CLI writer", 1)[1].split("\n## ", 1)[0]
        preflight = " ".join(writer.split("`freehand-dispatch`", 1)[0].split())
        for phrase in ("on hold", "`freehand_writer`", "before `assignment`", "only Bash",
                       "explicit owner approval for shell use", "runtime logs", "leave the writer pending"):
            with self.subTest(requirement=phrase):
                self.assertIn(phrase, preflight)

    def test_curated_list_matches_package_folder(self):
        actual = sorted(p.relative_to(PACKAGE).as_posix() for p in PACKAGE.rglob("*")
                        if p.is_file() and "__pycache__" not in p.parts
                        and p.name != ".DS_Store")
        self.assertEqual(actual, sorted(build.PACKAGE_FILES))

    def test_build_only_targets_repository_dist(self):
        self.assertEqual(build.DIST, REPO / "dist")
        self.assertEqual(build.SOURCE, REPO / "website")


if __name__ == "__main__":
    unittest.main()
