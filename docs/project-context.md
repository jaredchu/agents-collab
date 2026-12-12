# Project context

## Purpose

Agents Collab is a Codex skill for delegating coding work and getting
independent reviews across providers. The public journal describes the design
and experiments. [Public journal](https://agents-collab.com) ·
[Source repository](https://github.com/jaredchu/agents-collab) · [Project history](history.md)

The owner approved this description on 2026-12-08 after two independent
wording reviews. The beta homepage leads with the qualified workflow for
requesting a Claude review from Codex. [README](../README.md) · [Homepage source](../website/index.html)

The owner-confirmed product target is dependable implicit activation for
appropriate teamwork. The [public routing gate](../evals/automatic-routing/2026-11-09/report.md)
missed both required collaboration routes on ordinary prompts. Separate
explicit-invocation diagnostics matched all three expected routes. Explicit
invocation remains the supported fallback.

## Boundaries

- The MIT-licensed [skill package](../skills/agents-collab/SKILL.md)
  includes the profile wizard, workflow and optional backend helpers. The
  workflow targets a Codex lead. Claude CLI can write or review. Antigravity
  and Grok Build support packet-only review, with Cursor retained for legacy
  profiles. Other leads need validation.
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

The [Experiments page](https://agents-collab.com/experiments/#matched-effort)
summarizes the matched Opus review and writer trials on synthetic fixtures.
The [Antigravity transport note](https://agents-collab.com/experiments/#neon-import)
records the preview.8 fixture in which Neon found the planted defect but the
CLI refused import because the saved session lacked the evidence to verify it.
[Matched trials](experiments.md#5-matched-review-effort-pilot) ·
[Transport verification](verification-history.md#observed-neon-import-boundary-on-preview8)

### Astra model comparison through FreeHand

On December 12, 2026, GPT-6.3 and GPT-6.2 Astra used FreeHand 0.1.5 with
preview.13 and CLI v0.1.10. Each passed all nine checks on the same two-file
invoice repair, including a clean patch replay. Each passed the clean review
fixture and found the seeded pagination regression. All six first-attempt
imports verified. The report includes both patches and all four review
outcomes and retains the scope of the small matched comparison.
[Protocol and results](../evals/astra-freehand-model-comparison/2026-12-12/results.md)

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
for consumers that need Cursor.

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
[Cursor setup](guide.md#add-a-cursor-reviewer)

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

### Preview.10 candidate

The preview.10 candidate packages the selector fix and reuses the
published CLI v0.1.7 archive. A fresh Codex CLI preflight using the
candidate ZIP passed on the first selector call. Both asset checksums,
the website build, and all 309 Python tests passed. The tested beta
scope stays limited to explicit review with manual records and one
configured Claude CLI reviewer.
[Candidate notes](releases/v0.2.0-preview.10.md)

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
  Version 1 JSON remains available explicitly.
  A [project review retry](plans/grok-build-migration.md#project-review-retry)
  passed on the four-file JSON contract and imported under a verified macOS
  host sandbox. The executable checks now share banner fixtures and controlled
  Grok startup settings, including for the legacy `agent` version probe.
  The status report retains confirmed sign-out through a shutdown failure, and
  the dashboard clears prior plan and quota. The [legacy Cursor setup](guide.md#add-a-cursor-reviewer)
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

- [ ] Qualify [Grok Build native strict startup](tickets/grok-build-native-strict-startup.md).
  Grok Build 1.0.106 still refused startup when the OrbStack Docker socket
  resolved outside the native deny list.
- [ ] Review wording for [subscription-status scope](tickets/clarify-subscription-status-capabilities.md),
  backend and isolation, and implicit activation.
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
