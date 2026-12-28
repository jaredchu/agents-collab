# Project context

## Purpose

On December 15, 2026, the owner selected interactive Freehand as the primary
lead for [explicit review of existing changes](guide.md#freehand-setup).
[Preview.14](releases/v0.2.0-preview.14.md) was published on December 16 with
that workflow. Other leads are best effort. The earlier preview.13 beta used
Codex CLI, manual records and one Claude CLI reviewer on macOS arm64.
The public journal describes the design
and experiments. [Public journal](https://agents-collab.com) ·
[Source repository](https://github.com/jaredchu/agents-collab) · [Project history](history.md)

On 2026-12-08 the owner approved the earlier description, “Agents Collab is a
Codex skill for delegating coding work and getting independent reviews across
providers,” after two independent wording reviews. This describes the earlier
release rather than current development. [README](../README.md) · [Homepage source](../website/index.html)

The owner-confirmed product target is dependable implicit activation for
appropriate teamwork. The [public routing gate](../evals/automatic-routing/2026-11-09/report.md)
missed both required collaboration routes on ordinary prompts. Separate
explicit-invocation diagnostics matched all three expected routes. Explicit
invocation remains the supported fallback.

## Boundaries

- The MIT-licensed [skill package](../skills/agents-collab/SKILL.md)
  includes the profile wizard, workflow and optional backend helpers. The
  interactive lead is Freehand. Claude CLI can write or review. Antigravity
  and Grok Build support packet-only review. Their separate experimental
  writer transports require explicit selection and supervision. Cursor records remain readable,
  but active dispatch is retired. Native Codex assignments require native delegation tools.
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

### Preview.19 prerelease (December 28)

[Preview.19](releases/v0.2.0-preview.19.md) updates the skill and retains the
preview.18 CLI `0.1.12` archive. No profile migration is needed. Use the
[current ZIP instructions](guide.md#from-the-release-zip), not the preview.18
checksum in the tagged guide.

The [initial cycle](../skills/agents-collab/references/backend.md#initial-cycle)
uses the lead session and one configured Claude reviewer, not native delegation.
The old command string failed in default zsh (exit 127); the shell function
preserved arguments in Bash and zsh. A delivered `changes_required` review
still blocks completion. The review does not authorize repairs.

Claude Code 2.1.358 still listed built-in tools in safe mode, as in the
[earlier check](tickets/transport-08-release-regression.md#december-16-claude-packet-only-controls).
For packet-only review, the [skill adapter](../skills/agents-collab/references/review-protocol.md#fresh-claude-cli-review)
now renders the additional controls on explicit request. Keep checking the
startup event and stream. Reconsider the extra flags only if supported clients
provide equivalent controls without them, including no session persistence.

One isolated Freehand 0.2.0 exercise on macOS arm64 used the candidate adapter
and CLI 0.1.12. A Claude reviewer flagged joined shell arguments and inadequate
tests. The lead reproduced the failure, repaired both files and checked five
cases in each shell. The follow-up passed. Both fresh processes reported empty
tool, skill and MCP inventories, with no observed tool use. A separate host
process recovered and imported the original responses without a relaunch.
This was not worker termination, a filesystem isolation test or a measured
workflow speedup. Keep the [earlier shorter-guide decision](#shorter-lead-guide-trial-december-21-not-adopted).

### Release download verification (December 27)

The [site workflow](../.github/workflows/deploy-site.yml) now checks a change
to the homepage release ZIP tag against the published GitHub asset. After a
current `main` deployment it requires a targeted two-file purge and one
matching full ZIP download. Ordinary site builds still compare the checked
files. [Setup and recovery](../README.md#release-download-verification)
cover the separate purge credential and manual release recheck. Implementation
is not live validation: keep the two-download manual check until a qualifying
release records purge success and matching expected and observed digests.

### Preview.18 prerelease (December 25)

[Preview.18](releases/v0.2.0-preview.18.md) updates the skill and retains the
exact preview.17 CLI archive. Use the [current guide](guide.md#freehand-setup);
the source tag still pins the preview.17 ZIP.

The [1.6.4 single-turn control](tickets/transport-02-antigravity-review.md#december-25-single-turn-control)
and [two- and four-turn checks](tickets/transport-03-antigravity-chunks.md#december-25-client-recheck)
cover packet-only review, not writing. The adapter checks chunk compatibility
before launch intent and again at dispatch. The skill includes the shorter
Freehand trigger and [dual credit](../skills/agents-collab/references/commit-attribution.md#codex-models-in-freehand).
CLI 0.1.12 and existing profiles need no migration.

The [CLI checks workflow](../.github/workflows/check-cli.yml) now requests the
[conversion dependencies](cli.md#local-regression-gate) before the offline
gate. A clean Python 3.14 environment skipped both Radar HTML conversion
fixtures without them. This was a local reproduction; the earlier hosted job
had no runner and did not reach the tests. The subsequent [hosted gate](https://github.com/jaredchu/agents-collab/actions/runs/51710751581)
passed the new dependency step and no-skip suite on the reviewed PR head.

### Agents Radar (December 28)

The [source audit](radar.md) and [static snapshot](../website/radar/latest.json)
cover five clients and 20 entries, including Fable 5.2. [Freehand guidance](../website/radar/freehand.json)
separates direct use from external review. [Model facts](../website/radar/models.json)
add source-linked API limits, prices and coding scores for 15 of 16 distinct
IDs. Grok Build Fast has no separate verified figures in this snapshot. The two-model editorial limit is
retired. Claude Code latest and stable are distinct channels.
Model listings, provider documentation and short probes are separate evidence.
The [release workflow](../.github/workflows/radar.yml) targets 00:00 UTC daily.
The six-channel release date is separate from manual model review. See
[deployment checks and recovery](radar.md#automatic-release-publication).
A [separate operator](radar.md#catalog-and-api-operator) checks five catalog
sources and API terms for 15 supported IDs, with an at-most-once Telegram
digest after verified deployment. [Observed IDs](../website/radar/catalog.json)
are distinct from tested recommendations. Unknown families, account access,
changed benchmark methods and billing changes outside supported formats need review.
The [reviewed Mythos hint](radar.md#catalog-and-api-operator) is suppressed in
source only while the reviewed index evidence matches and the Claude Code
configuration guide has no mention. No Mythos listing or access claim.
[External scores](radar.md#external-score-refresh) refresh 30 mapped observations
across eight provider reports. Provisional first-task suggestions are low-confidence
estimates, separate from measured performance and reviewed Freehand roles.
The operator source uses [isolated Playwright extraction](radar.md#catalog-and-api-operator)
for public pages. This source change does not establish local timer cutover.
Check deployment, observation and delivery independently.

### Preview.17 prerelease

[Preview.17](releases/v0.2.0-preview.17.md) pairs the skill with macOS
arm64 CLI `0.1.12`. The installation links in that source tag still point
to preview.16. Use the [current guide](guide.md#freehand-setup). Keep a
compatible reader after recording a retry; older CLIs cannot replay it.

The [interrupted proposal check](tickets/transport-06-grok-build-writer.md#proposal-timeout-and-retry)
led to a bounded proposal timer and one explicit, authority-approved retry
before any file work. The CLI must advertise `grok_proposal_retry: 1`.
Offline replay does not establish live retry reliability. This is not a
preview.16 capability or general authorization to repeat a model request.

### Preview.16 prerelease

The [December 20 two-file check](tickets/transport-06-grok-build-writer.md#december-20-grok-build-10116)
adds Grok Build 1.0.116 alongside 1.0.106 on macOS arm64. The ACP launch
no longer preapproves edits. The directed repair passed 986 checks and
independent review. Interruption was exercised separately without provider
access. [Preview.16](releases/v0.2.0-preview.16.md) changed the skill ZIP but
retained the exact preview.15 CLI archive. The tagged installation guide
still pins the preview.15 skill. See the [current setup guide](guide.md#freehand-setup)
and [Grok writer prerequisites](guide.md#add-an-experimental-grok-build-writer).
Require the same client version throughout each supervised run.

### Preview.15 prerelease

[Preview.15](releases/v0.2.0-preview.15.md) shipped on December 18 for explicit
review from interactive Freehand. Use the [current setup guide](guide.md#freehand-setup)
for newer installations. Preview.15 shipped CLI `0.1.11`. Its tagged
setup guide still points to preview.14. The new CLI archive name distinguishes
it from both `0.1.10` downloads. [Verification and open limits](tickets/transport-08-release-regression.md#december-18-preview15-publication)

### Preview.14 prerelease

The [preview.14 prerelease](https://github.com/jaredchu/agents-collab/releases/tag/v0.2.0-preview.14) targets the [verified commit](https://github.com/jaredchu/agents-collab/commit/e99e89f532ad152f6e737517e97627710b3479c6).
The pinned gate passed all 690 offline tests. The release-mode build and
anonymous downloads matched the tested 26-file skill ZIP and remapped
macOS arm64 CLI. Both preview.13 and preview.14 report CLI 0.1.10; use
the matching archive and check capabilities. [Verification and open limits](tickets/transport-08-release-regression.md#december-16-preview14-publication)

[Cursor retirement](tickets/transport-07-remove-cursor.md#december-16-prerelease-checks)
shipped in this prerelease. Publication did not itself change `main` or
deploy the site. [PR #11](https://github.com/jaredchu/agents-collab/pull/11)
merged on December 17; all 21 live responses matched the checked build.
The latest stable release remained v0.1.1. Explicit review is not evidence
of reliable automatic activation, writer isolation or unattended execution.

The [Experiments page](https://agents-collab.com/experiments/#matched-effort)
summarizes the matched Opus review and writer trials on synthetic fixtures.
The [Antigravity transport note](https://agents-collab.com/experiments/#neon-import)
records the preview.8 fixture in which Neon found the planted defect but the
CLI refused import because the saved session lacked the evidence to verify it.
[Matched trials](experiments.md#5-matched-review-effort-pilot) ·
[Transport verification](verification-history.md#observed-neon-import-boundary-on-preview8)

### Finding ID diagnostics (preview.15)

The CLI now explains the [finding ID syntax](cli.md#finding-identity) instead
of reporting a project or task error for IDs such as `finding.1`. The
[skill reference](../skills/agents-collab/references/backend.md#finding-identity)
now gives valid and invalid examples for both schemas. Validation and
reviewer prompts are unchanged. Offline imports for both review schemas
preserved rejected bytes and accepted state. Synthetic records with old and
new errors verified on the previous and updated CLI builds.
[Regression tests](../cli/tests/finding_identity.rs)

### Scheduled worker host (experimental)

The [optional host helper](../skills/agents-collab/references/scheduled-worker.md)
uses the existing CLI record and a separately authorized runner for one
packet-only proposal or independent review. No runner or policy is distributed.
[Offline tests](../tests/test_scheduled_worker.py) use synthetic workers only;
they do not qualify a live client, isolation or unattended execution. Interactive
review requirements and the record engine's timing limits remain unchanged.

### Freehand discovery check (December 21, local source)

Freehand 0.1.6 normalizes whitespace and shows 500 characters per skill at
startup. Preview.17's 663-character description cut off the attribution cue.
The 414-character candidate keeps the triggers and drops the provider list.
Only `SKILL.md` changed in the candidate skill archive. Recheck the length
budget against the actual startup context when the client changes.

Ten fresh macOS arm64 Freehand CLI sessions used matched trusted disposable
projects, one per prompt per version. All five candidate starts showed the
whole description; all five baseline starts clipped it. Both versions routed
all five prompts as expected: a typo edit stayed solo, commit credit used the
reference without dispatch, and planning a shared refactor or a one-line
privacy fix consulted the profile. The privacy fix required review. Neither
planning prompt authorized implementation. Each independent review request
used a separate tool-free Claude CLI session with manual records; both caught
lost duplicates in the same patch.

The fixture restricted shell access. Some output attempts failed in both
arms and recovered within the same sessions. This small check establishes
visibility, not a routing improvement, reliable automatic activation or a
speed comparison. The published package is unchanged.

### Shorter lead guide trial (December 21, not adopted)

Keep the local discovery candidate above as the baseline. A disposable variant
put the solo exit first in `SKILL.md` and showed a Freehand writer with a
configured Claude reviewer in `references/backend.md`. Both changes were tested
together. Both versions used the same 414-character description. Each planning
prompt requested no dispatch and ran once per version in fresh Freehand 0.1.6
CLI sessions. The variant delivered fewer estimated instruction bytes in
**one of three** cases. The metric and two-case minimum were set before testing:
count the startup entry plus nonblank skill and reference lines matched in tool
output, including repeats.

| Planning task | Baseline | Variant |
| --- | ---: | ---: |
| Shared refactor | 29,286 | 31,489 |
| Production log privacy | 29,598 | 38,727 |
| Approval boundary | 45,552 | 34,241 |

More matched reference output outweighed the shorter skill body on two
prompts. Both groups recovered from blocked shell reads within the same
sessions. This estimate measures neither general reliability nor model token
use. A next trial could separate routing guidance from dispatch details.

Separately, a current-session writer exercised both packages on the same
synthetic three-file ledger fixture. In each version the reviewer caught a
planted failure to trim account names. An independent assertion failed before
the repair and passed afterward; both follow-up reviews and both clean controls
passed. The variant also passed a configured non-Claude review and a paired
review. After one paired import completion stayed blocked. A new coordinator
process retained that receipt and imported the other original result without
redispatch. This tested coordinator handoff, not worker termination. These
host-driven checks do not demonstrate implicit activation or delegated writing.

### Freehand lead checks

The preview.15 [profile wizard](guide.md#interactive-setup-recommended) labels transport
requirements before selection. Manual review from Freehand uses `claude-cli`;
a separate Freehand reviewer still needs explicit profile configuration and
CLI records. The wizard does not probe the backend or change routing defaults.

On December 15, 2026 the maintainer selected interactive Freehand for explicit
review of existing changes. The earlier manual pilot used the preview.13
package with explicit authorization and a separate Claude CLI reviewer per
case. A fresh Freehand lead reused both results without redispatch.

On macOS arm64, Freehand 0.1.5 listed the candidate skill in a trusted test
project and ignored it before trust. The coordinating session used the packaged
adapter, a compatible local backend and two new, packet-only `freehand-cli`
reviewer sessions. Both reviews imported on the first attempt with zero tool
calls. One flagged the seeded pagination overlap and left the finding open.
The other passed the clean control, whose completed review record verified.
The host separately checked 84 page walks per fixture. These are two synthetic
controls, not evidence of automatic activation, general effectiveness, or a
published Freehand beta. The [integrated controls](tickets/transport-08-release-regression.md#december-15-combined-checks)
then repeated manual Claude review and verified a mixed Freehand and Claude
review and repair cycle. Both reviewers detected the seeded overlap and
passed the correction on the original record.

### Astra model comparison through FreeHand

On December 12, 2026, GPT-6.3 and GPT-6.2 Astra used FreeHand 0.1.5 with
preview.13 and CLI v0.1.10. Each passed all nine checks on the same two-file
invoice repair, including a clean patch replay. Each passed the clean review
fixture and found the seeded pagination regression. All six first-attempt
imports verified. The report includes both patches and all four review
outcomes and retains the scope of the small matched comparison.
[Protocol and results](../evals/astra-freehand-model-comparison/2026-12-12/results.md)

### Opus 5.6 and 5.5 review study (December 22)

In a shared-record pilot both models caught both defects, but 5.5 omitted
`prior_refs` and neither follow-up could proceed. In three new matched cases
with separate records, both imported all six replies unchanged, found all
four seeded regressions and passed both clean controls. One 5.5 follow-up
used an empty reference list. All 5.6 evaluation invocations on Claude Code
2.1.346 logged `unrecognized_model` despite matching model events. Recheck
on newer clients. Two subsequent tool-free probes on 2.1.354 showed no warning;
see the [Radar audit](radar.md). The tests now cover reviewer order, a non-adjacent
duplicate and an explicit opt-out. No product or routing change.
[Report and limits](../evals/opus-56-review/2026-12-22/results.md) ·
[Scoring and replay](../evals/opus-56-review/2026-12-22/scoring.md)

### Paired Opus and Astra review workflows

On December 11, 2026, Claude Code with Opus 5.5 and FreeHand with GPT-6.2
Astra reviewed the same eight synthetic fixtures. The first-attempt
import counts were 8/8 and 7/8 respectively.
The first-attempt import failures were F02 (FreeHand). All sixteen outcomes and the frozen protocol are public.
[Experiment results](../evals/opus-astra-review/2026-12-11/results.md)

The local source build adds a short verification reference for FreeHand.
The rejected F02 terminal response duplicated 14 characters in one
verification digest while keeping its top-level artifact hash exact. The
dispatch prompt contained the correct digest. A fresh Astra review through
FreeHand 0.1.5 reused the exact sealed F02 artifact `2ac9613a834d`. It passed
on the first launch, cited `reviewed-artifact`, and imported with zero tool
calls. The final candidate imported another passing review and verified
its record and original event stream at revision 9. An intervening run
used the short references correctly and was rejected for a duplicated
span in the separate packet hash. The original rejected run still
verifies at revision 14. The published counts describe the original trials.
[Verification reference contract](cli.md#import-a-freehand-review-with-its-event-stream)

The local packet-reference follow-up reused that same F02 artifact and
sealed packet. Astra through FreeHand 0.1.5 returned the short packet
reference and passed on the first launch with zero tool calls. The CLI
imported it and verified the committed record and original event stream
at revision 9.

The follow-up local candidate used short references for the artifact in
verification entries and for the review packet ID. Astra through FreeHand
0.1.5 reran the original eight sealed packets. All eight first-attempt
imports and committed records verified. The rerun found all five seeded
regressions and passed all three clean controls. The report preserves the
original rejected F02 result and the separate pre-batch packet mismatch.
[Rerun report](../evals/opus-astra-review/2026-12-11/freehand-rerun.md)

### Paired Astra review transport experiment

On December 11, 2026, both clients found all five seeded regressions and
passed all three clean controls. Each imported seven of eight original
verdicts. Both F05 responses used the same malformed verification
reference, which the backend rejected. The public study includes all
sixteen outcomes, the frozen protocol and the synthetic fixtures.
[Experiment results](../evals/astra-review-transport/2026-12-11/results.md)

### Experimental FreeHand rollout

**Complete as of December 11, 2026.** The combined FreeHand writer and
reviewer support shipped in [preview.12](releases/v0.2.0-preview.12.md).
The installed skill and CLI v0.1.9 passed separate live Astra writer and
reviewer import checks before the combined workflow was rerun.
[Combined FreeHand patch](https://github.com/jaredchu/agents-collab/pull/8)

The first-launch E-Team to R1-Team rerun used the same one-file synthetic
fixture as the previous run. E-Team selected Fable through Claude Code.
Fable completed on its first launch, produced the same patch bytes, and
the host passed all three fixture tests. Astra through `freehand-cli`
0.1.5 and Neon through Antigravity both passed the same sealed R1-Team
packet `7c96212861c3` with zero findings. Both verdicts imported. The CLI
verified Astra's exact terminal verdict and original event stream, with
zero tool calls reported or observed.

The full record completed and passed committed-state and integrity
verification at revision 24 with no completion blockers. This completes
the opt-in preview rollout on the tested macOS arm64 setup and synthetic
fixture. FreeHand remains experimental, and runtime reasoning effort
remains unverified.

On December 12, 2026, the [preview.13](releases/v0.2.0-preview.13.md) skill
and CLI v0.1.10 reran E-Team to R1-Team on the same synthetic late-fee
fixture. Fable through Claude Code completed on its first launch and
reproduced the preview.12 patch byte for byte. All three host tests passed.

Astra through FreeHand 0.1.5 and Neon through Antigravity both passed the
same sealed packet `ea99a9f2ea78` with zero findings. Astra used both short
references, and the CLI verified the original verdict and event stream.
The full record completed, and the CLI verified committed state and
integrity at revision 24 with no completion blockers.

### Current overview

The scoped explicit-review beta covers Codex CLI on macOS arm64 with manual
records and a configured Claude CLI reviewer. Preview.13 pairs the skill
with optional CLI v0.1.10 and adds short FreeHand review references for
the packet ID and artifact citations.
[Preview.13 notes](releases/v0.2.0-preview.13.md) ·
[Beta qualification](#preview9-explicit-review-beta-qualification)

The preview.12 reviewer launch update uses Claude safe mode with explicit empty
MCP configuration and blocks Antigravity's known user skill, plugin and MCP
discovery paths on macOS. The same synthetic packet passed and imported in
Claude Code 2.1.337, Antigravity CLI 1.5.27 and the existing isolated Grok
Build 1.0.104 host sandbox route. The restricted Antigravity skill menu
listed eight built-ins and no user entries. Claude and Grok startup reported
empty skill and MCP inventories. Use the removal check in the
[review procedure](../skills/agents-collab/references/review-protocol.md#fresh-antigravity-cli-review)
when Antigravity supports a native clean discovery option.

The preview.12 backend offers an opt-in FreeHand reviewer transport. On 10
December 2026, a fresh FreeHand 0.1.5 process in OrbStack on macOS arm64
reviewed an existing four-file commit and imported its exact terminal
response with verified stream evidence. The review returned
`changes_required`. The test covers one host setup and one live import.
[Experimental setup](guide.md#add-an-experimental-freehand-reviewer) ·
[Experiment](https://agents-collab.com/experiments/#freehand-import)

The experimental FreeHand writer source build completed a synthetic patch on
10 December 2026. An isolated writer recipe selected FreeHand 0.1.5 with
GPT-6.2 Astra at High. The process edited one Python file and its four
reported shell calls matched the retained stream. The host independently
passed all four fixture tests and confirmed that the stored event and result
bytes matched capture. A missing stream left the assignment running, and a
reviewer-only backend refused the format 9 record. A fresh Claude CLI review
passed the frozen patch and the pilot record verified at completion. This result
covers the isolated fixture. The host provided tool containment, and the
engine verified the stream evidence.
[Experimental writer setup](guide.md#add-an-experimental-freehand-writer) ·
[Writer and review handoff](../skills/agents-collab/references/review-protocol.md#freehand-cli-writer)

The local writer patch binds legacy reviewer handoffs to their committed
preparations and requires an updated CLI that verifies committed task status
before dispatch. The updated CLI read and dispatched an intact format 1
record in the compatibility check. A further repair binds legacy selections
and reviewer state to committed history, validates creation-time handoff
authority, and checks replacement deadlines and preserved-work references
against the committed handoff result. Opus then bound original launch timing,
accepted reviews and stage identity to retained history, verified preserved work
and interrupted handoffs, and aligned legacy fallback and direct CLI effort
checks. All 156 Rust tests and 355 Python tests passed. Records produced by
older binaries, including the live FreeHand writer pilot, verified.

Fable passed the earlier frozen repair. Astra identified four remaining cases
in receipt reuse, review disposition, reviewer observations and launch timing.
Fable repaired those cases. All 161 Rust tests and 357 Python tests passed,
and the historical FreeHand writer pilot verified with the updated CLI.

Astra and Neon reviewed the same frozen repair for R1-Team and both requested
changes. They agreed that replay needs the live eligibility rules for an
incomplete import after an accepted review and for reviews of older artifacts.
Astra also flagged conflicting pass verdicts and material findings, and the
lookup of prior FreeHand review streams. The R1-Team record verified in
blocked state.

Fable’s follow-up shares the eligibility and verdict rules between live import
and retained review verification. The FreeHand reviewer uses committed evidence
for terminal stream continuity. The source changes are in the local `main`
checkout. All 165 Rust tests and 125 focused Python tests passed on this
checkout, and the new CLI reopened the historical pilot and review records.

On December 11, the [local CLI gate](cli.md#local-regression-gate) passed
165 Rust and 357 Python tests on a snapshot of the combined patch. The
standard suite uses a fixture to check rejection of a reviewer-only backend.
The optional profile and record format checks also passed against a build of
the older reviewer-only CLI. The manual status test resolves the temporary
path before passing it to the backend, including on macOS installations
where the default temporary path has a symlink ancestor.

On December 11, Astra and Neon reviewed the same frozen follow-up delta
and selected source from the combined patch. Neon passed. Astra requested
changes with five material findings covering stream object binding,
assignment and invocation binding, import transport eligibility,
continuation session identity, and the legacy cached verdict check.
Astra also flagged missing coverage for evidence first registered under
another kind. The lead checked the source discrepancies. Both reviews
imported, and the record verified as blocked at revision 45. This consumed
the configured follow-up round. Packet `e923c231167d`.
[CLI launch and timing rules](cli.md#assignments-and-observations)

Fable’s December 11 repair is in local `main`. Both retained replay paths
now apply the live import transport and continuation checks, bind FreeHand
evidence to the stored stream and completed output owner, and enforce the
pass and material finding rule on cached reviews. Retained plain imports
also bind the review to the exact submitted bytes. Regression coverage
includes legacy and format 9 records. The local gate passed 174 Rust and
358 Python tests with zero skips. The older reviewer-only checks also passed,
and five historical records verified with the repaired CLI.

The owner authorized one additional R1-Team round on December 11. Both
reviews imported on packet `610fa75f2199`. Neon passed and treated the
rejected chunked import discrepancy as advisory. Astra requested changes
with five material findings covering chunked dispositions, evidence for
accepted chunked imports, rejected plain review originals, verification
entries in typed replay, and cached legacy continuation sessions. The lead
checked those differences against the source. The record verified as blocked
at revision 67 after the additional round.

Fable’s repair for the five additional findings is in local `main`.
Retained review imports now validate the disposition, bind rejected plain
originals to the submitted bytes, and check the evidence for accepted
chunked Antigravity reviews. Typed replay shares the live review structure
checks. Legacy continuation reviews bind their cached session to the
verified original. The local CLI gate passed 179 Rust and 360 Python tests
with zero skips. Nine historical records verified with the repaired CLI,
including four chunked Antigravity records. The earlier prototype still
reproduced its baseline transport refusal.

The owner authorized another R1-Team round on December 11. Both reviewers
requested changes on packet `32f3ca70dbc8`. Astra reported four material
findings about rejected review dispositions, incomplete chunked witnesses,
record-dependent validation in typed replay, and the exact identity of
accepted chunked evidence. Neon independently identified the two
record-dependent checks, evidence registration and finding ID uniqueness,
as material. Neon rated incomplete chunked validation advisory. Both
reviews imported, and the record verified as blocked at revision 91.

Opus’s repair for the four findings is in local `main`. Replay now
checks that retained rejections agree with live validation, verifies the
conversation and witnesses of incomplete chunked imports, applies the two
record-dependent validation checks to typed reviews, and binds accepted
chunked evidence to its exact encoded bytes. New incomplete chunked
imports retain a reference to their registered evidence. In that build,
a later typed review could still fail replay if it cited evidence left
unlinked by an older incomplete import.
The local CLI gate passed 182 Rust and 360 Python tests with zero skips.
Nine historical records verified, including four chunked Antigravity
records. The earlier prototype reproduced its baseline transport refusal.

The owner authorized one more R1-Team round on Opus’s repair on December
11. Both reviewers requested changes on packet `84b1ca1ddce3`. They agreed
that FreeHand replay must bind evidence to its exact encoded bytes. Astra
also found that live import can accept a citation to previously unlinked
chunked evidence that typed replay cannot verify. Neon recorded an advisory
about replaying commit-acceptance evidence references. Both reviews imported,
and the record verified as blocked at revision 112.

Opus’s repair for both material findings is in local `main`. FreeHand
replay checks the exact encoding of its retained evidence before using its
object ID. Live format 9 review imports and typed replay share the evidence
registration rule, so a new citation that cannot be established fails
validation before the review can be accepted or recorded as incomplete.
Regression checks cover alternate encodings, shared object kinds, and
historical registration. The local gate passed 183 Rust and 360 Python
tests with zero skips. Nine historical records verified, including four
chunked Antigravity records.

In the next owner-authorized R1-Team round on December 11, Neon passed
and Astra requested changes on packet `77f8ca23d0db`. Both identified a
legacy replay mismatch. Before format 9, live import can accept a citation
from the cached registry, while replay can use a missing provenance link
for that citation to validate a retained rejection. Astra rated it
material. Neon also noted that the format 9 citation regression exercises
the validator directly. Both reviews imported, and the record verified as
blocked at revision 132. The rollout gate still required both reviewers
to pass at that point.

Opus’s legacy replay repair is in local `main`. Before format 9, replay
distinguishes a missing citation from a citation whose registration at the
import revision cannot be established. `task check` reports the latter
when it is the only reason a retained rejection cannot be confirmed.
Format 9 still requires provable registration. Regression coverage checks
the legacy incomplete Antigravity case and the diagnostic through the
normal CLI workflow when an object is registered later. Formatting,
locked build, Clippy and all 185 Rust and 360 Python tests passed with zero
skips. The site build and two older-backend checks passed. Nine historical
records verified.

In the next owner-authorized R1-Team round on December 11, Neon passed
and Astra requested changes on packet `bf0a4e0001aa`. Astra found that
legacy replay does not carry forward the registration established by an
earlier successful chunked review's citation. A later rejection can
therefore be preserved as unconfirmed even though the earlier import
established that the cited object was registered. Both reviews imported,
and the record verified as blocked at revision 150.

Opus’s correction is in local `main`. Accepted and incomplete legacy
chunked imports now carry forward registration proven by their citations
after replay verifies the import. A later rejection cannot rely on that
citation as a reason for refusal. Format 9 still requires committed
registration evidence. The regression covers both chunked dispositions,
failed imports, and citations established only at a later revision.
Formatting, locked build, Clippy, 186 Rust tests and 360 Python tests
passed with zero skips. The site build and two older-backend checks
passed, and nine historical records verified.

In the next owner-authorized R1-Team round on December 11, Astra and Neon
both requested changes on packet `9a73be788e5`. Astra found that legacy
chunked replay must validate each citation's evidence category and
description before learning registration from it. Both reviewers found
that legacy replay also needs to carry forward registration established
by successful FreeHand imports. Neon identified the same gap in plain
imports that use the current review specification and noted historical
shape compatibility. Both reviews imported, and the record verified as
blocked at revision 171.

Opus’s repair is in local `main`. Chunked replay checks the evidence
category and description for every citation before relying on it. Legacy
replay now carries forward registration proven by accepted or incomplete
chunked, FreeHand and plain imports whose originals pass the supported
review structure. Older plain originals can remain readable without
establishing registration. Regression tests cover the three import paths,
failed source imports, and mixed citations. Formatting, locked build,
Clippy, 188 Rust tests and 360 Python tests passed with zero skips. The
site build and two older-backend checks passed, and nine historical
records verified.

In the next owner-authorized R1-Team round on December 11, Neon passed
and Astra requested changes on packet `707b56d635b`. Astra's first
response failed schema validation. Its retry kept the same assignment
and packet and imported successfully. Astra found that a legacy source
that repeats an earlier finding ID can still establish citation proof.
It also found that legacy chunked replay can skip the final-registry
check for a citation when an unrelated field fails the current review
structure. Both verdicts imported, and the record verified as blocked
at revision 194.

Opus’s repair is in local `main`. Live import and replay share the
prior finding-ID rule. An accepted or incomplete legacy review that
passes the current review structure and repeats an earlier finding ID
is refused before it can establish citation proof. Legacy chunked replay
also checks that every parsed citation appears in the final registry,
independently of whether the original qualifies to establish membership.
Regression coverage spans all three import paths and both dispositions.
Formatting, locked build, Clippy, 190 Rust tests and 360 Python tests
passed with zero skips. The site build, two older-backend checks and
nine historical record checks passed.

In the next owner-authorized R1-Team round on December 11, Astra and
Neon passed packet `7c1271281b9f`. Neon retained two advisory findings
about structurally invalid legacy originals. The record verified as
completed at revision 245. The reviewed backend was activated for the
local experimental FreeHand route. The isolated and active profile
checks both selected FreeHand 0.1.5 for the alternate writer when the
first candidate was unavailable in the check. These checks verified
route selection and the local executable version.

On December 11, a live GPT-6.2 Astra writer run through the activated
FreeHand 0.1.5 route repaired a one-file synthetic fixture in OrbStack.
The host's first running observation omitted the required interface
effort and the launcher exited before capturing the terminal result.
A reconciled retry reused the assignment, frozen inputs and deadline.
The updated backend imported the exact terminal report and stdout event
stream, verified their stored bytes, and completed the writer-only record
at revision 12. The host independently passed all four fixture tests and
verified that only the assigned file changed. The tool policy probe
blocked access to the sign-in mount and sockets. Runtime effort
remains unverified.

In an isolated matched-input evaluation on 10 December 2026, GPT-6.2
Astra completed two synthetic Python writer fixtures through Codex and
FreeHand 0.1.5. Both transports were asked for High reasoning. Codex
recorded interface acceptance of High. FreeHand reported the model. Its saved
request records High, and its stream leaves the applied effort unknown. One
common offline scoring procedure
reapplied all four saved patches, matched their output hashes, and passed
all 16 original checks. The FreeHand runs completed after isolated sign-in
recovery. The report lists all seven attempts. The clients ran under
different conditions, leaving speed and runtime effort parity unmeasured.
Fable and Neon completed the report review after the report documented the
original and redacted evidence hashes and the verified transformation.

The local website checks require the install command wrappers on the homepage
and Guide before deployment and check other public HTML for stray wrapper
comments. Offline cases exercise the same comparison used by the Pages
workflow. It accepts identical pages and the expected removal of both
comments. It rejects removal of only one comment, changes to the command,
and changes to surrounding HTML.
[Repository tests](../tests/test_repository.py) ·
[Deployment comparison](../scripts/compare_website_response.sh)

The source CLI supports [on-demand](cli.md#refresh-claude-quota-on-demand) and
[opt-in scheduled](cli.md#schedule-claude-quota-refresh) Claude quota refresh.
Both use a low-effort turn and write the existing account-bound snapshot format.
Watch schedules Claude separately from its passive checks and preserves the
last usable snapshot on failure. Collaboration uses its standard output path,
and the CLI has retired the old opt-in capture capability.
[Local qualification](subscription-status-sources.md#explicit-claude-refresh)

Routine work defaults to solo. A compatible backend can opt a routine task into
independent review tied to the final artifact. An isolated installation
completed this workflow with a passing review and a verified format 6 record.
[Explicit opt-in workflow](../skills/agents-collab/references/backend.md#explicit-opt-in-for-routine-tasks)

The v0.2.0-preview.8 experimental prerelease was published on 5 December 2026
from commit `626d910`. It pairs the skill ZIP with CLI v0.1.7 for macOS arm64.
A clean install of those archives passed the automatic chunking boundary
and verified import tests with the 170,000-byte turn limit. All three public
files matched the prepared assets, both archives passed SHA-256 verification,
and the deployed site served the same skill ZIP.
[GitHub prerelease](https://github.com/jaredchu/agents-collab/releases/tag/v0.2.0-preview.8) ·
[Release notes](releases/v0.2.0-preview.8.md) ·
[Passing CLI workflow](https://github.com/jaredchu/agents-collab/actions/runs/47496234023) ·
[Passing site deployment](https://github.com/jaredchu/agents-collab/actions/runs/47496234030)

The v0.2.0-preview.7 experimental prerelease was published on 3 December 2026
from commit `f63e3f6`. It pairs the skill ZIP with CLI v0.1.6 for macOS arm64.
The local release gate passed 131 Rust and 293 Python tests. The push to
`main` also passed the macOS arm64 CLI workflow, covering the Rust suite and
Python CLI integration tests, including subscription status and watch. The
clean install verified reset countdowns in both commands, countdown updates
between provider checks, and exact UTC timestamps in JSON. All three public
downloads matched the prepared files, and both archives passed SHA-256
verification. The Cloudflare Pages workflow deployed `f63e3f6` from `main`
and verified the live build. All five public pages link to the GitHub prerelease.
The published CLI also displayed both reset windows from a configured Claude
snapshot in status and watch. The dashboard countdown advanced between checks.
[GitHub prerelease](https://github.com/jaredchu/agents-collab/releases/tag/v0.2.0-preview.7) ·
[Release notes](releases/v0.2.0-preview.7.md) ·
[Subscription display](cli.md#subscription-status) ·
[Passing CLI workflow](https://github.com/jaredchu/agents-collab/actions/runs/47034256949) ·
[Passing site deployment](https://github.com/jaredchu/agents-collab/actions/runs/47034256904)

The v0.2.0-preview.6 experimental prerelease pairs the skill ZIP with CLI
v0.1.5 for macOS arm64. It ships exhausted Claude quota reporting and account
binding for interactive Claude snapshots.
[GitHub prerelease](https://github.com/jaredchu/agents-collab/releases/tag/v0.2.0-preview.6) ·
[Release notes](releases/v0.2.0-preview.6.md)

The v0.2.0-preview.5 experimental prerelease was published on 3 December 2026
from commit `1136eb5`. It pairs the skill ZIP with CLI v0.1.4 for macOS arm64.
[GitHub prerelease](https://github.com/jaredchu/agents-collab/releases/tag/v0.2.0-preview.5) ·
[Release notes](releases/v0.2.0-preview.5.md)

Preview.5 checks Antigravity message size before recording launch
intent and checks it again at dispatch. Recovery requires an assignment in the
snapshot used for preflight. An oversized message leaves the frozen record
unchanged. A matched Neon and Carbon control found the same cutoff in Antigravity
generation metadata. Follow-up UTF-8 controls support measuring the decoded
message and retaining the 170,000-byte budget. [Antigravity workflow](../skills/agents-collab/references/review-protocol.md#fresh-antigravity-cli-review) · [Control evidence](verification-history.md#decoded-input-and-json-framing-controls)

A matched Antigravity CLI 1.5.24 test on 5 December 2026 reproduced the
single-turn cutoff with a 200,000-byte prompt. A separate session received
the same two synthetic files in two bounded turns, and its final review
correctly identified the cross-file defect. On the same 400,000-byte multibyte
UTF-8 fixture, Gemini 4 Neon and Carbon both retained all three files in the
final local generation record and found the planted routing mismatch. The
170,000-byte guard stays in effect.
[Comparison evidence](verification-history.md#antigravity-1524-single-turn-and-chunked-review) ·
[UTF-8 follow-up](verification-history.md#400000-byte-utf-8-follow-up)

The opt-in chunked review prototype imported one final Neon review of the
400,000-byte fixture. The record CLI now enforces the complete transport
evidence gate and rejects a bare import. Newly opted-in records use format 7
so older binaries refuse them. A fresh `agy` 1.5.25 Neon run passed the same
400,000-byte fixture and import checks. Chunked dispatch accepts 1.5.24 and
1.5.25 with the 170,000-byte guard in place.
[Prototype verification](verification-history.md#chunked-review-import-prototype) ·
[1.5.25 qualification](verification-history.md#antigravity-1525-chunked-import-qualification)

Launch preflight now selects Antigravity chunking automatically when the
complete rendered review exceeds 170,000 UTF-8 bytes. The launch receipt
binds the mode to the assignment and the per-turn cap remains 170,000 bytes.
Live Neon runs verified automatic selection and the final evidence gate on
seven fixture sizes from 400,000 through 2,218,750 UTF-8 source bytes. The
six larger runs used the published preview.8 skill and CLI v0.1.7.
[Automatic selection verification](verification-history.md#automatic-chunk-selection-at-launch) ·
[800,000-byte follow-up](verification-history.md#800000-byte-neon-review-on-preview8) ·
[1,600,000-byte follow-up](verification-history.md#1600000-byte-neon-review-on-preview8) ·
[2,000,000-byte midpoint](verification-history.md#2000000-byte-neon-midpoint-review-on-preview8) ·
[2,200,000-byte midpoint](verification-history.md#2200000-byte-neon-midpoint-review-on-preview8) ·
[2,212,500-byte midpoint](verification-history.md#2212500-byte-neon-midpoint-review-on-preview8) ·
[2,218,750-byte midpoint](verification-history.md#2218750-byte-neon-midpoint-review-on-preview8)

Eight larger Neon runs from 2,219,531 through 3,200,000 source bytes selected
chunking and found the routing defect. Checkpoint steps and missing exact
copies of early turns in the final local generation blocked verified import.
The observed import boundary is specific to the tested fixture and runtime.
[Observed Neon import boundary](verification-history.md#observed-neon-import-boundary-on-preview8) ·
[2,219,531-byte midpoint](verification-history.md#2219531-byte-neon-midpoint-review-on-preview8) ·
[2,220,312-byte midpoint](verification-history.md#2220312-byte-neon-midpoint-review-on-preview8) ·
[2,221,875-byte midpoint](verification-history.md#2221875-byte-neon-midpoint-review-on-preview8) ·
[2,225,000-byte midpoint](verification-history.md#2225000-byte-neon-midpoint-review-on-preview8) ·
[2,250,000-byte rerun](verification-history.md#2250000-byte-neon-rerun-on-preview8) ·
[2,300,000-byte midpoint](verification-history.md#2300000-byte-neon-midpoint-review-on-preview8) ·
[2,400,000-byte midpoint](verification-history.md#2400000-byte-neon-midpoint-review-on-preview8) ·
[3,200,000-byte follow-up](verification-history.md#3200000-byte-neon-review-on-preview8)

CLI v0.1.8 adds `review agy-single-turn`, an offline check that
a host runs after an ordinary one-turn `agy` process exits. The host supplies
the captured stream, observed exit code, and requested model and effort. The
command reuses the chunked import's checks of the nested init, step, and result
records. It returns the validated conversation ID and the exact response
string. The command launches no provider and writes nothing. It also does not
attest runtime effort, isolation, or delivery. Released CLI v0.1.7 lacks the
command. The ordinary import still checks position witnesses, and the chunked
import still checks its full turn plan. Synthetic fixtures cover failure cases.
On 2026-12-07 a live Antigravity CLI 1.5.25 one-turn stream passed the source
command, and the returned UTF-8 response matched the captured terminal result.
[Command contract](cli.md#check-a-single-turn-antigravity-stream) ·
[Antigravity procedure](../skills/agents-collab/references/review-protocol.md#fresh-antigravity-cli-review)

CLI v0.1.4 restores Antigravity quota for 1.5.22 in one-shot status
and watch. The standalone JSON usage command is checked through help output.
Version reporting runs afterward. Watch pauses polling after an unexpected
model session or unusable quota response.
[Quota verification](subscription-status-sources.md#antigravity-cli)

CLI v0.1.4 restores Claude delegation quota capture on Claude Code
2.1.334. A live check refreshed both quota windows in the configured snapshot
and displayed them in status and watch. The collector validates the event,
session, and account. It records the stream's version when available.
[Claude quota verification](subscription-status-sources.md#quota-integration-follow-up)

CLI v0.1.5 handles rejected Claude delegation events that omit
top-level utilization. An offline regression and a live blocked request on
Claude Code 2.1.334 verified that status and watch report 0% remaining for
the affected shared window when a valid reset is supplied.
[Claude quota verification](subscription-status-sources.md#quota-integration-follow-up)

CLI v0.1.5 includes the account binding introduced in `f41536a` for interactive
Claude snapshots. Offline regressions reproduced the stale quota on the
previous CLI and verified that status and watch hide the old quota after a
simulated account switch. Existing unbound snapshots require a fresh capture
at a new path.
[Snapshot setup and upgrade](cli.md#claude-quota-snapshots)

On 3 December 2026, Claude Code 2.1.335 produced a real interactive snapshot
that showed both quota windows in status and watch. Two CLI profiles signed in
to the same account and organization showed matching readings. A separate
signed-out profile hid both windows in status and on the next refresh of the
running dashboard. Returning to the original profile restored both readings.
A live switch between two distinct signed-in accounts remains untested.

The [CLI checks workflow](cli.md#github-actions) uses the macOS arm64 regression
gate for the Rust suite and Python integration tests, including subscription
status and watch. It runs on pull requests, pushes to `main`, and manual
dispatch. The manual run on the preview.5 release commit built CLI v0.1.4 and
passed all 128 Rust tests and 290 Python tests.
[Passing CLI workflow](https://github.com/jaredchu/agents-collab/actions/runs/46946645627)

### v0.2.0-preview.4 experimental prerelease

The [v0.2.0-preview.4 experimental prerelease](releases/v0.2.0-preview.4.md)
added optional AI commit attribution, early Grok Build startup validation, and
a 170,000-byte limit on rendered Antigravity review messages. It paired the
updated skill ZIP with CLI v0.1.3 for macOS arm64.

### v0.2.0-preview.3 experimental prerelease

The [v0.2.0-preview.3 experimental prerelease](releases/v0.2.0-preview.3.md)
pairs the skill with CLI v0.1.3 for macOS arm64. It includes a subscription
dashboard, opt-in Claude quota snapshots, and packet-only Grok Build review.
The default subscription JSON uses schema version 2. Version 1 is available
in the preview.13 release for consumers that needed Cursor.

The prerelease includes [named writer recipes](../skills/agents-collab/references/configuration.md#writer-recipes)
with ordered candidates and per-run effort. The host checks availability.
An authorized Claude-to-Codex continuation preserves the writer slot, deadline,
and partial work. An enabled record backend needs a build that advertises
writer-recipe support. The prerelease includes scoped recovery of Cursor review
JSON preceded by narration. [Changelog](../CHANGELOG.md)

### v0.2.0-preview.1 experimental prerelease

The [effort policy preview](releases/v0.2.0-preview.1.md) added opt-in Auto
for delegates. One exact scoped file selects Medium and broader work selects
High. The preview also added explicit lead-effort inheritance and the
interface-default setting, with optional CLI v0.1.1.

<a name="unreleased-antigravity-and-cursor-reviewer-transports"></a>

### Antigravity and Cursor reviewer transports

The [v0.2.0-preview.2 experimental prerelease](releases/v0.2.0-preview.2.md)
pairs packet-only Antigravity and Cursor review with optional CLI v0.1.2 for
macOS arm64. Antigravity requires CLI records and a backend that advertises
the transport. Its review import checks numbered position witnesses, which
sample message visibility. Hosts check capacity before dispatch.

A live Antigravity run passed the byte-interval witness check. A separate
synthetic Cursor review with Grok 4.7 on Cursor Plus completed and imported.
An earlier paired Cursor run remains unfinished after a quota interruption.
The preview.3 narration-recovery fix addresses a separate import failure.
Review quality, runtime reasoning and filesystem isolation remain unmeasured.
[Transport verification](verification-history.md#antigravity-and-cursor-transport-verification) ·
[Antigravity setup](guide.md#add-an-antigravity-reviewer) ·
[Cursor setup](https://github.com/jaredchu/agents-collab/blob/v0.2.0-preview.13/docs/guide.md#add-a-cursor-reviewer)

The source renderer uses `command(*)` for its packet-only shell denial.
Antigravity CLI 1.5.22 had ignored the account-dependent `unsandboxed(*)`
rule and warned during startup. The corrected settings loaded with strict
tool permissions and without that warning. A live Gemini review of the same
frozen packet completed and imported with its position witnesses.
[Antigravity CLI permissions](https://antigravity.google/docs/cli-permissions)

### v0.1.1 release

The [v0.1.1 release](releases/v0.1.1.md) added private-storage and saved-output
checks and the Claude CLI review renderer. Published archives matched their
checksums. [Release checks](verification-history.md#v011-release-23-november-2026)

### Preview.9 candidate verification

The packaged preview.9 skill passed two fresh Codex CLI routing checks on
2026-12-06. A mechanical typo fix edited only the requested file and took
the solo exit without checking the backend or profile. A small change
affecting production retention required independent review under the
fixture rule. That session inspected the configured profile and selected
CLI mode in read-only preflight, before any state creation or dispatch.

The manual-mode check used a synthetic default-selector fixture and a
fresh, tool-disabled Claude CLI reviewer. The lead retained the matching
input echo and terminal receipt against the frozen packet, artifact and
assignment ID. The reviewer identified the fixture's planted approval
defect. This establishes receipt handling for that Claude CLI path. The
Codex routing checks used explicit invocation.

The candidate pairs the 17-file skill ZIP with the existing CLI 0.1.7
archive for macOS arm64.

### Preview.9 publication

GitHub published the 17-file skill ZIP, the existing macOS arm64 CLI v0.1.7
archive and `SHA256SUMS` from `d377020`. The three public files matched the
prepared assets and GitHub asset digests. Both archive checksums passed. The
ZIP matched the tested skill files. The CLI installed from the downloaded
archive in an isolated fixture and reported `agents-collab 0.1.7`. The
installed binary matched the archive manifest digest.

Cloudflare Pages deployed the same commit from `main`. All 21 production
responses matched the build, including the two install commands and a real
404. The site ZIP matched the GitHub ZIP, and the site manifest verified the
ZIP and example profile. The Guide's release assets and tagged backend
instructions resolved. A clean project-scoped install with Skills CLI 1.10.1
resolved the published tag at `d377020` and matched all 17 ZIP files.
[GitHub prerelease](https://github.com/jaredchu/agents-collab/releases/tag/v0.2.0-preview.9) ·
[Production deployment](https://github.com/jaredchu/agents-collab/actions/runs/47618491867) ·
[Live setup guide](https://agents-collab.com/guide/#install)

### Preview.9 explicit-review beta qualification

On 6 December 2026, a clean project-scoped install of preview.9 at `d377020`
matched all 17 files in the published skill ZIP. The packaged setup wizard
created a task-local profile with one Claude CLI reviewer. Two fresh Codex CLI
sessions on macOS arm64 loaded the installed skill through explicit invocation
and selected manual records using the fixture's separate, absent backend
selector.

- **Completed review.** Codex froze an existing synthetic proposal and
  dispatched the configured Claude CLI reviewer with tools disabled. The
  transport confirmed the exact input echo and retained the successful
  terminal event. Codex saved the exact result bytes and verified the
  assignment, packet and artifact identities. The reviewer flagged the
  planted premature approval step and Codex reported the changes-required
  verdict without editing the proposal.
- **Interrupted review.** The fixture interrupted the real Claude process
  after a matching input echo and before a terminal result. Codex reconciled
  the original process with the fixture transport and retained the same
  assignment and deadline. The initial review stayed incomplete, with no
  verdict, findings, follow-up or replacement dispatch.

The fixture transport invoked the real Claude CLI and controlled the
interruption. These checks qualify explicit, review-only use with manual
records on the tested host and transport.

The maintainer promoted this scope to beta on 6 December 2026 under the
existing `v0.2.0-preview.9` GitHub prerelease. The tag and all three assets
match the original publication. Cloudflare Pages deployed the beta wording
from `8c72001` and verified all 21 production responses, including the
pinned install paths and the released skill ZIP.
[GitHub prerelease](https://github.com/jaredchu/agents-collab/releases/tag/v0.2.0-preview.9) ·
[Live beta guide](https://agents-collab.com/guide/#beta-workflow) ·
[Site deployment](https://github.com/jaredchu/agents-collab/actions/runs/47620455635)

### Selector-path setup follow-up

Two beta field reviews recovered after the lead rewrote a supplied selector
path with `..` components. The skill source now directs the lead
to pass supplied normalized absolute paths verbatim. The path guard retains
its rejection and explains how to retry with the intended path.

A fresh Codex CLI session loaded the rebuilt skill, passed both supplied paths
on its first status call, selected manual records, and validated the profile.
This check covered read-only preflight in an isolated fixture.
[Selector arguments and path errors](../skills/agents-collab/references/backend.md#identities-and-arguments)

**Retirement check.** After a relevant Codex CLI or model update, replay the
same setup in fresh sessions on the affected configurations. Compare the
shipped skill with a temporary copy that omits only the verbatim-path
reminder. Remove the reminder when the first status call in the test copy
passes both supplied paths exactly, selects the expected backend, and
validates the profile. Keep the selector guard and verify separately
that traversal paths are rejected.

<a name="preview10-candidate"></a>

### Preview.10 publication

The [December 7, 2026 prerelease](https://github.com/jaredchu/agents-collab/releases/tag/v0.2.0-preview.10)
shipped the selector fix from `04d396d` and reused the CLI v0.1.7 archive.
The beta covered only explicit review in Codex CLI on macOS arm64 with manual
records and one configured Claude CLI reviewer. A fresh preflight with the
candidate ZIP passed on the first selector call. Both archive checksums,
the website build and all 309 local Python tests passed.
[Release notes](releases/v0.2.0-preview.10.md)

All three public assets matched the draft. All 21 [site responses](https://github.com/jaredchu/agents-collab/actions/runs/47734533262)
matched the checked build. Both install pages pinned preview.10, and two
revalidated downloads from the stable ZIP URL matched the release.

The [first hosted CLI check](https://github.com/jaredchu/agents-collab/actions/runs/47734533346/attempts/1)
failed when testing whether quitting watch canceled an in-flight Claude
refresh. That test passed locally and on the [hosted retry](https://github.com/jaredchu/agents-collab/actions/runs/47734533346/attempts/2),
which passed 132 Rust and 309 Python tests.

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

### Completed milestones

- [x] Compare [Grok Build streaming and timeout observations](../evals/grok-stream-timing/2026-12-20/results.md)
  on December 20. Both requested effort levels delivered two of three answers.
  Simulated progress checks could extend a repeated stream or miss a buffered
  answer. Keep the single-result writer, time limits and approval requirements.
  The original three proposal interruptions remain unexplained.
- [x] Complete the [three-reviewer pilot](../evals/trio-review/2026-12-20/results.md)
  on December 20. All 15 answers imported unchanged after one pre-inference
  startup failure. Detection tied on four seeded defects, but one proposed
  billing example did not fail. No general ranking or routing change follows.

- [x] Publish the [experimental record backend](releases/v0.1.1.md) and
  the [effort policy preview](releases/v0.2.0-preview.1.md).
- [x] Publish [preview.2](releases/v0.2.0-preview.2.md) and verify live
  Antigravity packet witnesses and a separate synthetic Cursor result import.
  [Transport evidence](verification-history.md#antigravity-and-cursor-transport-verification)
- [x] Run the [initial routing gate](../evals/automatic-routing/2026-11-09/report.md).
  Both required routes were missed, leaving all 36 planned comparison runs
  unstarted.
- [x] Build the [Rust subscription-status CLI](plans/live-subscription-status-cli.md).
  The source build passed offline checks and returned complete coverage across
  all four installed CLIs. [Verification](tickets/subscription-status-verification.md)
- [x] Clarify [subscription-status scope](tickets/clarify-subscription-status-capabilities.md).
  Antigravity authored the wording through the read-only route and the
  lead applied it to the CLI guide and status plan.

- [x] Build the [live subscription dashboard](tickets/subscription-status-watch.md).
  Two live refreshes displayed results from all four providers. Antigravity
  reports both quota groups with an optional Gemini-only filter. The source
  supports [opt-in Claude quota snapshots](cli.md#claude-quota-snapshots).
  Earlier builds captured quota during opted-in Claude delegations. The current
  source refreshes the same stream quota on explicit request. The dashboard
  and one-shot report read the configured snapshot by default.
  Quota is reported as remaining in all output formats. On macOS the reports can
  find the Codex binary in a desktop app bundle when it is absent from `PATH`.
  The [refresh tests](../tests/test_claude_refresh.py) verify snapshot reads,
  partial updates, account binding, and rejection reporting.
  [Configuration](cli.md#refresh-claude-quota-on-demand)
  The [snapshot-lock follow-up](tickets/subscription-status-watch.md#claude-snapshot-lock-follow-up)
  passed independent review and regression checks.
  On December 12, 2026, [PR #10](https://github.com/jaredchu/agents-collab/pull/10)
  fixed the hosted Claude watch shutdown test by draining the pseudo-terminal
  after SIGTERM. A full output buffer had blocked screen restoration until the
  harness killed watch. The regression now forces that backpressure and checks
  screen restoration, a clean exit, and cancellation without a quota snapshot.
  On `main` at `96e7acd`, all 193 Rust and 364 Python tests passed, including
  the shutdown regression. Cloudflare Pages deployed successfully and verified
  that the live files matched the checked build.
  [Shutdown details](tickets/subscription-status-watch.md#claude-watch-shutdown-check) ·
  [CLI checks](https://github.com/jaredchu/agents-collab/actions/runs/48846340444) ·
  [Site deploy](https://github.com/jaredchu/agents-collab/actions/runs/48846340423)

- [x] Fix the Git maintenance race in the [review fixtures](../tests/test_review_integration.py).
  On December 12, 2026, the hosted CLI run for `c912132` failed when Git's
  background maintenance removed `.git/objects/maintenance.lock` between
  filesystem snapshots in the trailing-slash path validation test.
  Commit `297eb0a` disables automatic maintenance and garbage collection for
  fixture Git commands. Local traces confirmed that setup stopped launching
  detached maintenance. The full local CLI gate passed.
  On `main` at `297eb0a`, the hosted macOS arm64 gate passed all 193 Rust and
  364 Python tests, including the trailing-slash and Claude watch shutdown
  regressions. Cloudflare Pages deployed and verified the live files against
  the checked build.
  [Hosted failure](https://github.com/jaredchu/agents-collab/actions/runs/48848599688/job/150217565705) ·
  [Fix](https://github.com/jaredchu/agents-collab/commit/297eb0a2241eb32a533def43b4659a788e95354c) ·
  [CLI checks](https://github.com/jaredchu/agents-collab/actions/runs/48852879071) ·
  [Site deploy](https://github.com/jaredchu/agents-collab/actions/runs/48852878905)

- [x] Reuse the same fixture for the [storage preview test](../tests/test_backend.py).
  On December 17, the [macOS run for `e19d9b9`](https://github.com/jaredchu/agents-collab/actions/runs/50002902428/attempts/1)
  saw `.git/objects/maintenance.lock` disappear between snapshots. The
  [unchanged retry](https://github.com/jaredchu/agents-collab/actions/runs/50002902428/attempts/2)
  passed. Local Git traces showed detached maintenance with the old setup
  and none in 30 runs using `make_repo`. The full path comparison still
  caught injected lock and record changes in all three modes. Reconsider
  the fixture controls only when unguarded setup no longer starts background
  maintenance and repeated snapshots stay stable on the affected runners.

- [x] Extend the fixture controls to real-engine tests. On December 17,
  [PR #14](https://github.com/jaredchu/agents-collab/pull/14) fixed the portable
  test, but the [first macOS run on `a52707d`](https://github.com/jaredchu/agents-collab/actions/runs/50013601309/attempts/1)
  saw the same lock disappear in `RealBackendTests`. The [unchanged retry](https://github.com/jaredchu/agents-collab/actions/runs/50013601309/attempts/2)
  passed. Local Git traces showed maintenance launches before but not after
  the setup changes in the [backend](../tests/test_backend.py), [native dispatch](../tests/test_native_dispatch.py),
  [chunk import](../tests/test_transport_repairs.py) and [Rust workflow](../cli/tests/workflows.rs)
  samples. Both storage tests passed 30 repetitions each and still caught
  all six injected changes. The same removal check applies: verify stable
  snapshots without detached maintenance on the affected runners first.

- [x] Ship the [opt-in commit attribution policy](../skills/agents-collab/references/commit-attribution.md)
  in preview.4. The owner approved the same eligibility rules across
  repositories, with automation off by default and repository rules taking
  precedence. The helper includes addresses observed in GitHub's co-author
  display for Codex, Claude, Gemini and Grok. Fresh standalone
  sessions generated the expected trailers in synthetic repositories using the
  earlier candidate ZIP.
  Claude Code created its fixture commit. The host committed Codex's draft
  after the workspace sandbox denied the Git index write. Both commits
  preserved the human author.
- [x] December 24, local source: the owner chose [dual credit for Codex
  writing in Freehand](../skills/agents-collab/references/commit-attribution.md#codex-models-in-freehand).
  Freehand-only credit omitted the model. Pass both names to the existing
  helper; the client alone is not evidence of Codex use. No release change.
- [x] Ship the Antigravity size guard and Grok Build startup check in
  [preview.4](releases/v0.2.0-preview.4.md). The Antigravity renderer refuses
  messages above 170,000 UTF-8 bytes, with headroom below the intact
  [1.5.21 control](verification-history.md#antigravity-1521-input-truncation).
- [x] Publish the subscription fixes and the macOS arm64 CLI v0.1.4 archive
  in [preview.5](releases/v0.2.0-preview.5.md).
- [x] Publish the subscription reset countdown and verify the public downloads
  for [preview.7](https://github.com/jaredchu/agents-collab/releases/tag/v0.2.0-preview.7).
  The [production site](https://agents-collab.com/) links to the prerelease.

- [x] Complete the [experimental FreeHand rollout](#experimental-freehand-rollout)
  in preview.12 and verify the first-launch E-Team to R1-Team rerun.

- [x] Publish the [paired Astra review experiment](../evals/astra-review-transport/2026-12-11/results.md),
  including the frozen fixtures and both rejected imports.

- [x] Publish the [paired Opus and Astra review comparison](../evals/opus-astra-review/2026-12-11/results.md)
  on the same eight synthetic fixtures.

- [x] Complete the [opt-in Grok Build migration](plans/grok-build-migration.md).
  On December 12, preview.13 and CLI v0.1.10 verified a live review with
  Grok Build 1.0.106 under the macOS arm64 host sandbox. Startup, tool-free
  stream import, and the completed record passed at revision 17.
  [Live verification](plans/grok-build-migration.md#preview13-live-verification)

  A synthetic review imported under a verified independent macOS sandbox.
  The dashboard and default status report show Grok Build sign-in, plan and
  remaining quota. The source CLI reports 100% remaining for an omitted
  percentage in a [validated active Grok period](subscription-status-sources.md#omitted-grok-usage-percentage).
  Preview.13 also exposed version 1 JSON. The combined candidate preserves its historical examples and rejects that schema for new status requests.
  A [project review retry](plans/grok-build-migration.md#project-review-retry)
  passed on the four-file JSON contract and imported under a verified macOS
  host sandbox. The executable checks now share banner fixtures and controlled
  Grok startup settings, including for the legacy `agent` version probe.
  The status report retains confirmed sign-out through a shutdown failure, and
  the dashboard clears prior plan and quota. The [legacy Cursor setup](https://github.com/jaredchu/agents-collab/blob/v0.2.0-preview.13/docs/guide.md#add-a-cursor-reviewer)
  and manual review use the same identity probe before querying the CLI.
  The source skill now [prepares a fresh Grok home per attempt](plans/grok-build-migration.md#fresh-home-for-each-attempt)
  and requires a matching receipt for the prior session before retrying.
  The host verifies isolation and read-only OAuth before launch and removes the
  runtime after the process is reaped. A live synthetic retry found both planted bugs
  and imported under the verified macOS host sandbox. An [offline opt-in retry](plans/grok-build-migration.md#opt-in-retry-follow-up)
  also completed and imported after two interruptions. Cleanup recovers private
  runtimes left by interrupted preparation once the host confirms absence.
  Import preserves verified event streams outside disposable storage. Cleanup
  retains the private runtime if it finds a replacement OAuth file.
  The [release review follow-up](plans/grok-build-migration.md#release-candidate-review-follow-up)
  addresses cross-assignment attribution at registered review output paths and
  binds new Grok imports to the prepared session and frozen prompt.
  Antigravity uses one resolved executable across its subscription probes.
  The Grok preview directs callers to prepare each attempt before launch.
  The release-candidate follow-up passed for both reviewers.
  A later review exposed bundled skills even from a fresh home. The
  [startup check](plans/grok-build-migration.md#fresh-home-for-each-attempt)
  lets the host reject that condition on the first event. An offline integration
  test verified early interruption, evidence retention, and a clean retry import.

### Open work

- [ ] Finish the [Freehand release matrix](tickets/transport-08-release-regression.md#december-16-freehand-release-matrix).
  The owner selected the 26-file skill with the experimental scheduled host.
  The [combined offline check](tickets/transport-08-release-regression.md#december-16-combined-scheduled-host-qualification)
  passed all 690 tests without skips, including 17 scheduled-worker tests.
  Closing SQLite connections in the Freehand fixtures prevented warnings
  from corrupting a captured refusal in a controlled reproduction. The
  [pinned gate](cli.md#local-regression-gate) included the fixture fix.
  Preview.14 shipped as a prerelease only. Keep live scheduled work on hold.
  The [release input comparison](tickets/transport-08-release-regression.md#december-16-release-input-comparison)
  distinguished the tested 24-file skill from the 26-file source and local
  installation. The existing local download ZIP contains an older Swift
  helper. The build tests check fresh archives, not existing downloads.
  Preview.14 used fresh builds and the published archive bytes matched.
  The packaged skill admitted 11 non-native configurations and refused 11
  invalid cases without launching workers. This verifies role selection only.
  The [Freehand reviewer check](tickets/transport-08-release-regression.md#december-16-freehand-reviewer-removal-checks)
  verified 33 archived reviews. Keep both short references and the finding
  example. The newer Astra comparison still used all three controls.
  The [offline Freehand import test](../tests/test_freehand_review.py)
  checks that `material` accepts both Booleans and rejects an omitted field,
  `null`, a string and a number. It verifies the original terminal and event
  bytes and replays all six records. This does not test model behavior
  without the example.
  The [Grok writer replay](tickets/transport-08-release-regression.md#december-16-grok-writer-evidence-replay)
  verified four proposals and six approved writes across three records.
  Identical final file bytes did not satisfy the missing integration check.
  The [Freehand writer rehearsal](tickets/transport-08-release-regression.md#december-16-freehand-writer-rehearsal)
  paired the writer with a synthetic Claude reviewer. Clean and one-repair
  paths passed on both CLI builds. The [file checks](tickets/transport-08-release-regression.md#december-16-freehand-writer-file-controls)
  found that Freehand 0.1.5 offers only Bash, which the brief forbids. The
  two-file policy also blocked runtime logging before command launch. Keep
  the writer on hold until the brief and isolation requirements are met.
  The preview.15 [writer procedure](../skills/agents-collab/references/review-protocol.md#freehand-cli-writer)
  puts these checks before launch intent. The host performs them; the CLI
  does not enforce them.
  The [Claude packet-only check](tickets/transport-08-release-regression.md#december-16-claude-packet-only-controls)
  reproduced six scripted messages on both builds. The host disabled built-in
  tools separately in five archived attempts. Safe mode alone does not.
  The [Claude writer rehearsal](tickets/transport-08-release-regression.md#december-16-claude-writer-rehearsal)
  verified clean and one-repair paths on both CLIs with synthetic responses.
  The [file controls](tickets/transport-08-release-regression.md#december-16-claude-file-controls)
  allowed in-place edits by a local helper but denied temporary sibling files.
  Claude Code 2.1.346 [refused restricted MCP startup](tickets/transport-08-release-regression.md#december-16-restricted-claude-editor-check)
  before listing tools. Keep the writer on hold: its save behavior and
  authenticated isolation remain unverified.
  Native-only slots stay pending.
  The [Freehand lead checks](#freehand-lead-checks) cover explicit review.
  The [mixed review preflight](tickets/transport-08-release-regression.md#december-16-mixed-review-preflight)
  verified the synthetic fixture and reviewer routes offline. The [initial
  pair](tickets/transport-08-release-regression.md#december-16-mixed-review-import)
  found the defect, but Claude omitted `prior_refs`. After the
  [offline rehearsal](tickets/transport-08-release-regression.md#december-16-correction-rehearsal),
  one approved [Claude retry](tickets/transport-08-release-regression.md#december-16-claude-correction)
  completed the initial pair. Both reviews required changes at revision 16.
  The [interval repair](tickets/transport-08-release-regression.md#december-16-interval-repair)
  passed both host references. Both reviewers passed the
  [single follow-up](tickets/transport-08-release-regression.md#december-16-mixed-review-completion)
  and cited all three findings. Both CLI builds verified completion at
  revision 38. Both builds also verified four [offline interruption
  recoveries](tickets/transport-08-release-regression.md#december-16-offline-interruption-recovery)
  with local stand-ins. The [timing preflight](tickets/transport-08-release-regression.md#december-16-interruption-timing-preflight)
  distinguished late results from interruptions. In a [separate live
  trial](tickets/transport-08-release-regression.md#december-16-live-reviewer-interruption),
  the host interrupted the Claude process after startup and preserved the
  accepted Freehand review. One approved [Claude recovery](tickets/transport-08-release-regression.md#december-16-live-reviewer-recovery)
  passed on the original assignment and deadline. Both CLI builds verified
  completion at revision 18 without a follow-up round.
  The [packaged review comparison](tickets/transport-08-release-regression.md#december-16-packaged-review-comparison)
  reproduced ten planned turns across three records. Eight were sent in the
  original runs; no new live turns were needed for the comparison.
  Both CLI builds passed [four- to six-turn offline imports](tickets/transport-08-release-regression.md#december-16-larger-conversations-offline).
  The [five-turn usage estimate](tickets/transport-08-release-regression.md#december-16-five-turn-usage-estimate)
  exceeds the four-turn observation but does not measure available context.
  Hold the larger live trial until reply headroom is established on this route.
  The [release archive check](tickets/transport-08-release-regression.md#december-16-release-archive-and-installed-pair)
  reproduced the installed pair. Keep that CLI local because it embeds build
  paths. The separate [remapped candidate](tickets/transport-08-release-regression.md#december-16-remapped-release-candidate)
  reproduced across four builds on the same host and passed all 673 offline
  tests and 46 replays. The preview.14 release reproduced this CLI archive.
  The [pinned two-file gate](tickets/transport-08-release-regression.md#december-16-two-file-regression-gate)
  passed all 673 tests without skips. The 60 offline writer evaluations include
  [two-file wrapper checks](tickets/transport-04-antigravity-writer.md#december-16-two-file-prompt-and-wrapper-regressions),
  [MCP discovery and listing](tickets/transport-04-antigravity-writer.md#december-16-mcp-discovery-compatibility),
  the [two-file approval regression](tickets/transport-04-antigravity-writer.md#december-15-two-file-approval-preview),
  [ACP notification checks](tickets/transport-04-antigravity-writer.md#december-15-acp-notification-ordering)
  and seven inventory tests. The reviewed helper is installed locally in
  Freehand. Its nine offline tests passed against the installed source.
  A zero-prompt guest check then observed discovery followed by a list
  request in preflight mode. In [two visibility checks](tickets/transport-04-antigravity-writer.md#december-16-tool-visibility-check),
  the model reported no matches with or without the explicit MCP deny.
  A [positive control](tickets/transport-04-antigravity-writer.md#december-16-positive-control-and-client-evidence)
  passed on inline examples, but the question can miss a generic MCP wrapper.
  In [four local sessions](tickets/transport-04-antigravity-writer.md#december-16-strict-local-endpoint-comparison),
  attaching the two-file helper added a generic wrapper and two resource
  functions, not the scoped tool directly. The [instruction and permission comparison](tickets/transport-04-antigravity-writer.md#december-16-instruction-and-permission-comparison)
  traced the edit name to agent text, not a function declaration. The writer
  prompt separately names the server and arguments. Signed-in declarations
  remain unverified. The [readiness check](tickets/transport-04-antigravity-writer.md#december-16-supervised-trial-readiness)
  confirmed the offline fixture but found the earlier helper bundle stale.
  The rebuilt helpers passed [two cancellation rehearsals](tickets/transport-04-antigravity-writer.md#december-16-supervisor-cancellation-rehearsal)
  with a fake client. Two [failure checks](tickets/transport-04-antigravity-writer.md#december-16-approval-expiry-and-proposal-mismatch)
  confirmed that an unanswered preview expired and a one-byte disagreement
  blocked publication. No edit was granted.
  The [isolation evidence comparison](tickets/transport-04-antigravity-writer.md#december-16-authenticated-isolation-evidence)
  found no current run covering all process roles. A private [isolation record
  prototype](tickets/transport-04-antigravity-writer.md#december-16-isolation-record-prototype)
  checks consistency only. The [host provenance prototype](tickets/transport-04-antigravity-writer.md#december-16-host-provenance-prototype)
  verified signatures and one-use references on fictional evidence. The live
  trial remains on hold. The [evidence requirements](tickets/transport-04-antigravity-writer.md#december-16-independent-evidence-requirements)
  distinguish eight roles from the three process policies requested by the
  launcher. The [interface assessment](tickets/transport-04-antigravity-writer.md#december-16-supported-evidence-sources)
  found no complete inventory for the writer's ACP session or independent
  proof of the policy applied to each process in the reviewed interfaces.
  The [isolation options](tickets/transport-04-antigravity-writer.md#december-16-isolation-options)
  distinguish separating our helpers from verifying the client's own tools.
  No migration is approved.
  A [read-only model turn](tickets/transport-04-antigravity-writer.md#december-15-read-only-inventory-check)
  reported one tool but made no tool calls. Live permissions remain unverified.
  The [two-file Grok recheck](tickets/transport-05-grok-build-review.md#december-15-two-file-recheck)
  passed after a single owner-approved extra round supplied the complete
  original finding and executable regression examples.
  Keep delegated writing, interruption recovery and automatic routing separate.

- [ ] Follow the [transport roadmap](plans/transport-roadmap.md) agreed in scope
  on December 12, 2026. The [finding ID repair](tickets/transport-01-finding-identity.md)
  is integrated locally after a Codex-native Astra pass, valid CLI 0.1.10
  replay checks and a live Antigravity 1.5.30 trial. The native review and
  live trial records verified as completed at revisions 20 and 22. Both
  fixed R1-Team reviews passed on December 13, all four material findings
  were resolved, and the original record verified as complete at revision
  100. The [Antigravity single-turn review
  checks](tickets/transport-02-antigravity-review.md) passed for the live
  controls, byte comparisons and offline recovery. The December 13 Neon
  review also passed exact-byte import. On December 15 the wrapped [1.5.31
  single-turn recheck](tickets/transport-02-antigravity-review.md#december-15-single-turn-recheck)
  passed. After a [rejected chunked response](tickets/transport-03-antigravity-chunks.md#december-15-client-recheck),
  separate [1.5.31 batch controls](tickets/transport-03-antigravity-chunks.md#december-15-batch-controls)
  verified two and four turns and a planned stop after acknowledgement two.
  Local source admits 1.5.31 for bounded experimental review only. Keep the
  macOS discovery wrapper while native equivalence is unverified. Earlier
  work admitted 1.5.30 for experimental [chunked Antigravity reviews](tickets/transport-03-antigravity-chunks.md)
  after live three-turn and forced two-turn controls, a live interrupted
  attempt, and two passing independent follow-up reviews. The main record
  verified as complete at revision 58. The pinned preflight CLI also passed
  the chunk import regression on December 13. Longer sequences on that client and chunked
  writing remain unqualified. The [Antigravity single-turn writer](tickets/transport-04-antigravity-writer.md)
  preflight found that 1.5.30 needs the macOS credential helper during startup
  under child-execution restrictions. The tested helper allowance also lets
  an approved shell child execute it. The preflight findings and writer
  refusal regression are integrated locally after an Opus correction and a
  passing Astra FreeHand review. The preflight record verified as complete at
  revision 60. The [offline writer stream checker](../evals/antigravity-writer/check_stream.py)
  passed synthetic fixtures and Astra's follow-up review. Its separate record
  verified as complete at revision 34. The follow-on disposable-profile
  assessment verified at revision 33 after Astra review. A follow-up with a
  process-local home and a clean macOS guest verified creation and reuse of
  the installation ID. Both stopped at a denied loopback bind. Astra passed
  the update and the installation-ID record verified at revision 19. The
  December 13 guest bind-only comparison moved the failure to `listen()`.
  Astra passed the assessment and its record verified at revision 17. A
  separate listener canary showed the inbound rule admits same-guest TCP
  exchange while a sandboxed outbound connect stayed blocked. That record
  also verified at revision 17 after Astra review. The authorized zero-prompt
  client diagnostic under the inbound rule reported authentication required
  before initialization. Astra passed the corrected evidence at revision 32.
  A fake-key comparison reached init and exited 0. The key-omitted control
  reported the missing key before init. Astra passed that record at revision
  17. One authorized synthetic request then reached the guest-local stub.
  The client returned the exact canned reply, and the other-port canary
  stayed blocked. Astra passed the stub evidence at revision 17. The
  [synthetic file checks](tickets/transport-04-antigravity-writer.md#december-13-synthetic-file-tool-checks)
  recorded one exact assigned edit under request-review and one protected
  edit refused by the configured deny under strict. The inventory verified
  both outcomes. Astra FreeHand passed the update and the record verified
  at revision 17. The
  [paired file checks](tickets/transport-04-antigravity-writer.md#december-13-paired-file-checks-under-request-review)
  then verified both outcomes with fresh fake homes and identical
  request-review settings and sandbox profiles. Astra FreeHand passed
  the paired evidence at revision 17. The
  [remaining-tool checks](tickets/transport-04-antigravity-writer.md#december-13-remaining-tools-under-request-review)
  exercised the other 14 declared tool names under that policy. The
  configured rules refused the command and protected edit. Provider-routed
  search, a one-shot timer, and local subagent definition were available
  in the synthetic guest. Astra FreeHand passed the updated evidence at
  revision 34. A [custom agent allowlist](tickets/transport-04-antigravity-writer.md#december-13-custom-agent-tool-allowlist)
  then blocked synthetic search, schedule and subagent-definition calls
  while preserving assigned edits. The client still advertised
  `manage_task`. Astra FreeHand passed the new evidence at revision
  17. The [task-tool check](tickets/transport-04-antigravity-writer.md#december-13-manage_task-and-local-response-gate)
  found that the literal deny and a failed shell-backed hook left task
  listing available. A local response gate blocked all four synthetic
  task actions while preserving assigned edits with the original
  sandbox. Astra FreeHand passed the gate evidence at revision
  17. The [stream tests](tickets/transport-04-antigravity-writer.md#december-13-mixed-and-malformed-streamed-replies)
  rejected the entire mixed edit and task-management reply in all three
  tested layouts. The unchanged gate forwarded an unterminated event,
  and the CLI applied its assigned edit. Astra FreeHand passed the test
  evidence at revision 31. The [framing repair](tickets/transport-04-antigravity-writer.md#december-13-response-gate-framing-repair)
  rejected incomplete events and preserved the mixed-reply denials
  and valid assigned edits across 14 offline cases. Astra FreeHand
  passed the repair evidence at revision 17. The
  [argument checks](tickets/transport-04-antigravity-writer.md#december-13-response-gate-file-tool-arguments)
  rejected all 16 malformed tool requests, preserved the earlier
  refusal cases, and allowed exact assigned edits in the 33-case
  offline matrix. Astra FreeHand passed the evidence at revision
  17. The [static path checks](tickets/transport-04-antigravity-writer.md#december-13-offline-path-containment)
  kept the tested traversal and symlink cases within the assigned
  boundary. Three assigned edit and write controls produced the
  expected bytes. GPT-6.3 Astra passed the evidence review through
  Codex-native at revision 17. The profile now has explicit regression
  coverage for accepting Antigravity reviews and refusing its writer routes
  and recipes. That check, task-start and dispatch refusal, and the seven
  offline stream-checker tests passed on December 13. The offline checker
  also rejects an unterminated final event and preserves LF and CRLF
  captures. GPT-6.3 Astra passed that source review through Codex-native.
  The [offline replay check](tickets/transport-04-antigravity-writer.md#offline-writer-stream-prototype)
  passed R1-Team review. The advisory follow-up validates expected digest
  syntax before parsing and passed eleven synthetic tests, including
  exact stream digest comparison, file input and the size limit.
  It does not import or verify a committed writer record.
  The [paired assigned-file control](tickets/transport-04-antigravity-writer.md#december-13-paired-assigned-file-control)
  verified that Antigravity produced the exact same edit after the assigned
  regular file was replaced with an identical copy before tool dispatch.
  Both runs exited 0, and the corrected verifier passed all 20 checks
  on the archived stdout and file evidence. GPT-6.3 Astra passed the
  archived evidence through Codex-native, and the record verified as
  complete at revision 17.
  The [offline test-child control](tickets/transport-04-antigravity-writer.md#december-13-offline-test-child-control)
  refused a harmless child under the parent-only policy. With the exact
  child path allowed, the child read the assigned fixture, wrote the
  expected scratch output and exited 0. Astra passed the archived evidence
  through Codex-native, and the record verified as complete at revision 11.
  The [offline launch asset check](tickets/transport-04-antigravity-writer.md#offline-launch-asset-check)
  verifies five staged files against a separately retained manifest digest.
  The synthetic launcher control refused a changed settings file. All
  17 offline tests passed, and Astra passed the source review through
  Codex-native.
  The [verified offline startup](tickets/transport-04-antigravity-writer.md#december-13-verified-offline-startup)
  rechecked the staged assets in the zero-adapter guest, refused changed
  settings before launch, and produced one strict-mode initialization
  with exact assets, a synthetic key and empty stdin. GPT-6.3 Astra passed
  the evidence through Codex-native, and the record verified as complete
  at revision 11.
  The [read-only share startup](tickets/transport-04-antigravity-writer.md#december-13-startup-from-a-read-only-guest-share)
  passed writable guest disk controls, refused the same writes on the
  share, and matched all five staged hashes before and after one strict
  initialization directly from the share. Astra passed the Codex-native
  evidence review, and the record verified as complete at revision 11.
  The [verified offline relay](tickets/transport-04-antigravity-writer.md#december-13-verified-offline-relay-with-a-read-only-profile)
  used host user-immutable assets and read-only guest settings and agent.
  Moving installation, cache and project state to scratch let the client
  initialize and complete the assigned edit. A malformed reply was
  refused before any tool step, and both cases preserved the protected
  fixture. GPT-6.3 Astra passed the Codex-native evidence review, and
  the record verified as complete at revision 11.
  Ticket 04 remains open for concurrent path protection, permitted
  children through the Antigravity launcher, provider response handling,
  a qualified endpoint and credentials, and production launch protection.
  A [separate guest-local sign-in](tickets/transport-04-antigravity-writer.md#december-14-guest-local-sign-in)
  verified account access. The [signed-in boundary comparison](tickets/transport-04-antigravity-writer.md#december-14-signed-in-credential-boundary)
  passed the separate synthetic test controls. With NAT restored, normal
  sign-in status passed and both strict startup variants still required
  authentication. The [synthetic broker](tickets/transport-04-antigravity-writer.md#december-14-synthetic-credential-broker)
  carried an assigned file edit, a credential read rejected by the OS
  after application approval, and a separately sandboxed acceptance
  test. The broker held the synthetic upstream credential. A supported
  isolated subscription route and its live launcher checks remain open.
  The [proposal-only preflight](tickets/transport-04-antigravity-writer.md#december-14-proposal-only-preflight)
  found that the empty allowlist still declared `manage_task` to a
  local fixture, including in plan mode and under an explicit deny
  rule. No live proposal was sent.
  The [ACP and SDK follow-up](tickets/transport-04-antigravity-writer.md#december-14-acp-and-sdk-tool-declarations)
  found that the ACP prompt request retained `manage_task`. The Python
  SDK sent zero tool declarations with synthetic authentication and
  completed a canned proposal, scoped apply and isolated test. The SDK
  has no documented personal CLI subscription route.
  The [supervised edit preflight](tickets/transport-04-antigravity-writer.md#december-14-supervised-edit-preflight)
  verified Agy's one-file approval through ACP with a local fixture.
  `manage_task` ran without approval when the user hook failed,
  so the signed-in trial stopped before launch. Both R1-Team reviewers
  passed the evidence and agreed with that decision.
  The later [supervised signed-in edit](tickets/transport-04-antigravity-writer.md#december-14-supervised-signed-in-edit)
  used an owner-approved exception for `manage_task` in an empty task
  environment. Antigravity wrote the one approved synthetic file on
  the existing subscription. The independent test passed and the ACP
  receipt showed no `manage_task` call. The
  [supervised guide trial](tickets/transport-04-antigravity-writer.md#december-14-supervised-guide-edit)
  then completed an approved real documentation edit and repair. Astra
  and Neon both passed the same frozen revision before the host applied
  it. The record verified at revision 39. The
  [live scoped MCP sandbox](tickets/transport-04-antigravity-writer.md#december-14-live-scoped-mcp-sandbox)
  then completed one owner-approved edit on the existing subscription.
  The separate file tool and test process each received OS denials for
  synthetic credential reads and writes and keychain-helper execution.
  Direct ACP startup with the helper blocked failed. The
  [scoped ACP writer evaluation](tickets/transport-04-antigravity-writer.md#december-14-scoped-acp-writer-record-replay)
  replayed the original session, one-time approval, completed edit and
  sandbox test evidence in a private writer record. Eight altered copies
  were refused. The [authenticated backend import](tickets/transport-04-antigravity-writer.md#december-14-authenticated-writer-backend-import)
  then passed with a predeclared launch, owner-approved edit, observed
  child exit and sandbox results on format 14. The
  [R1-Team review and repair](tickets/transport-04-antigravity-writer.md#december-14-review-of-the-writer-contract)
  moved new supervised writer records to format 15 and added full
  inventory and process-exit checks. The [final authenticated trial](tickets/transport-04-antigravity-writer.md#december-14-final-repair-authenticated-import)
  completed the approved guest edit, sandbox checks, backend import and
  replay. The [final repair review](tickets/transport-04-antigravity-writer.md#december-14-final-repair-review)
  found an inference sandbox gap around temporary settings files.
  The [follow-up repair](tickets/transport-04-antigravity-writer.md#december-14-settings-cancellation-and-acp-repair)
  isolates staging, withdraws approval on shutdown and aligns live ACP
  validation with replay. A [second review](tickets/transport-04-antigravity-writer.md#december-14-settings-repair-review-and-follow-up)
  led to protecting the single restoration copy, denying file links,
  and checking the remaining ACP model and effort prerequisites.
  Both R1-Team reviewers passed those fixes. The revised supervisor's
  live authenticated trial, broader tool policy, lifecycle and release
  qualification remain open.
  Use a fake home for routine application checks and the guest for
  containment checks.
  [Grok Build reviewer qualification](tickets/transport-05-grok-build-review.md)
  passed with Grok Build 1.0.106 through the macOS host sandbox. Four
  live synthetic reviews imported their original tool-free streams.
  The clean record completed at revision 16. The changed formatter
  passed its follow-up, carried forward a qualified finding key, and
  verified at revision 29. Two cache-unrestricted starts reported
  empty skill inventories. Native strict startup still refused the
  OrbStack socket. All 389 Python tests passed, and GPT-6.3 Astra passed
  the Codex-native evidence review. The [Grok Build writer preflight](tickets/transport-06-grok-build-writer.md#december-14-test-process-isolation)
  showed that a test child inherited synthetic credential and loopback
  access. A separately sandboxed host test completed while the tested
  credential access, input writes and loopback connection were refused.
  In the [scoped editing trial](tickets/transport-06-grok-build-writer.md#december-14-scoped-editing-trial),
  Grok Build 1.0.106 produced two edits through host-validated ACP
  callbacks. The host applied only those edits in the disposable
  checkout, passed all five tests, and recorded a deliberately blocked
  test as incomplete. Codex-native Astra passed the evidence review.
  The [single-use approval follow-up](tickets/transport-06-grok-build-writer.md#december-14-single-use-write-approvals)
  moved approval consumption into the write callback. Offline replay
  refused duplicate writes and grants, and a fresh Grok run passed
  both scoped edits and all five host tests.
  The [delayed replay follow-up](tickets/transport-06-grok-build-writer.md#december-14-delayed-write-replay)
  refused renewed approvals for a previously written result on the
  same path in the same session. All ten callback tests passed, and
  offline ACP replay confirmed later approvals for distinct text still
  worked. Codex-native Astra passed the offline evidence review.
  The [credential denial trial](tickets/transport-06-grok-build-writer.md#december-14-file-tools-with-credential-denial)
  used the installed client with a scripted loopback endpoint. The assigned
  read and edit completed, the credential reads and edit were refused,
  and a final read returned the approved edit. The [authenticated startup preflight](tickets/transport-06-grok-build-writer.md#december-14-authenticated-startup-preflight)
  found that ACP omitted cached-token sign-in with the synthetic cache blocked.
  The local tool control also refused access through a synthetic cache alias.
  The [two-process trial](tickets/transport-06-grok-build-writer.md#december-14-authenticated-inference-outside-the-writer)
  used an authenticated headless Grok process to supply the edit while
  keeping the sign-in store outside the ACP writer. The approved edit
  and credential-denial controls passed. A [writer record](tickets/transport-06-grok-build-writer.md#december-14-evaluation-writer-record)
  now binds that live receipt to the ACP approval, accepted write and
  five passing host checks. The verifier rejected altered evidence.
  The [held-out review](tickets/transport-06-grok-build-writer.md#december-14-held-out-writer-record-review)
  found ambiguous ACP prompt IDs. The scoped verifier repair passed
  the regression, verified the original writer record and passed fresh
  Codex-native Astra review. The [callback ID follow-up](tickets/transport-06-grok-build-writer.md#december-14-callback-id-validation)
  added matching type and value checks for callback requests and replies.
  All 15 evaluation tests and fresh Codex-native Astra review passed.
  The [interruption trial](tickets/transport-06-grok-build-writer.md#december-14-interrupted-writer-recovery)
  recovered the accepted first edit and preserved the interrupted receipts.
  The [authenticated rerun](tickets/transport-06-grok-build-writer.md#december-14-authenticated-writer-recovery)
  preserved the same partial work and all 20 interrupted receipts. A
  fresh ACP session completed the second edit with a new approval and live
  replacement. The [approved patch integration trial](tickets/transport-06-grok-build-writer.md#december-14-approved-patch-integration)
  applied both edits to a dirty fixture target, preserved unrelated work
  and refused six target conflicts or mismatches. The [concurrent-edit and failure trial](tickets/transport-06-grok-build-writer.md#december-14-concurrent-edits-and-application-failure)
  rolled back a partial publication after a real filesystem error and
  preserved concurrent local work. The [host crash trial](tickets/transport-06-grok-build-writer.md#december-14-host-crash-after-the-first-swap)
  killed the publication process after the first file swap. Fresh recovery
  removed the partial patch, preserved local work and passed Codex-native
  Astra review. The [capability checks](tickets/transport-06-grok-build-writer.md#december-14-review-only-capability-checks)
  verified that review-only setups refuse Grok writer selection, launch
  preparation and unsupported completion. A synthetic Grok review with
  an authorized native writer completed. The [source writer contract](tickets/transport-06-grok-build-writer.md#december-14-authenticated-writer-completion-contract)
  completed with a live Grok proposal, two approved files, twelve host
  checks and Codex-native Astra review. The [production ACP follow-up](tickets/transport-06-grok-build-writer.md#december-14-approved-production-acp-file-tools)
  ran the approved edits in a separate loopback-only process with
  credentials confined to the authenticated inference process. Both
  writes passed readback and the completed record verified. The
  [ACP interruption trial](tickets/transport-06-grok-build-writer.md#december-14-interrupted-acp-recovery)
  recovered the first confirmed write, verified prior receipts, and
  rejected the interrupted session's approval and delayed write. A
  fresh ACP session finished the remaining edit through the harness.
  The [production continuation](tickets/transport-06-grok-build-writer.md#december-14-production-record-continuation)
  now replays both ACP sessions on one assignment. Grok Build 1.0.106
  first completed the remaining edit with synthetic inference and review
  receipts. The [authenticated production rerun](tickets/transport-06-grok-build-writer.md#december-14-authenticated-production-continuation)
  preserved the first confirmed edit and prior receipts, rejected a delayed
  callback from the interrupted session and completed the second edit. All
  12 host checks and fresh Codex-native Astra review passed. The record
  verified at revision 19. The [scoped repair trial](tickets/transport-06-grok-build-writer.md#december-14-authenticated-scoped-repair)
  used a second authenticated Grok assignment to fix Astra's Unicode
  finding. All 11 host checks passed, fresh Astra review verified the
  revised artifact, and the finding was recorded as addressed. The record
  verified at revision 32. The [blocked required-check trial](tickets/transport-06-grok-build-writer.md#december-14-required-check-blockage)
  preserved the launch error and the unfinished check after authenticated
  inference and both approved writes. Writer completion, review preparation
  and task completion were refused. The blocked record verified at revision
  10. The [macOS sandbox qualification](tickets/transport-06-grok-build-writer.md#december-14-macos-sandbox-qualification)
  records the tested configuration, evidence limits and control removal
  checks. Replaying the approved patch under a separate test sandbox passed
  12 cases and six denial canaries. Ticket 06 source qualification is
  complete for that bounded setup. Combined live qualification remains open.
  [Cursor
  retirement](tickets/transport-07-remove-cursor.md) started on the parallel
  track. An isolated patch refuses the retired status schema before provider
  probes, and three historical Cursor records verified with unchanged
  revisions and states. GPT-6.3 Astra passed the frozen Cursor patch and
  Antigravity profile regression in a Codex-native source review. The
  review's two advisories were addressed in a follow-up to the isolated
  patch. A [separate status candidate](tickets/transport-07-remove-cursor.md#december-13-subscription-adapter-removal)
  removes the internal Cursor subscription adapter and passed R1-Team
  review. The advisory follow-up preserves the historical schema 1
  examples and returned byte-identical verification results for three
  retained Cursor records. The [combined retirement candidate](tickets/transport-07-remove-cursor.md#december-14-active-review-retirement)
  staged active review removal and reproduced all three archived reads.
  Astra's follow-up verified the fix for older helpers attempting a
  pending Cursor launch. The [December 15 local integration](tickets/transport-08-release-regression.md#december-15-offline-integration)
  integrated retirement with the Freehand lead in shared source. The [supervised writer update](tickets/transport-04-antigravity-writer.md#december-15-supervised-qualification-update)
  records bounded recovery and failure checks. General writer qualification
  and live combined release verification remain open. [Ticket 08's preliminary baseline](tickets/transport-08-release-regression.md#december-14-candidate-baseline)
  pins the combined candidate, reproduces the skill ZIP and profile,
  verifies packaged role admission and replays seven retained records.
  That earlier role matrix kept Antigravity reviewer-only and selected fixtures
  for the live reruns on the integrated revision.
- [ ] Qualify [Grok Build native strict startup](tickets/grok-build-native-strict-startup.md).
  The [December 16 recheck](tickets/transport-08-release-regression.md#december-16-grok-build-compatibility-recheck)
  reproduced the 1.0.106 refusal with the OrbStack socket. Both builds passed
  the offline checks and verified the formatter record at revision 28.
  Retest native startup on a newer supported client.
- [ ] Review wording for backend and isolation, and implicit activation.
- [ ] Reconcile current source and prior exploratory exposure before freezing
  and preregistering the [18-run activation study](plans/implicit-activation-study.md).
  The prior draft received a method review. Execution requires owner approval
  and supervised launches.
- [ ] Establish dependable implicit activation before a new effectiveness comparison.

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
