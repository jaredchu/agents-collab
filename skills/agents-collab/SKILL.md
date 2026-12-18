---
name: agents-collab
description: For interactive Freehand sessions, use proactively at the start of substantial coding (sustained multi-file work, shared logic or interface changes), consequential work (security, privacy, safety boundaries, data integrity, production behavior, external claims), or requested multi-model or independent review. Routes through the user's configured collaboration profile. Skip small routine changes the lead can verify alone. Claude CLI can collaborate. Antigravity and Grok Build CLIs can review when their transports are available. FreeHand can write or review experimentally with CLI records. Use the commit attribution reference for requested AI commit credit.
---

# Agents Collab

The lead owns scope, integration and the final report. Profiles supply
preferences within existing authority. Freehand is the primary lead for explicit
review of an existing change. Other leads are best effort. Standalone
Claude Code can use the attribution helper. Backend
helpers record work. The host dispatches workers, supervises deadlines and
checks what actually ran.

## Lead and reviewer roles

The interactive Freehand session is the `host`, not an independent reviewer.
Use a fresh reviewer session and a neutral packet. Start with one configured
`claude-cli` reviewer and manual records, or use a compatible CLI backend
for a separate [Freehand reviewer](references/review-protocol.md#fresh-freehand-cli-review).
The `freehand-cli` transport names a worker, not the lead. It requires CLI
records; a Freehand lead alone does not. Neither route requires Codex.

Before creating an assignment, check that this host can actually dispatch
and supervise it. `codex-native` needs native delegation tools. If a required
route is unavailable, name the missing capability and leave the work pending.
Do not substitute another transport, count a self-review, or start another
record to bypass a frozen reviewer. On resume, verify the existing packet,
artifact and receipt before reusing a result. Never redispatch completed work.
This review route does not qualify automated writing or scheduled sessions.

Live writing by a delegated `freehand-cli` worker is on hold. Check the
[writer prerequisites](references/review-protocol.md#freehand-cli-writer)
before creating a writer assignment, including when a recipe selects the worker.

A separate [experimental scheduled host](references/scheduled-worker.md)
can supervise one recorded packet-only assignment with a preapproved isolated
runner. No runner or grant is supplied; scheduler metadata alone never permits
dispatch. Keep scheduled work pending unless separately authorized and tested.

## 1. Classify

For attribution only, follow the
[commit attribution policy](references/commit-attribution.md) under the
repository's rules. Skip collaboration records.

Choose solo work, implementation with review, review of an existing artifact,
or an explicit writer or review recipe. Apply task and project definitions
first. By default, small work is localized and mechanical with clear
acceptance criteria. Substantial work requires sustained work, investigation
or coordination across logic or interfaces. Consequential work affects
production behavior, security, privacy, data integrity, external claims or
an approval boundary. Assess size and consequence separately. Add a separate
architect only when the task calls for one.

Take the routine solo exit only for small, non-consequential work with no
requested or required delegation or review. It needs no backend, profile
read or task record. For substantial or consequential work, and for explicit
assignments, resolve applicable writer and review requirements and profile
routing before deciding whether the lead can stay solo. For a routine task
explicitly opted into one recorded review, select the backend first and then
use the CLI's [explicit routine-review route](references/backend.md#explicit-opt-in-for-routine-tasks).

## 2. Select the backend before collaboration

Before creating task state, freezing a packet or dispatching, inspect the
successful result of `python3 -B <skill-dir>/scripts/backend.py status`.
Use the default selector unless the user or binding task instructions
explicitly supply a backend selector for `--config FILE`. Pass a supplied
collaboration profile separately as `--profile FILE`. Use supplied normalized
absolute paths verbatim as quoted flag values. See
[selector arguments and path errors](references/backend.md#identities-and-arguments).

- **`mode: cli`** — follow the [recorded workflow](references/backend.md#initial-cycle).
  Use `start`, `context` and `assignment` before dispatch, including for native
  workers. Check the [backend limits](references/backend.md#conservative-limits)
  when a requirement needs stronger timing or evidence.
- **`mode: manual`** — follow the
  [manual workflow](references/review-protocol.md#dispatch-from-manual-records).
  Check `blocked_transports` before preparing the affected packet.
- **Error or unrecognized result** — stop the affected collaboration and report
  the blocker.

Record the selected mode and path privately. Keep the selected backend,
record identity and review count through interruptions. If an operation fails,
preserve state and resolve the failure within that record. Install or enable a
backend only with explicit authorization.

## 3. Resolve assignments

Apply the [choice order](references/configuration.md#choice-resolution) using
the task and project instructions and the selected profile. Follow the
[profile loading](references/configuration.md#location-and-loading) and
[validation](references/configuration.md#fields) rules.
Resolve missing choices from explicit instructions, then ask only for a
necessary choice. Run the setup wizard only on explicit request. Resolve an
[explicit writer recipe](references/configuration.md#writer-recipes) before
dispatch. Use host evidence before skipping a candidate.

Keep required writers and reviews pending when their approved path is
unavailable. Continue solo only when the task allows it and the assignment was
a preference. Honor explicit reviewer names and preserve independence.

Before creating state, verify the resolved private records root against the
repository and permitted storage, including when using explicit assignments
without a profile. For CLI records, use the
[read-only storage preview](references/backend.md#identities-and-arguments)
for both record and host paths. Report an actual storage conflict before
creating task state.

## 4. Check access, effort and timing

Before dispatch, verify the exact model, effort control, existing authorized
access and permitted tools. Resolve unavailable requirements explicitly.
Require explicit authorization for a substitute model, effort, transport,
account or paid API path. Record requested controls, interface acceptance
and runtime observations separately.

Give the worker a defined scope, editable files or read-only intent, acceptance
criteria, neutral sources and a time bound. Follow the documented
[effort](references/configuration.md#lead-effort-inheritance) and
[timing](references/configuration.md#assignment-timing) rules. Advisory timing
allows an overrun to be recorded. A required deadline needs a real supervisor
or the assignment stays blocked. Persist assignment identity, original
deadline, enforcement and launch intent before dispatch. Reconcile an
uncertain launch or handoff before retrying. Retry only after confirming
absence, with the same assignment and deadline.

If the lead hits quota, checkpoint and stop. If Claude hits quota,
retain the unfinished stage and receipts, and offer the owner the choice to
wait or, only on a host with native delegation, continue with an available
configured Codex model. Continue only with explicit recorded approval and
confirmed absence of the old invocation.
Preserve the original assignment slot, deadline and experiment status. Use
[CLI continuation](references/backend.md#quota-aware-continuation) with CLI
records or the [manual continuation](references/review-protocol.md#dispatch-from-manual-records)
procedure in manual mode.

## 5. Review, fix and finish

Keep one writer per artifact. Coordinate overlapping edits and freeze timing
through the [shared checkout handoff](references/review-protocol.md#shared-checkout-handoff).
Set the full editable scope before writing and freeze the complete final
change after the writer finishes. Follow the
[coverage guard](references/backend.md#review-coverage-guard) for CLI records
and report any task work outside scope. Use the
[neutral packet](assets/review-packet.md) and give all required initial
reviewers the same frozen inputs in fresh sessions without writer or peer
history. Establish actual permissions and isolation separately.

With CLI records, follow the [recorded transport procedure](references/backend.md#dispatch-a-recorded-assignment)
for every delegated assignment, including native workers. Check transport
prerequisites before recording launch intent, then pass the renderer's exact
payload, resolved controls and session settings. Import the reviewer's terminal
result under the [review contract](references/backend.md#review-contract) and
transport witness rules. In manual mode, use the
[manual dispatch procedure](references/review-protocol.md#dispatch-from-manual-records).
In both modes, send the exact assignment ID and packet and artifact SHA-256
hashes for every dispatch. Retain the actual invocation and terminal result,
and record uncertainty about delivery and controls.

Record every initial result against the frozen identity before sharing findings
or making repairs. The assigned writer handles material fixes. A material fix
from the coordinator requires explicit writer handoff and applicable review.
Allow one initial round plus the configured `max_followup_rounds`. Stop at
the cap and report unresolved material issues. Follow the
[disposition rules](references/review-protocol.md#disposition-fixes-and-stopping)
for round accounting. To extend the configured cap in CLI mode, use the
[owner-authorized amendment procedure](references/backend.md#task-review-allowance-amendment).
Use the [completion gate](references/backend.md#dispositions-and-completion)
for CLI records.

Keep the packet, essential receipts, findings, dispositions and
[resume state](references/review-protocol.md#private-resume-state-and-project-handoff)
in the private task directory. Keep credentials, login output and transcripts
out of task records. Read existing state before resuming and reuse completed work
against its verified identity.

Use Context Docs when available and authorized, or the project's documentation
convention, for durable decisions, verified behavior, material risks and
remaining work. Preserve earlier evidence and
include attribution where the task or evidence requires it. Report findings,
checks and material limits. For authorized Git commits, apply the repository's
[opt-in commit credit policy](references/commit-attribution.md).
