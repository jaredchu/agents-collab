# Project context

## Purpose

Agents Collab is an experimental skill for configured model collaboration and
independent review. The [public journal](https://agents-collab.com) describes
the design and experiments. [Project history](history.md)

The owner-confirmed product target is dependable implicit activation for
appropriate teamwork. The [public routing gate](../evals/automatic-routing/2026-11-09/report.md)
missed both required collaboration routes on ordinary prompts. Separate
explicit-invocation diagnostics matched all three expected routes. Explicit
invocation remains the supported fallback.

## Boundaries

- The MIT-licensed [skill package](../skills/agents-collab/SKILL.md)
  includes the profile wizard, workflow and optional backend helpers. The
  workflow targets a Codex lead, with Claude CLI and packet-only Antigravity
  and Cursor CLI reviewer transports. Other leads need validation.
  [License](../LICENSE) · [Installation](guide.md)
- The optional Rust backend records sealed packets, reviews and task state.
  The host owns dispatch, worker supervision, deadline enforcement and receipt
  reconciliation. Interface-accepted effort does not attest runtime effort,
  and a fresh session does not establish filesystem isolation.
  [Backend scope and limits](cli.md#storage-and-failure-limits)
- Publish sanitized summaries with their provenance and limitations. Keep
  profiles, credentials, raw traces and client details private.
  [Project rules](../AGENTS.md) · [Evidence policy](../CONTRIBUTING.md)
- The project keeps analytics injection disabled on the static public site.
  [Site verification](verification-history.md#analytics-injection-disabled-11-november-2026)

## Current status

### Current overview

Routine work defaults to solo. A compatible backend can explicitly opt a
routine task into independent review. The workflow binds the writer's receipt
and reviewer verdict to the same final artifact. One fresh isolated install
completed this path with a passing independent review and a verified format 6
record. [Explicit opt-in workflow](../skills/agents-collab/references/backend.md#explicit-opt-in-for-routine-tasks)

The unreleased profile accepts [named writer recipes](../skills/agents-collab/references/configuration.md#writer-recipes)
with ordered delegated candidates and an optional run-level effort request.
The host checks availability before launch. An interrupted Claude writer can
hand off to the next configured Codex writer through the existing recorded
continuation, retaining the original slot, deadline and partial work. The
feature requires a compatible CLI build when executable records are enabled.

### v0.2.0-preview.1 experimental prerelease

The [v0.2.0-preview.1 prerelease](https://github.com/jaredchu/agents-collab/releases/tag/v0.2.0-preview.1)
adds [opt-in automatic effort for delegates](../skills/agents-collab/references/configuration.md#opt-in-automatic-effort).
The rule selects Medium for writing or reviewing one exact scoped file matching
the sealed source and High for broader assignments. Delegates can inherit the
active lead's captured level or use `interface-default` to keep their interface's
setting. The preview pairs the updated skill with the existing optional v0.1.1
backend. [Migration and downloads](releases/v0.2.0-preview.1.md)

<a name="unreleased-antigravity-and-cursor-reviewer-transports"></a>

### Antigravity and Cursor reviewer transports

The [v0.2.0-preview.2 experimental prerelease](releases/v0.2.0-preview.2.md)
pairs these transports with the optional v0.1.2 macOS arm64 backend.
Profiles can select packet-only reviewers through Antigravity and Cursor CLI.
Antigravity review requires the CLI backend, and manual mode blocks it.
A synthetic review pair using native Astra and Antigravity CLI 1.5.19 returned
two passing terminal reviews on the same frozen packet. In a separate paired
check, Antigravity returned an importable review and Cursor acknowledged the
selected model and exact packet.
Cursor's account quota blocked that turn, so the original paired record is
unfinished. Offline checks cover Cursor's renderer and result import.

On 30 November 2026, a separate single-file synthetic review completed using
the installed preview.2 skill, backend v0.1.2 and Cursor CLI 2026.11.22-e9042b2
on Plus. Cursor echoed the 4,228-byte message byte-for-byte and returned one
successful terminal result for the same session with exit 0. The host
reconciled Cursor's `Grok 4.7` display label with the requested
`grok-4.7-medium` and the fixed Medium setting on Plus. The original terminal
JSON imported with structural validation and a `pass` verdict. No tools were
observed in the Cursor stream, and the host's three local fixture checks passed.
[Cursor's documented Plus settings](https://cursor.com/docs/models/grok-4-7#effort-levels)

In a later three-case synthetic pilot, two Cursor terminal results prepended
assistant narration to the review JSON. The unchanged v0.1.2 parser rejected
both, and a private replay recovered the trailing objects while preserving
the original bytes and rejections. The unreleased helper now handles this
framing at import for the registered output of a completed Cursor invocation
with exit code 0 and matching review identities. The helper records the
recovery in its private workflow receipt. [Cursor output format](https://cursor.com/docs/cli/reference/output-format)

Review quality, runtime reasoning and filesystem isolation remain unmeasured.

Later checks with Antigravity CLI 1.5.20 found three problems, now repaired
in source with offline regression tests.
The CLI dropped 265,249 bytes of a 456,827-byte prompt and still reported
success with a valid pass. A single end marker can't detect a dropped start
or middle when the tail survives. Antigravity messages now carry numbered
checkpoints after the sealed packet and between source files, plus the final
end marker. Inside the packet and each file, witnesses are at most 32 KiB
apart even when a single line is longer. Import refuses a result unless it
echoes every one exactly once. Availability is sampled: a deletion entirely
between two witnesses can go undetected, and the witnesses do not show that
the reviewer understood the content. Hosts must block a packet that may
exceed usable capacity.
An Antigravity-only backend fixture with the same 0.1.2 version passed the old
version probe, then rejected Cursor after host traces existed. `start` now
checks a read-only capability probe for every external transport in the
profile before creating state. agy also warned that `--mode plan` has no effect
with slash commands disabled, so the arguments omit it and rely on the strict
per-run tool policy and denials. A live agy 1.5.20 run on a 161,175-byte
packet, before the checkpoints were added, acknowledged the strict policy and
emitted no ignored-mode warning. The reviewer reported reading all six repair
files in full and the end marker. That reading claim is its own report.
A later live agy 1.5.20 follow-up used the first checkpoint revision on a
172,309-byte packet with the strict settings. The reviewer echoed all nine
witnesses, reported reading all six files and the full change map in full,
and stderr stayed quiet. Review then found that this revision placed
checkpoints only at line breaks, and the sealed packet renders the
instructions and change map as one line. A lead reproduction removed 50,000
bytes inside a 100,000-character instructions line, kept all seven
witnesses, and import accepted the result. Checkpoints now split long lines
at byte intervals. Offline tests cover single-line instructions and source.
A live agy 1.5.20 run on a 179,976-byte packet then checked this revision with
the strict settings. stderr stayed quiet, and the reviewer reported all six
frozen files and the full change map visible and echoed all nine witnesses.
Import accepted the result after its finding IDs were adapted. That review
found that the documented manual procedure could still send an ordinary,
unwitnessed packet to Antigravity. Antigravity review now requires CLI
records. The procedure blocks a manual-mode assignment before any packet is
written or `agy` runs, and manual `status` reports `antigravity-cli` as
blocked. Other manual reviews stay available. Offline tests check the status
output, the refused renderer and the procedure text. They do not observe a
host following that procedure.
On commit 6374fa4, `observe --state launching` recorded launch intent for a
prepared Antigravity reviewer whose inherited lead effort conflicted with the
model slug's effort suffix. `agy-dispatch` then refused it, and no worker was
launched. The source now runs the same launch-argument check first, so the
mismatch is refused before any launch intent or effort resolution is
recorded. The offline suite passed. A synthetic check against the real backend
verified that a rejected request keeps the assignment prepared at the same
revision and a matching request still renders.
The guide now requires an enabled backend whose capability probe lists
`antigravity-cli`.
[Antigravity profile setup](guide.md#add-an-antigravity-reviewer) ·
[Cursor profile setup](guide.md#add-a-cursor-reviewer)

### v0.1.1 release

The [v0.1.1 experimental release](https://github.com/jaredchu/agents-collab/releases/tag/v0.1.1)
was published on 23 November 2026. It pairs the skill with an optional macOS
arm64 CLI for local APFS storage. The release adds checks for private record and
host storage, revalidates saved output paths, and prepares Claude CLI review
messages from sealed packets.
The Rust engine and supported record formats are unchanged from v0.1.0.
Published archives matched their checksums. [Release checks](verification-history.md#v011-release-23-november-2026) ·
[Release notes](releases/v0.1.1.md)

## Evidence and limits

- Two early five-task pilots missed their coordination-benefit thresholds.
  [Earlier pilots](experiments.md#earlier-private-pilots)
- The quality pilot's primary results favored review on its frozen cases.
  The sensitivity analysis left too few material drafts for a robust result.
  The CLI usefulness comparison was inconclusive.
  [Quality report](../evals/quality/2026-11-09/report.md) ·
  [CLI comparison](experiments.md#4-same-skill-with-and-without-the-rust-cli)
- A [matched review-effort pilot](experiments.md#5-matched-review-effort-pilot)
  found all three synthetic defects in both arms, with lower total time and
  output tokens for the bounded cases under the rule. Three duplicate finding
  IDs blocked imports. A [ten-case follow-up](experiments.md#6-harder-matched-review-effort-trial)
  found all eleven seeds in both arms, and all twenty original responses
  imported with assignment-prefixed IDs. The trials informed the opt-in rule.
- A [six-case matched Opus writer trial](experiments.md#7-matched-opus-writer-effort-trial)
  passed all 24 checks in each arm on the first attempt. The automatic arm
  used 9.4% less summed writer time on four one-file cases. The result supports
  local opt-in use on similar tasks.
- Routing detection, structural validation and release checks measure
  different outcomes. The completed checks do not establish general
  productivity gains or dependable implicit activation. Raw trial evidence
  is private, which limits independent auditing.
  [Verification history](verification-history.md)

## Progress

- [x] Publish and verify the [experimental skill and optional CLI](releases/v0.1.1.md).
- [x] Implement and package the [effort policy preview](releases/v0.2.0-preview.1.md).
- [x] Verify the [Antigravity reviewer transport](#antigravity-and-cursor-reviewer-transports)
  alongside a native reviewer on the same sealed packet.
- [x] Publish the [v0.2.0-preview.2 experimental prerelease](releases/v0.2.0-preview.2.md)
  with CLI v0.1.2 for macOS arm64.
- [x] Complete one [live Cursor review and result import](#antigravity-and-cursor-reviewer-transports)
  on a synthetic change.
- [x] Check the strict policy, `--mode` removal and end marker of the
  [transport repairs](#antigravity-and-cursor-reviewer-transports)
  in a live agy 1.5.20 run.
- [x] Check the first, line-based position checkpoints in a live agy 1.5.20
  follow-up.
- [x] Rerun a live Antigravity review with a rebuilt backend to check the
  byte-interval position checkpoints.
- [x] Block manual-mode Antigravity review in the canonical procedure and
  status output.
- [x] Run the [initial routing gate](../evals/automatic-routing/2026-11-09/report.md).
  The gate failed, so all 36 planned comparison runs stayed unstarted.
- [x] Build the [Rust subscription-status CLI](plans/live-subscription-status-cli.md).
  The source build passed offline checks and returned complete coverage across
  all four installed CLIs. [Verification](tickets/subscription-status-verification.md)
- [ ] Reconcile current source and prior exploratory exposure before freezing and
  preregistering the proposed 18-run implicit-activation study. Earlier method
  review applies to the prior draft. Execution still requires owner approval
  and supervised launches. [Draft study](plans/implicit-activation-study.md)
- [ ] Establish dependable implicit activation before running a new effectiveness
  comparison.

## Documents

| Document | Role |
| --- | --- |
| [README](../README.md) and [guide](guide.md) | Status, installation, profiles and invocation |
| [Model reference](model-reference.md) | Published model capabilities and evaluation results, [supported transport inputs and tools](model-reference.md#agents-collab-transport-capabilities), and routing guidance |
| [Changelog](../CHANGELOG.md) | Version history, release notes and migration |
| [Research](research.md) and [experiments](experiments.md) | Design evidence, pilot outcomes and limits |
| [History](history.md) and [verification history](verification-history.md) | Project origins and dated implementation evidence |
| [Rust CLI guide](cli.md) and [original prototype plan](plans/rust-cli-prototype.md) | Current backend contract and retained design rationale |
| [Contributing](../CONTRIBUTING.md) | Contribution and evidence rules |
