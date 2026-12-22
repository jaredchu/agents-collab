# Agents Radar: source audit and refresh

The [dated snapshot](../website/radar/latest.json) is the reviewed data for the
[static page](../website/radar/index.html). It is a manual reference, not an
update service. `checkedOn` is the UTC date of the last complete check, not the
release date or build time. In schema 1, `agents` is keyed by command, releases
by channel. `study` is a fragment on the [experiments page](../website/experiments/index.html).
We select the newest visible version of each model family in the checked
catalog, not the two newest releases across families. The five clients have
20 entries, including IDs shared by Freehand and Codex. This is not a ranking.

## Choosing a model for Freehand

The [guidance file](../website/radar/freehand.json) is separate so existing
consumers can still read schema 1 of `latest.json`. Match `checkedOn`, the
client key and the **exact** model ID. `status` is our recommendation for
one route, `reason` explains it and `study` links to an experiment by fragment.

| Status | How to use it |
| --- | --- |
| `direct` | Good fit inside Freehand. [Astra 6.3](../evals/astra-freehand-model-comparison/2026-12-12/results.md) passed one repair and two review cases in Freehand 0.1.5. This does not qualify unattended writing. |
| `review` | Good fit as an external code reviewer. See [Opus 5.6](../evals/opus-56-review/2026-12-22/results.md) and [Neon and Grok](../evals/trio-review/2026-12-20/results.md). These small trials tested packets, not direct model access or every lead and client combination. |
| `trial` | Listed in Freehand. Try a task with a known answer before relying on the model. |
| `unknown` | No recommendation for review through this client. An untested route is not necessarily incompatible. |
| `cost` | Not graded here. Check billing first. [Headless Fable](https://code.claude.com/docs/en/model-config#fable-and-usage-credits) can use credits without a prompt, depending on the plan. |

Use the [provider setup for Freehand 0.1.6](https://pypi.org/project/freehand-ai/0.1.6/#models-and-providers)
for direct use. The Anthropic provider requires an API key, not a Claude Code
subscription. Its live model catalog was not verified here. Other providers and
gateways may expose different models. For [external review](guide.md#freehand-setup),
use a separately authorized client. The CLI backend is required for Antigravity
and Grok. The Neon study requested High; the catalog suffix is not evidence of
runtime effort. Catalog IDs are not ready-made profile settings.

Freehand and Codex agreed on Astra, Sol, Terra and Luna. The Codex advice is
about those IDs **in Freehand**, not Codex delegation. Claude Code documents
Fable, Opus, Sonnet and Haiku. Antigravity has four Gemini families and two
Claude families. We show High once per family and omit orchestrator modes.
Grok Build lists a standard and a Build Fast variant. Do not transfer a result
between clients, versions, variants or roles.

## API specifications and coding benchmarks

[Model facts](../website/radar/models.json) use schema 1, a matching `checkedOn`
and one `models` entry per distinct catalog ID. The same four GPT IDs appear
in two clients. Share facts for identical IDs only. The December 22 snapshot
has 16 IDs, 15 with API details and two published coding scores each. We did
not verify separate API specifications or scores for Grok 4.7 Build Fast.
`api: null`, a null field or an empty `benchmarks` list means not verified,
not zero. Grok 4.7’s API window is not a standalone output limit.

- `api` gives the provider source, context and output token labels, input
  modalities and standard USD rates per million tokens (input / output).
  Gemini uses shared windows and foreground segment limits. Google prices use
  the global rate, not a specific region or promotional credit. Haiku 5.5
  shows both sides of the 100K prompt threshold. `priceSource`
  links separate pricing where needed. These are not CLI or plan allowances.
- `benchmarks` contains named tests and numeric percentages. `report` is the
  source of the **pair**. `conditions` and optional `method` give scope.
  Prefer Terminal-Bench with a second coding measure from the same report.
  Use the named column even when a publisher reports another provider’s score.
  Do not mix versions or treat an effort suffix as the benchmark effort.
- We chose the Opus and Sonnet 5.6 comparisons for their shared tests, not
  each model’s highest score. For example, Fable 5.2 uses the Opus comparison,
  not the earlier Fable launch report. Hydrogen uses its own model card’s
  mini-swe-agent Terminal-Bench result, not the Helium card’s Antigravity run.
  These external scores do not establish Freehand fit or affect routing.

## Optional Telegram updates

The [public channel](https://t.me/AgentsCollabRadar) is readable without
joining. The page uses a direct link with `rel="noreferrer"`, not an embed.
Following the link takes you to Telegram, which handles membership. The site
has no sign-up form or subscriber database. Posts are public, not private
messages. Verify the channel identity before publishing a change to the link.

## Sources checked on 2026-12-22

| Client | Release target | Evidence for model IDs |
| --- | --- | --- |
| Freehand | [PyPI freehand-ai](https://pypi.org/project/freehand-ai/) `info.version`, not an assumed GitHub release | `freehand models` matched `freehand models --provider openai-responses` |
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
2. Edit `website/radar/latest.json`, `website/radar/freehand.json` and
   `website/radar/models.json` together. Recheck each ID, model version,
   pricing tier, units, test version, table column, effort and source link.
   Never carry a score across a model rename or variant without fresh evidence. Update `STUDIES` only with model-specific evidence for the stated
   route. Recheck `COST_CHECKS` against provider billing guidance whenever
   a model ID or fee changes, including the non-interactive path. Keep guidance ungraded
   where evidence is missing. Run `python3 scripts/radar.py --write`.
   The renderer changes only the marked HTML block. Review the page metadata
   separately when editing the page. Never use the renderer for unreviewed text.
3. Run `python3 scripts/radar.py`, `python3 -m unittest discover -s tests -p 'test_radar.py'`
   and `python3 scripts/build_website.py`. Review the diff, links and evidence.
   Neither the normal build nor offline tests run the network check.

A private scheduled dry run, publication approval, change history and deduplicated
automatic Telegram delivery after verified deployment are separate steps. No credentials,
notification endpoints or automatic updater belong in the public snapshot.
