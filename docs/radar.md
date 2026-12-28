# Agents Radar: source audit and refresh

The [dated snapshot](../website/radar/latest.json) is the reviewed data for the
[static page](../website/radar/index.html). `checkedOn` dates the manual model
review across all three JSON files. The additive `releasesCheckedOn` field in
`latest.json` dates the published six-channel check, not the latest poll, release
or build time. Both dates are UTC. In schema 1, `agents` is keyed by command, releases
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
2.1.354 or later for Opus 5.6 and Sonnet 5.6. Recheck current provider guidance
when updating model evidence. Historical probes in the notes are not probes of
later releases.

These links are moving sources. Lists can be cached and depend on account,
provider and region. A listed ID is not proof of access, and disappearing from
one list does not mean retirement. A probe is not an independent review or a
compatibility guarantee. Earlier experiments keep their own version limits.

## Automatic release publication

[Publish Radar releases](../.github/workflows/radar.yml) runs daily at 00:00 UTC
(07:00 in Vietnam, subject to Actions delays) or manually on canonical `main`.
The [refresh script](../scripts/refresh_radar.py) reads the release sources
above, except Grok Build: the [installer](https://x.ai/cli/install.sh) names a
[stable pointer](https://x.ai/cli/stable) and a [storage mirror](https://storage.googleapis.com/grok-build-public-artifacts/cli/stable).
Both must agree. This is the Build channel, not the unified CLI. No installers,
model calls, credentials from a local account or Telegram delivery are involved.

All six targets must verify. Disagreement, malformed data, a rollback, a major
version change, Stable ahead of Latest or an invalidated probe stops publication
for manual review. A quiet day leaves Git and the date alone and checks the live
HTML and release feed against the checkout. A mismatch fails the run without
redeploying. Otherwise, when targets change, only
release versions and their date change in the data. The updater renders HTML,
runs portable tests and builds the site. A non-force bot push is restricted by
the workflow to `latest.json` and `index.html` under `website/radar/`.
The job uses the repository token with contents and Actions write permissions.
Token pushes do not trigger push workflows, so it explicitly dispatches
[Site checks and deploy](../.github/workflows/deploy-site.yml) on `main`.
That separate run rebuilds, checks freshness, deploys and verifies live files.
A successful refresh alone is **not** proof of deployment.

Inspect both workflows in Actions. If a push raced another update, start a
fresh refresh on current `main`. If the commit landed but dispatch or deployment
failed, check current `main` and manually run **Site checks and deploy** there;
rerunning an unchanged refresh will not deploy. Disable **Publish Radar releases**
to pause, cancel any in-flight refresh and inspect `main` and deployment status
before reverting a bad snapshot. Correct both files together. Never advance
model dates, catalog versions, prices or study claims from a release poll.

## Catalog and API operator

A separate pinned [operator](../scripts/radar_operator.py) runs on a trusted
machine with existing CLI sessions, independently of the release workflow.
Its daily target is 00:45 UTC, subject to host availability. It makes no
inference calls. Never install credentials in Actions or the site. The
[collector](../scripts/radar_sources.py) uses Freehand's OpenAI Responses
catalog, the Codex visible list, Antigravity High entries, Grok Build and
Claude Code documentation. The [observation feed](../website/radar/catalog.json)
shows the newest supported version per tracked family. It does not infer
retirement. Private aliases, orchestrators and unknown families are excluded.
The two GPT lists must agree. New versions can appear without a review;
new families, modalities, API IDs, new benchmark mappings and tested recommendations
require review. The operator lists candidate families from Claude documentation
links and unfamiliar model IDs from GPT documentation links in its private log.
These are pointers for inspection only, never client access claims.

**Reviewed hint, December 28, 2026.** The [model index](https://platform.claude.com/docs/en/models/overview)
linked Mythos 5, 5.1 and 5.2. [Mythos 5.2](https://platform.claude.com/docs/en/models/mythos-5-2/overview)
requires verification. This is not a new tracked client entry. The collector
suppresses the repeated family hint only for the reviewed rows (including
access labels, limits and prices) and no Mythos mention in the nonempty
[Claude Code configuration guide](https://code.claude.com/docs/en/model-config).
Changed, missing or duplicate rows, additional mentions in these pages or
new versions prompt review again. Order and the standalone API enum do not
matter. This does not monitor linked detail pages or account entitlements.
Recheck the sources before updating the baseline in `radar_sources.py`;
remove the exception if the family enters the tracked catalog. No automatic
acknowledgment, additional fetch or change to delivery.

Provider pages use a [local Playwright renderer](../scripts/radar_render.py),
not BrowserAct. Each request starts headless Chrome in a fresh context with
a temporary home, no saved browser profile and no inherited account environment.
The renderer accepts only the expected final document, selects the Standard
pricing tab by its labels and panel links, and checks duplicate responsive
benchmark labels before removing them. Unexpected formats hold the affected
batch; never switch to a signed-in profile or relax a fingerprint to unblock it.

Provision in a **private operator directory outside the source checkout**.
Install Chrome stable and use Python 3.12. Place all seven pinned operator
files together and run the following from that directory before activation:

```sh
python3.12 -m venv .local/renderer
.local/renderer/bin/python -m pip install --only-binary=:all: --no-deps -r radar-requirements.txt
.local/renderer/bin/python -m pip check
.local/renderer/bin/python -IB -c 'import playwright.sync_api, bs4, markdownify'
```

Use the complete [pinned package list](../scripts/radar-requirements.txt).
Playwright 1.66.1 declares greenlet as its runtime dependency; check wheel
metadata again before upgrading. Pin the renderer and list in the launcher.
The renderer checks installed versions, not package integrity. Never resolve or
install dependencies during a slot. Run the offline Radar tests from a clean
checkout with this interpreter as well as the normal suite; Markdown fixtures
skip without the optional dependencies.

Before switching, compare API facts, candidate hints, exact benchmark sections,
method PDFs and a no-change replay against reviewed sources. Hints are not
exhaustive: navigation and footer links are excluded. A new layout needs review.
Neither the site build nor release checks require a browser. Keep existing
delivery state and the independent release timer.

The operator extracts limits and standard USD prices from fixed provider pages
for the 15 supported API IDs. Unclear tiers, conflicting rows, a missing source,
a catalog rollback or an individual numeric change greater than twofold holds
the batch. A source format change requires inspection, not guessed values.
`observedOn` (catalog) and `apiCheckedOn` (model facts) date the published
observations, not quiet polls. Neither field changes the manual `checkedOn`.
Only `catalog.json`, `models.json` and rendered Radar HTML are eligible for
an expected-head commit. Refresh pinned scripts after review when their bytes
change on `main`. Source collection and local state are outside the public site.

[Channel delivery](../scripts/radar_delivery.py) compares versions, model IDs
and API terms plus a digest of published score rows to the last confirmed notice.
Pre-score receipts use the unchanged December 24 scores as their reference. No notice for date or client build
metadata alone. Setup requires an explicit baseline, a private channel pin and
an owner-only delivery ledger. A changed digest requires the current `main`
site job to have deployed and verified, the live files to match, and channel
identity and administration checks to pass. One fixed channel, no automatic
retry of a possibly sent message. A pending receipt blocks delivery until the
operator checks the channel and reconciles the ledger. Never reset it as a retry.
Pause the local timer to stop this operator; the release workflow is separate.
If collection fails, only changes already deployed and verified can be announced.
The failed check still needs inspection via scheduler status. Subsequent
successful polls compare net changes, not every intervening version.

## External score refresh

The [benchmark adapter](../scripts/radar_benchmarks.py) maps 30 results for 15
model IDs to eight public provider reports, not to independent Freehand runs.
Each is the linked publisher’s result or comparison, not necessarily its own
measurement. The selected Grok variant is XHigh, never Build Fast. The xAI news URL redirects to `https://spacexsi.com/news/grok-4-7` (verified
December 24); require that exact heading link in the Grok section. Only score
cells may vary. Reviewed section fingerprints cover headers, other cells,
method notes and effort suffixes. Google also requires exact method PDFs.
`benchmarksCheckedOn` dates the published score snapshot, not a daily heartbeat.

At most three scores may change by at most five percentage points each per
batch. These are conservative review limits, not confidence intervals. Missing
rows, moved columns, larger revisions and test or method changes hold the whole
score batch. The slot reports failure; separately verified catalog/API changes
and verified notices may still proceed. A catalog/API failure holds collection.
An unchanged day produces neither a date-only commit nor a digest.

To onboard a report or clear a hold, compare the cited original row, header,
version, effort and methods with the previous sources. Review source access and
reuse terms. Never auto-accept a new fingerprint. Update the fixed selection,
conditions, schema and relevant pins together under review; test a quiet replay,
a changed cell and a method mismatch. Repin the operator after deployment,
including the benchmark module. Never replace delivery history on upgrade.

**First-task suggestion, rule 1.** A single Terminal-Bench 4.0 or 4.1 result
suggests a supervised first exercise: below 40% a single edit, 40% to below
60% one reproducible bug, 60% or more a multi-step trial. These uncalibrated
thresholds are deliberately low-confidence, not a cross-version ranking, success
probability, review-quality prediction or proof of compatibility. No matching
result means no estimate. Never fill missing scores or copy one to a successor.
Reviewed role, read-only and cost constraints take precedence. Only the separate
reviewed studies can change Freehand guidance or routing.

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

For a manual model review:

1. Verify every channel and catalog before advancing their respective dates. Do not
   copy raw catalogs, account data or traces. Review new IDs, field meanings,
   version-specific notes and source changes. Remove probe claims unless the
   exact model and release were independently rechecked that day. A new paid
   call requires its own authorization.
2. Edit `website/radar/latest.json`, `website/radar/freehand.json` and
   `website/radar/models.json` together. Recheck `catalog.json` as well. Recheck each ID, model version,
   pricing tier, units, test version, table column, effort and source link.
   Never carry a score across a model rename or variant without fresh evidence. Update `STUDIES` only with model-specific evidence for the stated
   route. Recheck `COST_CHECKS` against provider billing guidance whenever
   a model ID or fee changes, including the non-interactive path. Keep guidance ungraded
   where evidence is missing. Run `python3 scripts/radar.py --write`.
   The renderer updates the marked HTML block and JSON-LD modification date. Review the page metadata
   separately when editing the page. Never use the renderer for unreviewed text.
3. Run `python3 scripts/radar.py`, `python3 -m unittest discover -s tests -p 'test_radar.py'`
   and `python3 scripts/build_website.py`. Review the diff, links and evidence.
   Neither the normal build nor offline tests run the network check.

Release history is in Git. Delivery is independent of the GitHub release job.
Keep credentials and private receipts out of the public snapshot.
