# Agents Radar: source audit and refresh

The [dated snapshot](../website/radar/latest.json) is the reviewed data for the
[static page](../website/radar/index.html). It is a manual reference, not an
update service. `checkedOn` is the UTC date of the last complete check, not the
release date or build time. In schema 1, `agents` is keyed by command, releases
by channel. `study` is a fragment on the [experiments page](../website/experiments/index.html).
The two models per client are editorial selections from current families, not
an exhaustive inventory or a quality ranking.

## Optional Telegram updates

The [public channel](https://t.me/AgentsCollabRadar) is readable without
joining. The page uses a direct link with `rel="noreferrer"`, not an embed.
Following the link takes you to Telegram, which handles membership. The site
has no sign-up form or subscriber database. Posts are public, not private
messages. Verify the channel identity before publishing a change to the link.

## Sources checked on 2026-12-22

| Client | Release target | Evidence for model IDs |
| --- | --- | --- |
| Freehand | [PyPI freehand-ai](https://pypi.org/project/freehand-ai/) `info.version`, not an assumed GitHub release | `freehand models` for the configured provider |
| Codex | [npm latest](https://registry.npmjs.org/@openai%2fcodex/latest) must match the [non-preview GitHub release](https://github.com/openai/codex/releases/latest) without `rust-v` | `codex debug models`, only `visibility: list`; not `--bundled` |
| Claude Code | Native [latest](https://storage.googleapis.com/claude-code-dist-86c565f3-f756-42ad-8dfa-d59b1c096819/claude-code-releases/latest) must match [GitHub](https://github.com/anthropics/claude-code/releases/latest) without `v`. [Stable](https://storage.googleapis.com/claude-code-dist-86c565f3-f756-42ad-8dfa-d59b1c096819/claude-code-releases/stable) is a separate track. | [Client guidance](https://code.claude.com/docs/en/model-config) and [API IDs](https://platform.claude.com/docs/en/models/overview). Two fresh Opus 5.6 probes on 2.1.354 returned matching IDs in initialization, assistant and usage events with empty stderr. Sonnet was not probed. |
| Antigravity | [Google installer](https://antigravity.google/cli/install.sh) points to the [macOS arm64 manifest](https://antigravity-cli-auto-updater-974169037036.us-central1.run.app/manifests/darwin_arm64.json). Read `version`; do not execute the installer or `agy update`. | `agy models`, selecting High variants, including their suffixes |
| Grok Build | `grok update --check --json`: successful `stable` result, `latestVersion`, not `currentVersion` | `grok models` in the [terminal client](https://docs.grok.com/build/overview) |

`catalogVersion` records the installed CLI behind each Listed entry, separate
from the release target. On this date, all four matched their displayed releases.
Claude Code Latest was 2.1.354 and Stable was 2.1.352. The provider said to use
2.1.354 or later for Opus 5.6 and Sonnet 5.6. Recheck the dated channel note
on the page when updating the snapshot.

These links are moving sources. Lists can be cached and depend on account,
provider and region. A listed ID is not proof of access, and disappearing from
one list does not mean retirement. A probe is not an independent review or a
compatibility guarantee. Earlier experiments keep their own version limits.

## Operator check

With an already trusted Grok CLI, run this optional network check from the
repository root. It makes no model requests and writes no site files.

```sh
grok update --check --json | python3 -B scripts/check_radar_versions.py --grok-stdin
```

Exit 0 means release targets match, 1 means review a difference (including a
rollback), 2 means an unverified check or invalid local snapshot. Without `--grok-stdin`,
Grok is unverified. A failure or disagreement leaves the last complete snapshot
and date intact. No partial refresh. The checker never certifies model access.

1. Verify every channel and catalog manually before advancing the date. Do not
   copy raw catalogs, account data or traces. Review new IDs, field meanings,
   version-specific notes and source changes. Remove probe claims unless the
   exact model and release were independently rechecked that day. A new paid
   call requires its own authorization.
2. Edit `website/radar/latest.json`, then run `python3 scripts/radar.py --write`.
   The renderer changes only the marked HTML block. Review the page metadata
   separately when editing the page. Never use the renderer for unreviewed text.
3. Run `python3 scripts/radar.py`, `python3 -m unittest discover -s tests -p 'test_radar.py'`
   and `python3 scripts/build_website.py`. Review the diff, links and evidence.
   Neither the normal build nor offline tests run the network check.

A private scheduled dry run, publication approval, change history and deduplicated
automatic Telegram delivery after verified deployment are separate steps. No credentials,
notification endpoints or automatic updater belong in the public snapshot.
