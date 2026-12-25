"""Exercise the attribution helper with synthetic Git repositories."""

import os
from pathlib import Path
import subprocess
import sys
import tempfile
import unittest


SCRIPT = (
    Path(__file__).resolve().parents[1]
    / "skills" / "agents-collab" / "scripts" / "commit_attribution.py"
)


class CommitAttribution(unittest.TestCase):
    def setUp(self):
        tmp = tempfile.TemporaryDirectory(prefix="agents-collab-attribution-")
        self.addCleanup(tmp.cleanup)
        self.root = Path(tmp.name)
        self.repo = self.root / "repo"
        self.repo.mkdir()
        self.env = {
            key: value for key, value in os.environ.items() if not key.startswith("GIT_")
        }
        self.env.update({
            "GIT_CONFIG_GLOBAL": str(self.root / "gitconfig"),
            "GIT_CONFIG_NOSYSTEM": "1",
            "GIT_AUTHOR_NAME": "Human Author",
            "GIT_AUTHOR_EMAIL": "human@example.com",
            "GIT_COMMITTER_NAME": "Human Author",
            "GIT_COMMITTER_EMAIL": "human@example.com",
        })
        self.git("init", "-q")

    def git(self, *args, draft=None):
        return subprocess.run(
            ["git", *args], cwd=self.repo, env=self.env, input=draft,
            text=True, capture_output=True, check=True,
        ).stdout

    def plan(self, *args, draft="Write a change\n", check=True):
        return subprocess.run(
            [sys.executable, str(SCRIPT), *args], cwd=self.repo, env=self.env,
            input=draft, text=True, capture_output=True, check=check,
        )

    def enable(self):
        self.git("config", "--local", "agents-collab.attribution", "true")

    def test_default_off_global_opt_in_and_local_override(self):
        self.assertEqual(self.plan("--authored-by", "Codex").stdout, "")
        self.git("config", "--global", "agents-collab.attribution", "true")
        self.assertEqual(self.plan("--reviewed-by", "Codex").stdout, "Reviewed-by: Codex\n")
        self.git("config", "--local", "agents-collab.attribution", "false")
        self.assertEqual(self.plan("--authored-by", "Codex").stdout, "")

    def test_routes_each_provider_and_preserves_human_author(self):
        self.enable()
        original = "Write a change\n\nCo-authored-by: Human Partner <partner@example.com>\n"
        args = ["--authored-by", "Codex", "--authored-by", "Gemini",
                "--authored-by", "Grok", "--authored-by", "Other Tool",
                "--reviewed-by", "Claude", "--reviewed-by", "grok"]
        additions = self.plan(*args, draft=original).stdout
        self.assertEqual(additions.splitlines(), [
            "Co-authored-by: Codex <noreply@openai.com>",
            "Co-authored-by: Gemini <200291788+gemini-code-assist@users.noreply.github.com>",
            "Co-authored-by: Grok <261865991+grok-by-xai[bot]@users.noreply.github.com>",
            "Assisted-by: Other Tool",
            "Reviewed-by: Claude",
        ])
        self.assertEqual(self.git("status", "--porcelain"), "")
        self.git("commit", "--allow-empty", "--file=-", draft=original + additions)
        self.assertEqual(self.git("log", "-1", "--format=%an <%ae>"), "Human Author <human@example.com>\n")
        final = self.git("log", "-1", "--format=%B")
        self.assertEqual(final.strip(), (original + additions).strip())
        self.assertEqual(self.plan(*args, draft=final).stdout, "")

    def test_codex_in_freehand_adds_only_missing_credits(self):
        self.enable()
        args = ("--authored-by", "Codex", "--authored-by", "Freehand", "--reviewed-by", "Claude")
        codex = "Co-authored-by: Codex <noreply@openai.com>\n"
        freehand = "Assisted-by: Freehand\n"
        review = "Reviewed-by: Claude\n"
        self.assertEqual(self.plan("--authored-by", "Freehand").stdout, freehand)
        self.assertEqual(self.plan(*args).stdout, codex + freehand + review)
        for existing, missing in ((freehand, codex), (codex, freehand), (codex + freehand, "")):
            with self.subTest(existing=existing):
                draft = "Write a change\n\n" + existing + review
                self.assertEqual(self.plan(*args, draft=draft).stdout, missing)

    def test_deduplicates_account_aliases_and_preserves_unrelated_human(self):
        self.enable()
        draft = (
            "Write a change\n\n"
            "Co-Authored-By: Codex CLI <267193182+codex@users.noreply.github.com>\n"
            "Co-authored-by: Claude Person <claude@example.com>\n"
            "Reviewed-by: Claude <second-claude@example.com>\n"
            "Reviewed-by: gemini\n"
        )
        self.assertEqual(
            self.plan("--authored-by", "codex", "--reviewed-by", "gemini",
                      "--authored-by", "Claude", draft=draft).stdout,
            "Co-authored-by: Claude <noreply@anthropic.com>\n",
        )

    def test_reports_stronger_authorship_before_returning_additions(self):
        self.enable()
        cases = (
            (
                "Reviewed-by: Gemini", "Gemini",
                "Co-authored-by: Gemini <200291788+gemini-code-assist@users.noreply.github.com>",
            ),
            ("Assisted-by: Codex", "Codex", "Co-authored-by: Codex <noreply@openai.com>"),
            ("Co-authored-by: <noreply@openai.com>", "Codex", "Co-authored-by: Codex <noreply@openai.com>"),
            ("Co-authored-by: Claude", "Claude", "Co-authored-by: Claude <noreply@anthropic.com>"),
            ("Reviewed-by: Other Tool", "Other Tool", "Assisted-by: Other Tool"),
        )
        for existing, name, expected in cases:
            with self.subTest(existing=existing):
                result = self.plan("--authored-by", name, "--reviewed-by", "Grok",
                                   draft=f"Write a change\n\n{existing}\n", check=False)
                self.assertEqual(result.returncode, 3)
                self.assertEqual(result.stdout, "")
                self.assertIn(expected, result.stderr.splitlines())

    def test_existing_authorship_satisfies_a_later_review_request(self):
        self.enable()
        draft = "Write a change\n\nCo-authored-by: Codex <noreply@openai.com>\n"
        self.assertEqual(self.plan("--reviewed-by", "Codex", draft=draft).stdout, "")

    def test_gemini_and_grok_review_credit_preserves_roles(self):
        self.enable()
        draft = "Write a change\n\nSigned-off-by: Human Author <human@example.com>\n"
        args = ("--authored-by", "Codex", "--reviewed-by", "Gemini", "--reviewed-by", "Grok")
        additions = self.plan(*args, draft=draft).stdout
        self.assertEqual(additions.splitlines(), [
            "Co-authored-by: Codex <noreply@openai.com>",
            "Reviewed-by: Gemini",
            "Reviewed-by: Grok",
        ])
        self.assertEqual(self.plan(*args, draft=draft + additions).stdout, "")

    def test_body_mentions_are_not_trailer_credit(self):
        self.enable()
        draft = "Refine validation\n\nReviewed-by: Grok\n\nThis is quoted in the body.\n"
        self.assertEqual(
            self.plan("--reviewed-by", "Grok", draft=draft).stdout,
            "Reviewed-by: Grok\n",
        )

    def test_invalid_setting_and_multiline_contributor_fail(self):
        bad_name = self.plan("--authored-by", "Grok\nSigned-off-by: Someone", check=False)
        self.assertNotEqual(bad_name.returncode, 0)
        self.assertEqual(bad_name.stdout, "")
        self.git("config", "--local", "agents-collab.attribution", "maybe")
        bad_setting = self.plan("--authored-by", "Codex", check=False)
        self.assertNotEqual(bad_setting.returncode, 0)
        self.assertEqual(bad_setting.stdout, "")
