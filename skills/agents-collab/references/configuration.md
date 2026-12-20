# Collaboration profile contract

This is the version 1 contract. The executing agent interprets it; neither
Codex nor Claude automatically applies these JSON fields as native settings.
The package includes a structural validator (`scripts/validate_profile.py`), an
interactive setup wizard (`scripts/setup_profile.py`), inert templates and
optional backend/installer helpers. No helper dispatches or supervises models.

## Interactive setup

On explicit user request, never silently during other work:

```sh
python3 path/to/agents-collab/scripts/setup_profile.py [--output PATH] [--dry-run] [--replace]
```

The wizard keeps the lead as `host`/`current`/`inherit` and asks for a writer
(current lead or a delegated model ID with `codex-native` or `claude-cli`), zero
or more reviewers, each agent's reasoning request, a profile label and
`records_root`. The delegated reasoning menus include an explicit `auto` option. The wizard uses
`supported-control`, `existing-authorized-access`, advisory example bounds and
one follow-up round; edit the file to change them. With reviewers, default
consequential review is `single`; with several, it adds a named recipe listing
all of them, which applies only when requested. It validates with the bundled
validator, previews, and writes only after confirmation (default
`~/.config/agents-collab/profile.json`, mode 0600, atomic, no backups). It
keeps an existing profile unless `--replace` is given and confirmed, and never
follows or replaces a symlink or nonregular target. It requests no credentials
and calls no model. A generated profile establishes structure only, not model
availability, supported effort, access or records-path isolation.

