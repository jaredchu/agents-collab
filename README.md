# Agents Collab

Agents Collab helps you request an independent review from Freehand.
The interactive session gives each reviewer the same frozen change in a
separate session. Claude Code can write or review. Gemini through Antigravity and
Grok through Grok Build can review. The optional CLI backend also supports
experimental FreeHand [writing](docs/guide.md#add-an-experimental-freehand-writer) and
[review](docs/guide.md#add-an-experimental-freehand-reviewer).
The optional CLI also supports a supervised
[Grok writer proposal](docs/cli.md#run-and-complete-an-authenticated-grok-writer-proposal)
with approved ACP file tools, host checks and independent review.
[Writer setup](docs/guide.md#add-an-experimental-grok-build-writer) supports
Grok Build 1.0.106 and 1.0.116 on macOS arm64.

[Quick start](#quick-start) · [Setup guide](docs/guide.md) ·
[Experiments](docs/experiments.md) · [Project website](https://agents-collab.com)

![Codex says, “Team, check the patch.” Claude types and Gemini peers through a magnifying glass. Grok Build lifts a rubber duck, reveals a bug, and says, “The bug was undercover.”](website/assets/agents-collab-undercover-bug.jpg)

> **[Freehand preview · v0.2.0-preview.19](https://github.com/jaredchu/agents-collab/releases/tag/v0.2.0-preview.19)** ·
> [Release notes and downloads](docs/releases/v0.2.0-preview.19.md) ·
> [Changelog](CHANGELOG.md) · [MIT License](LICENSE)

## Quick start

### Freehand

1. Download the [skill ZIP](https://github.com/jaredchu/agents-collab/releases/download/v0.2.0-preview.19/agents-collab-skill.zip) and
   [release checksums](https://github.com/jaredchu/agents-collab/releases/download/v0.2.0-preview.19/SHA256SUMS). Follow the
   [Freehand setup](docs/guide.md#freehand-setup) to verify and copy the skill
   into `.agents/skills/agents-collab` in a trusted project. Check `freehand skills`.
2. Keep your existing profile or create one with Python 3.9+ from the project root:

   ```sh
   python3 .agents/skills/agents-collab/scripts/setup_profile.py
   python3 -B .agents/skills/agents-collab/scripts/backend.py status
   ```

   Keep the current lead as writer. For manual records, choose one `claude-cli`
   reviewer with existing authorized access. A separate Freehand reviewer needs
   the [matching preview.19 CLI](docs/cli.md#optional-backend-installation).
   Use CLI `0.1.12` and verify `finding_identity: 1` and the selected transport.
   Do not reuse CLI `0.1.11` from preview.15 or preview.16, or either
   `0.1.10` archive from preview.13 or preview.14. Grok proposal retry
   requires `grok_proposal_retry: 1`.
3. Start a fresh Freehand session. Name the change and ask explicitly:

   ```text
   Read the agents-collab skill and request an independent review of docs/proposal.md using my profile. Report findings without editing the project.
   ```

A review can deliver useful findings without approving a change. With CLI
records, `changes_required` prevents completion. Report the findings and
preserve the record; a review-only request does not authorize repairs.
The [Freehand lead example](skills/agents-collab/references/backend.md#initial-cycle)
includes the optional `claude-dispatch --packet-only` controls for reviewers.

The lead is not its own independent reviewer. Delegated writing and the
[scheduled helper](skills/agents-collab/references/scheduled-worker.md) remain
experimental. The skill supplies no runner or permission policy.

### Published Codex beta

The earlier [preview.13 beta](https://github.com/jaredchu/agents-collab/releases/tag/v0.2.0-preview.13) covered explicit review in Codex CLI
on macOS arm64 with manual records and one configured Claude CLI reviewer.
[Earlier setup](docs/guide.md#one-command-for-codex) ·
[Qualification](docs/guide.md#explicit-review-beta) ·
[Effort migration from before preview.1](docs/releases/v0.2.0-preview.1.md#profile-migration) ·
[Report a problem](https://github.com/jaredchu/agents-collab/issues)

## Evaluation and limits

[Finding the bug isn’t enough: Opus 5.6 in code review](evals/opus-56-review/2026-12-22/results.md)
compares what two reviewers caught with what the CLI could import unchanged.

The goal is dependable implicit activation for appropriate teamwork. The
[public routing gate](evals/automatic-routing/2026-11-09/report.md) missed both
required collaboration routes on ordinary prompts. Explicit invocation matched
all three expected routes in that small diagnostic, including staying solo for
routine work. The prompts omitted model names. Use explicit invocation for
this preview. The [draft activation study](docs/plans/implicit-activation-study.md)
describes the proposed next measurement. Method review passed for the earlier
draft. The proposed 18 runs still require approval and preregistration.

A [completed six-task quality pilot](evals/quality/2026-11-09/report.md)
found a reproduced regression corrected by both independent-review paths and
missed by self-check. No quality advantage over matched manual coordination was
established for the skill. Review-versus-self-check thresholds are sensitive to
an existing test failure supplying a second initially material draft; the report
preserves the primary counts, sensitivity and recovered grading receipts.

## What it is

`skills/agents-collab/` is an agent skill: Markdown instructions, a reference
contract, inert templates, configuration helpers, an optional CLI adapter and
installer, and a copy of the MIT `LICENSE`. It helps the lead assistant session:

- choose a writer and independent reviewers from a **personal profile** kept
  outside every project (`~/.config/agents-collab/profile.json`);
- send reviewers a neutral packet and the same frozen artifact, not the writer's
  conversation or each other's first findings;
- cap review rounds, record dispositions, and keep execution records in a
  **private records directory** rather than in project documentation;
- hand only durable outcomes (decisions, verified behavior, risks, remaining
  work) back to the project.

The optional [Rust CLI backend](docs/cli.md) records local handoffs and immutable
packets. Install its separately packaged executable and explicitly enable it;
installing the skill alone keeps the manual workflow. Backend preferences live
in `~/.config/agents-collab/backend.json`, leaving `profile.json` unchanged.
The CLI dispatches no models. Explicit owner-approved [quota continuations](skills/agents-collab/references/backend.md#quota-aware-continuation)
retain the same unfinished stage and history without changing profile defaults.
Support is currently limited to macOS arm64 and
local APFS; see [installation and use](docs/cli.md#optional-backend-installation).

## What it is not

Read these before relying on it:

- **Host-led collaboration.** The lead follows the workflow and dispatches models.
  The manual path has no executable lifecycle enforcement. The optional Rust
  backend adds local snapshots, packets and structural gates; it supplies no
  automatic dispatcher, deadline supervisor or model/authority attestation.
- **Host capabilities.** Only hosts with native delegation can use `codex-native`.
  Other worker routes include Claude CLI and packet-only [Antigravity](docs/guide.md#add-an-antigravity-reviewer)
  and [Grok Build](docs/guide.md#add-a-grok-build-reviewer) reviews.
  [Migrate existing Cursor profiles](docs/guide.md#migrate-an-existing-cursor-profile).
  A Freehand host cannot substitute a CLI worker for a frozen native reviewer.
- **Accepted effort is not attested effort.** An interface accepting a requested
  model or reasoning level differs from runtime attestation. A model's claim
  about itself is not evidence.
- **Fresh context is not isolation.** A fresh reviewer session with a controlled
  packet is not filesystem isolation.
- **Advisory time is a target.** An advisory overrun is recorded and reported,
  not a reason to stop work by itself; a required deadline needs a real
  supervisor, which the record-only CLI cannot provide. See
  [assignment timing](skills/agents-collab/references/configuration.md#assignment-timing).
- **The validator checks structure only.** It does not check that a model exists,
  that you can access it, that a reasoning level is supported, permissions, or
  where records actually resolve. A profile made by the setup wizard carries the
  same limits.
- **Small evidence.** Two five-task pilots by one owner gave mixed results and did
  not meet their coordination-benefit thresholds. See
  [experiments](docs/experiments.md). No general productivity, quality or cost
  claim follows.


## Repository map

| Path | Purpose |
| --- | --- |
| [`skills/agents-collab/`](skills/agents-collab/SKILL.md) | Workflow files, configuration/backend helpers and `LICENSE` |
| [`LICENSE`](LICENSE) | MIT License for the repository |
| [`docs/guide.md`](docs/guide.md) | Installation, profile setup, invocation and limits |
| [`docs/model-reference.md`](docs/model-reference.md) | Model specifications, benchmark evidence and routing priorities |
| [`docs/examples/`](docs/examples/writer-review.profile.example.json) | Illustrative profile with deliberate placeholders |
| [`docs/research.md`](docs/research.md) | Sanitized research notes |
| [`docs/experiments.md`](docs/experiments.md) | Validation, earlier pilots and the public routing gate |
| [`docs/history.md`](docs/history.md) | How the project emerged |
| [`Rust CLI prototype`](docs/cli.md) | Source-only local records and packets; commands, checks and limits |
| [`Rust CLI prototype plan`](docs/plans/rust-cli-prototype.md) | Retained original proposal, acceptance scope and implementation status |
| [`Implicit-activation study`](docs/plans/implicit-activation-study.md) | Draft protocol for the next activation measurement; not executed |
| [`docs/project-context.md`](docs/project-context.md) | Current facts, limits and progress |
| [`CONTRIBUTING.md`](CONTRIBUTING.md) | Contribution and evidence guidelines |
| `tests/` | Unit and repository checks, including optional integration fixtures |
| `website/`, `scripts/build_website.py` | Static website sources and build |

## Checks

The basic checks run with Python 3.9+ and the standard library, without
network access, credentials or model calls. Some tests skip without their
prerequisites, including two Radar HTML conversion fixtures. For a run with
no skips, follow the [local regression gate](docs/cli.md#local-regression-gate).

```sh
python3 -m unittest discover -s tests -v
python3 scripts/build_website.py   # writes dist/ only
```

The separate Rust crate has additional dependencies and checks described in
[CLI build and checks](docs/cli.md#build-and-checks). The
[regression gate](docs/cli.md#local-regression-gate), `scripts/check_cli.py`,
runs the Rust checks and the full Python suite against a freshly built binary
from a clean pinned commit. The [CLI checks workflow](.github/workflows/check-cli.yml)
runs the same gate on macOS arm64 for pull requests and pushes to `main`.

Tests create temporary files in the system temporary area. Results are reported
by whoever runs them; this README does not pre-claim a pass count.

## Website

`website/` is buildless HTML, CSS and a small optional script. Pages are readable
without JavaScript. The build copies it to `dist/`, adds a reproducible zip of the
curated package files (including `LICENSE`) with SHA-256 sums, and checks internal
links.

The production site is hosted directly on Cloudflare Pages. The
[deployment workflow](.github/workflows/deploy-site.yml) runs portable source
checks and builds the site on pull requests and pushes to `main`. A successful
`main` run deploys that same checked build with Wrangler; pull requests never
run the deployment step. A manual main-branch workflow run is also available.
Immediately before deployment, the workflow checks canonical `main` and skips
outdated commits; a failed lookup stops the run. It repeats the check before live
verification and skips it if `main` advanced during deployment. For a current
run it compares all public build files with their HTTPS responses, including
downloads and the custom 404 response. Persistent differences fail the workflow
after bounded retries.
Deployment uses the repository secrets `CLOUDFLARE_API_TOKEN` (account-scoped Pages
Write only) and `CLOUDFLARE_ACCOUNT_ID`; no DNS credential belongs in CI.

### Release download verification

Publish the GitHub release before promoting its ZIP link on the homepage.
On a `main` push that changes the advertised ZIP tag, the workflow checks
that the published GitHub asset matches the build **before** deploying.
After deployment and the second freshness check it purges only
`/downloads/agents-collab-skill.zip` and `/downloads/SHA256SUMS` on
`agents-collab.com`. Cloudflare must confirm success. One unconditional
stable ZIP download must then return HTTP 200 and match the release SHA-256.
The usual site comparison still checks the manifest but does not retry the ZIP.

Before promoting a release, configure `CLOUDFLARE_ZONE_ID` and a separate
`CLOUDFLARE_PURGE_TOKEN` as repository secrets. Limit the token to Cache Purge
on this zone only; do not broaden the Pages token. A post-deploy failure
leaves the deployment in place. The remaining site checks still run, but
the workflow fails.

**Recover or revert a failed or superseded promotion promptly.** Detection
compares the tags before and after a push, not the last successful deployment.
A later same-tag push or ordinary Radar run can publish the unverified link.
These runs check the site against its build, not against the GitHub release.

For recovery, run **Site checks and deploy** on current `main` with
`verify_release` enabled. This redeploys only if the package still matches
the advertised release. Otherwise restore the matching package or publish
and promote a new release. Ordinary manual and Radar runs leave the option
off. Keep the manual two-download check until a qualifying live release
passes the automated check.

### Radar

[Agents Radar](https://agents-collab.com/radar/) checks six CLI release channels
daily. The [release workflow](.github/workflows/radar.yml) publishes changed
versions through the same site deployment. A separate operator checks supported
catalogs, API terms and selected external coding benchmarks. Telegram notices require
verified deployment. Estimated first tasks are not tested role recommendations. [Sources and recovery](docs/radar.md#automatic-release-publication)

The site exposes canonical metadata, structured project/page data, a sitemap,
robots file and compact `llms.txt`/JSON navigation maps. These improve discovery
and clarity without promising search rankings or AI citations.

## License

Agents Collab is licensed under the [MIT License](LICENSE), copyright 2026
Jared Chu. The skill package carries an identical copy,
[`skills/agents-collab/LICENSE`](skills/agents-collab/LICENSE), so the notice
travels with every installation and with the website download. When the license
was added, that copy was the only package addition and the eight original
workflow files were unchanged; the setup wizard was added later. The license
covers the code and text; it does not change the experimental status or the
evidence limits above. The license is also available at
https://github.com/jaredchu/agents-collab/blob/main/LICENSE.