For manual review from Freehand, choose `claude-cli` with existing access.
The wizard does not offer an experimental [Freehand reviewer](review-protocol.md#fresh-freehand-cli-review).
Configure that worker explicitly in the profile with CLI records; keep the
interactive lead as `host`.

## Location and loading

Optional executable-backend preferences live separately in
`~/.config/agents-collab/backend.json`; they are not v1 collaboration-profile
fields. The backend installer can enable an explicitly installed CLI without
rewriting the profile. See [the backend procedure](backend.md). With no backend
setting, this skill keeps its manual procedure. Do not add backend keys to this
profile or silently migrate it.

Use an explicit profile path supplied by the user; otherwise use
`~/.config/agents-collab/profile.json`. Read only that file. User defaults
remain outside project repositories and outside the distributed skill. A team
may explicitly select a shared profile in its own project; keep credentials,
private paths and individual preferences out of that shared configuration.
Never export a user's profile into a project automatically. Example profiles
are templates, never executable defaults or auto-selected policy.

Resolve `~` for the current owner, not a repository author. Derive project/task
directory names from safe single path components and create unique task IDs.
Never accept traversal, separator injection or a task-selected storage root.
Respect existing storage rules; unavailable required storage is not permission
to fall back elsewhere. Avoid personal/account identifiers in project outputs.

## Fields

| Key | Meaning |
| --- | --- |
| `version` | Integer `1`; stop profile resolution on another version |
| `name` | Profile label, not a model instruction |
| `agents` | Named entries: exact model, transport, reasoning selection |
| `routing.small_writer` | Agent name or `current-session` |
| `routing.substantial_writer` | Agent name or `current-session` |
| `routing.writer_recipes` | Optional named lists of delegated writers in preference order, used only on explicit request |
| `review.on_consequential_work` | `single` or `none`; project/task requirements still apply |
| `review.candidates` | Ordered configured agents for default review selection |
| `review.prefer_different_model` | Choose an available different model by default; never replace explicit names |
| `review.recipes` | Named lists of reviewers, activated by explicit request or applicable policy |
| `review.max_followup_rounds` | Nonnegative integer after one initial round |
| `effort_check` | `supported-control` or the stronger `runtime-attestation` requirement |
| `access` | `existing-subscriptions` or `existing-authorized-access`; no new access or fallback |
| `bounds.enforcement` | `required` for a supervised deadline, or `advisory` for a labeled target; binding task/project limits still apply ([timing](#assignment-timing)) |
| `bounds.writer_minutes` | Positive integer, per delegated writing/implementation assignment |
| `bounds.reviewer_minutes` | Positive integer, per reviewer assignment |
| `bounds.review_output_words` | Positive integer, target for concise findings |
| `records_root` | Private root outside the project repository |

Reject missing required keys, unknown keys, invalid types or agent references
before dispatch. Run the validator on the selected profile before any dispatch:

```sh
python3 path/to/agents-collab/scripts/validate_profile.py PROFILE.json
```

Exit status 0 means the structure matches this contract. Status 1 means invalid
profile content: malformed JSON, invalid UTF-8, a file over the size limit or
an invalid structure, listed by field where possible. Status 2 means an OS
error, unreadable or nonregular input (such as a directory or FIFO) or a
command-line usage error. A symlink to a regular file is followed. Treat any nonzero result as a
configuration issue to resolve with the user. Do not repair or rewrite the
profile silently. The validator reads JSON only. It does not check model
availability, credentials, reasoning controls, permissions or the resolved
records location, and it does not expand `~`. If Python is unavailable, apply
the same rules manually and report that mechanical validation did not run.

Every top-level key listed above is required. Every listed section field is
required. Empty candidates/recipes are valid only when no review is configured.
`on_consequential_work: single` needs at least one candidate. Duplicate keys,
booleans in integer fields and non-integer numbers are errors. Each agent has
exactly `model`, `transport`, `reasoning`. Agent and recipe names use 1-40
letters, digits, `_` or `-`; `current-session` is reserved for routing. Recipe
names map to nonempty, unique lists of configured agents. Duplicate agents in a
recipe are configuration errors, not two independent reviewers. Candidates and
recipe members cannot be a `host` agent, because the lead is not a fresh reviewer.

`model` is an exact identifier or `current`. `current` with `transport: host`
means the existing lead; it does not request a model switch or a fresh reviewer.
In v1 `current` is valid only with `host`, and `host` requires `current`: the
skill cannot switch the lead's model. State a required lead model in task or
project instructions instead. At most one agent may use `host`. Model
identifiers contain no whitespace and cannot start with `-`.
Allowed transports are `host`, `codex-native`, `claude-cli`, `antigravity-cli`,
`antigravity-cli-writer`, `grok-build-cli`, `grok-build-writer` and
experimental `freehand-cli`.
Freehand is the primary interactive lead for explicit review of an existing
change. Keep the lead as `host` with model `current` and effort `inherit`.
A separate `freehand-cli` entry is a worker.
`codex-native` requires native delegation tools; the Freehand CLI alone does
not provide them. The remaining delegates require their authenticated CLIs.
`antigravity-cli`, `grok-build-cli` and `freehand-cli` support
packet-only review. FreeHand also supports experimental writer assignments.
Antigravity, Grok Build and `freehand-cli` workers require CLI records.
The backend must advertise the corresponding transport and must advertise
`freehand_writer` for FreeHand writing.
The explicit `grok-build-writer` transport requires `grok_writer: 2`.
Select it directly with `grok-4.7` and `medium` effort. This adapter requires
Grok Build 1.0.106 or 1.0.116 on macOS arm64. The host must keep the same
client version through all stages, including resume. The record does not
verify version continuity. The ACP file turn preapproves reads only. Never add
`--allow Edit`: each exact replacement needs its own permission request.
Reviewer slots and writer recipes refuse this transport.
Select `antigravity-cli-writer` directly with `gemini-4-neon` and `medium`
effort. Require `sandbox-boundary` and independent review. Verify the
[writer capability](backend.md#supervised-antigravity-writer) for the selected
scope: `agy_writer` 2 or later for one existing file, 3 or later for two, or
4 for creation with scratch. This is supervised only.
[Supervised Antigravity writer](backend.md#supervised-antigravity-writer)
Unsupported transports
block the affected assignment; do not silently substitute an adapter.
Other leads are best effort. Loading this skill does not establish access to
a worker or change an existing record’s frozen transport.

`reasoning` accepts `inherit`, `interface-default`, `auto` for delegates, or a
lowercase level the selected model and interface support. `default` and `current`
are ambiguous and rejected. The wizard defaults delegates to `interface-default`.

- `inherit` keeps the host lead on the current session's effort and gives a
  delegate the [lead's captured effort](#lead-effort-inheritance).
- `interface-default` uses the delegate interface's own setting. For Claude
  CLI and Antigravity CLI, omit the per-invocation effort option. An Antigravity
  model slug with an effort suffix pins that effort. Use a base model ID when
  configuring Antigravity with `auto` or `inherit`, or a suffix matching the
  resolved effort. Use `interface-default` to retain
  the behavior of older profiles that used `inherit` to omit an effort override.
- `auto` selects Medium or High from the [sealed assignment scope](#opt-in-automatic-effort).

The retired `cursor-cli` transport is readable in historical records.
Remove or replace all `cursor-cli` agent entries, even unused ones. Explicitly
select an available reviewer, update candidates and recipes, then validate the
profile. No profile is migrated automatically.

For `grok-build-cli`, choose an exact ID from the isolated `grok models`
preflight. A supported concrete or resolved level is passed via
`--reasoning-effort`. `interface-default` omits the option. The experimental
review workflow requires existing OAuth sign-in.

For `grok-build-writer`, the host runs `backend.py grok-writer-run` after
recording launch intent. The subprocess receives a frozen text prompt
and proposes exact replacements. After approving the full-file digests,
the host runs `backend.py grok-writer-acp` in a separate sandbox with a
loopback-only relay. Completion requires the approved ACP writes and
readbacks, passing checks on the same bytes and independent review.
With `grok_writer_recovery: 1`, a [verified interrupted file turn](backend.md#grok-build-dispatch)
can resume once on the original assignment. Never rerun inference for this step.

For `freehand-cli`, choose an exact model available through the authorized
FreeHand connection. A concrete or resolved effort is passed with `--effort`.
`interface-default` uses the client's default. The experimental procedure uses
the existing ChatGPT sign-in in an isolated runtime.

Check support and acceptance of any concrete level. With `supported-control`,
record unavailable runtime effort as unknown. With `runtime-attestation`, stop
the affected run unless independent runtime evidence establishes the level.
This stronger option may be unusable on a particular interface; a model's own
assertion cannot satisfy it. An inherited lead setting needs no invented dispatch
control; an explicitly required lead effort must still be checked or resolved.

The private directory layout is fixed as `{project}/{task}/collaboration` under
`records_root`. Project handoff always contains durable outcomes. Neither is a
configurable policy switch in v1. Fallback behavior is deliberately absent: an
unavailable required assignment needs a new authorized choice, not an automatic
alternative. The portable example's storage location is illustrative; choose a
root compatible with the actual owner's storage rules before running it.

`records_root` must be absolute or start with `~/`. It cannot be relative, use a
`~user` form, contain `.`/`..` components or control characters, or be the
filesystem root or home directory itself. These are lexical checks. Before
creating records, the executing agent must expand `~` for the current owner,
resolve the actual directory and confirm it is outside the project and any
shared repository. A symlink can defeat a lexical check.

That confirmation is a dynamic lead check on the final target, not something the
validator enforces. Resolve the full task directory
(`{records_root}/{project}/{task}/collaboration`), following symlinks in every
existing component, and the actual project root. Reject the target if either
path contains the other. A `records_root` that is merely an ancestor of
project trees is not a collision by itself; the final task directory decides.
Complete this check before creating any directory, file or symlink, and stop
if either path cannot be resolved. CLI storage validation checks the actual
record, host and output directories for Git markers and repositories discoverable
from those paths. It accepts only an ordinary Git absence; explicit `GIT_DIR`
or `GIT_WORK_TREE`, permission or ownership errors, unrecognized Git output and
timeouts block storage. If an externally attached worktree covers a path without
discoverable Git metadata, choose private storage outside that worktree.

Create the task record only when collaboration actually begins. The
[task-state template](../assets/task-state.json) is a starting point, not a
schema or a requirement to record solo work.

## Writer recipes

Add `writer_recipes` inside `routing`. Its values are nonempty ordered lists of
distinct configured `claude-cli`, `codex-native` or experimental `freehand-cli`
agents. This fragment uses two agent names already defined in `agents`.

```json
{
  "routing": {
    "small_writer": "current-session",
    "substantial_writer": "primary-writer",
    "writer_recipes": {"E-Team": ["primary-writer", "fallback-writer"]}
  }
}
```

“Use E-Team to write at High” selects one writer and requests `high` for this
run, including any authorized fallback. Without an explicit effort, use the
selected agent's normal effort. The saved agent settings and `review.recipes`
keep their usual meanings. Review the finished artifact in fresh assignments.
An explicit review team includes all of its named reviewers.

The host checks each candidate's approved access, model and effort before launch.
Select the first available writer in order and record why any earlier candidate
is unavailable. If a writer already started, retain its receipts and partial
work and establish that its invocation ended before handing off. Falling back
after launch in CLI mode uses the existing authorized Claude-to-Codex
continuation and the next candidate in the frozen recipe. An unfavorable review
goes through the ordinary repair cycle with the active writer. Recipe membership
grants no new access, spending, isolation or publication authority.

Use the [writer recipe procedure](backend.md#writer-recipe-runs) with an enabled
backend that advertises `writer_recipes` support. In manual mode use the read-only
planner, record the resulting recipe and run effort in the private task state,
and apply the ordinary manual assignment, timing and handoff rules.

## Choice resolution

1. Apply the actual system/organization/project/user instruction hierarchy.
2. Within remaining choices, honor explicit current model, effort and review recipe.
3. Use binding task/project requirements, then personal profile defaults.
4. Keep the current session's model for `current`. For effort, use the lead's
   current setting for `inherit` and the interface's own setting for `interface-default`.

This list is a preference-resolution procedure, not a replacement instruction
hierarchy. If a project mandates a writer and the profile prefers another, use
the mandated writer. If an explicit user request conflicts with another binding
rule and its authority is uncertain, surface that conflict without silently
rewriting project policy. Profiles never authorize production or publication.

For default single review, choose the first usable candidate different from the
writer model when preferred. Do not use the current lead as a fresh reviewer.
Compare canonical model IDs where the interface supplies them, otherwise exact
requested IDs. Different IDs establish only model selection diversity, not
different vendors, architectures or statistically independent errors. If the
actual writer identity is unknown, do not claim this comparison was established.
If only the writer's model is usable and different-model selection was merely a
preference, disclose that limitation and use a fresh session only when permitted;
if diversity is required by the task/project, stop. Explicit pairs retain the
requested models. A same-model fresh review is session-independent, not evidence
of model diversity. Do not count a writer's own session as independent review.

Quota interruptions use the host choice and [recorded continuation](backend.md#quota-aware-continuation).
An explicit task-local Codex selection may supplement an old frozen profile
without editing it or changing an existing alias. Keep the logical slot, original
selection and replacement identity distinct. This permission is not a default
model change, access grant or experiment-condition waiver.

## Configuration versus native defaults

Codex's native model/subagent settings and Claude's CLI flags set actual runtime
preferences. This profile tells the skill which settings to request and check.
It cannot retroactively change the active lead's effort or enforce permissions.
Do not edit a host configuration as an incidental part of using this skill.

Choose model entries, reasoning settings, storage and bounds for the actual user
or team. No particular model, vendor pair, effort level or storage convention is
mandatory. The example's numeric bounds are illustrative, not universal limits.
Profile settings do not relax an existing instruction requiring stronger proof.

## Lead effort inheritance

For a delegate with `reasoning: inherit`, confirm the active lead session's
concrete effort from its current control or the user's confirmation of the
current selection. A profile preference, model name or default alone does not
establish the running lead's effort. Check that the delegate's model and
transport accept that level. If it is unknown or unsupported, pause dispatch
until the user confirms the current lead effort or selects a supported level.

Pass `--lead-effort LEVEL` to the CLI backend's `assignment` command. The
backend stores the level in the launch intent and returns it in
`effort_resolution.resolved`. In manual mode record the level and its source
in the private assignment before launch. Apply the exact accepted level with
the native effort control or Claude CLI's effort option. Reuse the captured
level on retries of that assignment. Capture the active lead effort again
for a new assignment, including a replacement. The setting only carries the
effort level. Freshness and review independence rules still apply.

## Opt-in automatic effort

Set `"reasoning": "auto"` on a delegated agent in the profile or select `auto`
in its setup menu. The same agent entry can write or review on separate
assignments, subject to the existing review independence rules. The lead can
keep `"reasoning": "inherit"`.

- **Medium** applies when the declared editable scope names exactly one file
  and the sealed source contains only that same regular file.
- **High** applies to cross-file assignments, directory scopes, incomplete
  scope declarations, and any other assignment that fails the Medium condition.

Medium and High are the only levels `auto` selects. Use an explicit supported
level when a task or project calls for a different effort. For levels such as
`xhigh`, use the exact value accepted by the model and interface.

Resolve effort after freezing the assignment packet and before dispatch. With
the CLI backend, `assignment` returns `effort_resolution` with the request,
concrete level, policy and basis. Dispatch renderers also return it for `auto`
assignments they support. In manual mode record the same fields in the private
assignment before launch. Pass `effort_resolution.resolved` to the selected
interface after checking that it supports the concrete level. Record acceptance
separately and pause the assignment if the interface cannot accept the level.
Reuse the resolution for retries of the same assignment and frozen packet.

## Opt-in automatic review effort

Reviews use the [same Medium–High scope rule](#opt-in-automatic-effort) as
writing. Resolve it from the sealed review packet after the writer finishes.

## Assignment timing

This section is the canonical timing definition; other files link here.

| Term | Meaning |
| --- | --- |
| Assignment | One writer or reviewer job with a stable ID, packet and allowance (`writer_minutes` or `reviewer_minutes`) counted in wall-clock time from its first launch |
| Invocation | One host session/process running an assignment |
| Retry | A new invocation of the **same** assignment after the previous invocation is reconciled and actually absent; same ID, same original deadline, no new allowance |
| Backend handoff | Explicitly approved replacement execution for an unfinished interrupted slot; new linked assignment ID, same sealed contract and original deadline; no new allowance |
| Fix assignment | A **new** writer assignment for review-driven changes, started only after every required reviewer finished the current round; it gets its own allowance |
| Follow-up round | Review of the changed artifact by the fixed reviewer set; consumes one of `max_followup_rounds`; each reviewer gets a new assignment and allowance |

Waiting for reviewers neither starts nor consumes a fix assignment. Interrupted
or resumed time still counts against the assignment that was running. Retries,
renamed tasks and replacement reviewers never reset the deadline or review cap.

**Advisory** (`bounds.enforcement: advisory`) is a labeled target, not authority
to stop work solely because it expired. Monitor where practical. At expiry,
record the overrun and its reason, report it, and let the invocation continue
cooperatively unless an explicit binding task/project limit or the user says to
stop. Never silently convert an advisory target into a hard cutoff, and do not
describe an advisory run as technically time-limited.

**Required** (`bounds.enforcement: required`) needs a real supervisor before
launch: for example a parent subprocess timeout that can stop a CLI invocation,
or a supported harness deadline. A deadline field, prompt or periodic manual
check is not enforcement, and not every native subagent interface offers one.
At expiry the supervisor stops the invocation; the lead checks for surviving
processes, records the outcome and reports exhaustion without retrying. If no
supervisor is available, block that assignment until a compatible path or an
explicit authorized timing change exists. The enabled record-only CLI backend
cannot validate a supervisor: it refuses launch intent under required timing
(and under `runtime-attestation`), and there is no manual fallback for that task.

Worked example (advisory, `writer_minutes: 18`, `reviewer_minutes: 8`,
`max_followup_rounds: 1`, two required reviewers):

| Time | Event |
| --- | --- |
| 10:00 | Writer assignment `write-1` launches; target 10:18 |
| 10:07 | Its invocation crashes. The lead confirms the old process is gone, then retries `write-1` at 10:09; target is still 10:18 |
| 10:18 | `write-1` is still working: record and report the overrun, continue cooperatively |
| 10:21 | `write-1` completes; the artifact is frozen and the initial review packet sealed |
| 10:22 | Initial round: `review-a` and `review-b` launch, each targeting 10:30 |
| 10:26 | `review-a` finishes. Waiting for `review-b` does not start a fix assignment |
| 10:29 | `review-b` finishes; the initial round is complete |
| 10:31 | New fix assignment `fix-1` launches for the confirmed findings; target 10:49 |
| 10:45 | `fix-1` completes; follow-up round 1 assigns `review-c`/`review-d` to the same reviewers, targeting 10:53 |

Round 1 is the last permitted follow-up here; any remaining material issue is
reported, not reviewed again under a new task. With required timing, the
supervisor would stop `write-1` at 10:18 and the lead would report exhaustion.

Persist each assignment's ID, first launch, absolute deadline, allowance, policy
and supervisor with its invocation state (see the review protocol's private
resume state). The example profiles use advisory targets; a task/project hard
deadline still requires supervision.
