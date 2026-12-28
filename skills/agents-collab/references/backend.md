# Optional local CLI backend

## Select the backend

Before creating task state or launching a collaborator, run:

```sh
python3 -B <skill-dir>/scripts/backend.py status
```

Inspect and retain the successful status, including its selected `config` path.
Use the default selector at `~/.config/agents-collab/backend.json` unless the
user or a binding task instruction explicitly supplies a different backend
selector. A task-local collaboration profile belongs in `--profile` and still
uses the default selector. See [selector arguments](#identities-and-arguments)
for an example and how to correct a profile mistakenly passed as `--config`.

A successful `mode: cli` selects CLI records even when native subagents carry
the messages. Use the [initial cycle](#initial-cycle) to create them. Use the
[manual workflow](review-protocol.md#dispatch-from-manual-records) only when
status reports `mode: manual` because selector settings are absent. Inspect
`blocked_transports` before preparing a manual assignment. An error or
unrecognized status stops the affected collaboration. Preserve existing records
and use the same backend throughout the task.

The selector contains `version`, `mode` and an absolute `binary` path, with
optional `claude_quota_snapshot`. Install or enable it only with explicit
authorization. Installation does not edit the profile, shell or project
instructions.

For the shell examples below, set `SKILL_DIR` to the absolute path of the
installed `agents-collab` skill. Define this function in each shell that
uses it. A string containing both Python and the script path is not a
command in default zsh; this also preserves spaces in paths in Bash.

```sh
ac_backend() { python3 -B "${SKILL_DIR:?Set SKILL_DIR}/scripts/backend.py" "$@"; }
```

## Installation

Install a trusted macOS arm64 archive with its expected SHA-256:

```sh
python3 <skill-dir>/scripts/install_backend.py --archive <archive.tar.gz> --sha256 <expected-sha256> --enable
python3 <skill-dir>/scripts/backend.py status
```

The default binary location is `~/.local/bin/agents-collab`; the adapter uses its
absolute path even without a PATH entry. The digest is an integrity check against
the selected archive, not a publisher signature. The engine supports local APFS
on macOS; the current package supports arm64 only.

The installer rejects symlink targets and ancestors. If an approved installation
directory is a symlink, verify its canonical destination and supply that path
explicitly with `--bin-dir`; do not remove the link or relax the guard.

The subscription CLI uses the optional `claude_quota_snapshot` path for status,
watch, and explicit Claude refresh.

## Conservative limits

Once a task starts, it keeps this backend and record through completion. Where
the CLI is stricter than the manual protocol, report the limit; do not switch the
task to a manual record, rename it or launch extra workers to get around it.

- `start` fixes logical reviewer slots. Completed results cannot be replaced;
  an unfinished interrupted Claude slot may use the explicit continuation below.
- If the profile's `review.on_consequential_work` is `single`, `start` requires a
  reviewer even for work not classified consequential. Include one or report the
  limit. Routine solo work needs no task record at all.
- A sealed initial (`round 0`) review packet cannot be replaced, even before any
  result is recorded. Finish the initial round on it, or block/cancel the task
  and report; a new task does not reset rounds.
- Required timing and `runtime-attestation` are refused at launch intent,
  because the record-only CLI cannot validate a supervisor or runtime effort.
  There is no manual fallback; resolve the requirement before starting.
- `context` renders only selected regular UTF-8 files. Binary, symlink and
  deleted selections need another authorized path. Snapshots are not
  filesystem isolation or frozen external services.
- A review `context` refuses a task whose scoped change includes a deletion,
  binary or symlink, because this helper cannot present it. Report the limit
  and use another authorized review path; do not omit the change.
- A trailing-slash, directory-shaped Git entry (for example an untracked nested
  repository) inside the scope, or containing a scope entry, gets an explicit
  pre-write refusal that no selection or `--unrelated-changes` bypasses. A
  scoped staged gitlink has no trailing slash and gets the ordinary
  coverage/regular-file refusal instead. These entries cannot be presented as
  reviewed nested source; no traversal is added. A staged gitlink above a
  directory or absent scope entry instead follows the outside-scope declaration
  rule described in the coverage guard below.

## Identities and arguments

Project names may contain dots, for example `example.com`. They are 1–40 ASCII
characters total, with nonempty dot-separated segments; each segment starts with
a letter or digit and otherwise uses letters, digits, `_` or `-`. Leading,
trailing and consecutive dots are rejected. Task and other IDs retain their
existing letters/digits/underscore/hyphen rules. Dots do not create directories:
the project name is one exact directory component. The configured records root
may resolve through a symlink, but project/task paths beneath it must not contain
symlinks, including dangling links. Both the adapter and CLI must support dotted
projects; updating only the adapter leaves an older CLI unable to create them.

`start` returns `record` (`records_root/{project}/{task}/collaboration`) and
`host`, its private sibling for inputs, outputs, receipts and traces. Pass
`--record` to every later command and keep all `--output`/`--output-destination`
files inside `host/`. `context` returns `artifact` and `packet` hashes; reviewers
must echo both. Assignment IDs are new for every writing or review job; there is
one logical slot per agent and packet. Only the explicit handoff below can link
a replacement execution to an unfinished slot.

Before deciding that storage conflicts with a host constraint, inspect the
selected profile and preview the same layout used by `start`:

```sh
python3 <skill-dir>/scripts/backend.py --profile /absolute/task/profile.json storage \
  --repository /absolute/source/repo --project demo --task guide-fix-1
```

`storage` requires the enabled CLI selector, reads the supplied profile and Git
root, and validates the existing records root, repository separation and symlink
guards. It returns the effective `profile`, `records_root`, `record` and `host`
paths without creating directories, task state or operation traces. Compare both
task paths with the host-authorized writable roots. It does not test filesystem
write permission, reserve a task, dispatch work or approve a location. `start`
revalidates current inputs. Do not replace a supplied profile with defaults,
rewrite its root or silently skip required review because temporary files have
a different designated directory. A real conflict or denied write remains a
blocker to report; the preview supplies no fallback or additional authority.

Shared `--config`, `--profile` and `--actor` options are accepted before or after
the subcommand. Repeated identical values are accepted; conflicting values are
refused before selecting a backend or writing task state. All three shared scalar
options reject the exact `--` value with a normal argument error (exit 2), before
probing the backend or writing state. Other leading-dash text values keep their
existing parsing behavior; downstream validation still applies. `--profile` always
means the collaboration profile, and never redirects the backend selector.
For a supplied task-local profile, check status without a selector override:

```sh
python3 <skill-dir>/scripts/backend.py --profile /absolute/task/profile.json status
```

When the task also explicitly supplies a selector, pass both of its supplied
normalized absolute paths as quoted flag values:

```sh
python3 -B <skill-dir>/scripts/backend.py status \
  --config "/absolute/task/backend.json" --profile "/absolute/task/profile.json"
```

The path guard rejects `..` components. If a rewritten selector path fails this
check, use the originally supplied normalized absolute path for the same
read-only status check. Backend selection requires a successful result for the
intended selector.

A collaboration profile supplied as `--config` is rejected with an explicit
`--profile` recovery message. This error does not select manual mode or rewrite
configuration; correct the invocation rather than creating another selector.
 `--actor`
(default `lead`) is attribution on every mutation and, at `start`, the task's
only declared decision authority. It authenticates no one: naming a person as
actor is not their approval. Real human approvals need actual evidence through
the low-level completion contract below; the helper never infers them.

`--requirement` and `--criterion` take `ID=TEXT` (IDs use letters, digits, `_`,
`-`). `--instructions` is a UTF-8 **file**, not inline text. `--round` is `0` for
initial writing and the initial review; `N` for the repair `writer_context` and
follow-up review after every reviewer finished round `N-1`. The profile's
`max_followup_rounds` supplies the baseline cap for `N`; only an explicit
[task review amendment](#task-review-allowance-amendment) changes the effective
cap. A follow-up review must name a changed artifact.
`<command> --help` shows every flag.

## Explicit opt-in for routine tasks

Use the route after classifying routine work and checking applicable review
requirements. With no flag, this command returns `route: solo` without opening
a profile, probing the backend or creating a record.

```sh
python3 <skill-dir>/scripts/backend.py route
```

For an explicitly flagged task, first resolve the configured CLI as usual.
Pass the exact editable scope and exactly one distinct reviewer from the saved
profile.

```sh
python3 <skill-dir>/scripts/backend.py route --review-required \
  --repository "$REPO" --project demo --task guide-fix-1 \
  --writer current-session --reviewer reviewer-a --scope docs/guide.md \
  --criterion "C1=Update the documented argument" --boundary "Local edit only"
```

The flagged command creates a record and returns `route: review`. This opt-in
record requires a CLI that supports record format 6. A missing or incompatible
backend fails the flagged route. The existing `start` command and its profile
and review-round behavior still apply to ordinary recorded collaboration.

Follow the initial cycle below, including the writer context and assignment
before the edit. Complete the writer observation before freezing the final
artifact. The sealed review packet binds the capture revision and artifact to
the writer assignment, invocation and terminal receipt. A fresh capture can
reuse an artifact hash when the source is already correct. The CLI requires
a passing review from the one configured reviewer on that exact packet with a distinct recorded
invocation. The route allows the initial writer and review only. If either
cannot finish, retain the record and report the outcome.

The host owns the flag, launch and observations. The CLI checks structural
identity and completion. It does not infer the flag from the ticket, launch a
model, or attest runtime identity or independence.

## Writer recipe runs

Use the profile's `routing.writer_recipes` when the task explicitly selects a
writer recipe. First run the read-only planner, which works with either backend
mode. Model access, launcher isolation and effort support are host checks.

```sh
ac_backend writer-plan --writer-recipe E-Team --writer-effort high
ac_backend start --repository "$REPO" --project demo --task editorial-1 \
  --writer-recipe E-Team --writer-effort high --reviewer independent-reviewer \
  --scope article.md --criterion "C1=Draft satisfies the source brief" \
  --boundary "Only the assigned draft is editable"
```

Omit `--writer-effort` to keep the selected agent's configured request. If a
leading candidate is unavailable before task creation, supply
`--writer-unavailable 'primary-writer=REASON'` in both previews and `start`.
Repeat only for consecutive unavailable candidates from the beginning of the
list. Report an exhausted recipe as blocked. `start` freezes the recipe name,
run effort, unavailable prefix and selected writer with the validated profile.
An enabled CLI must advertise `writer_recipes` support in `backend capabilities`
before the helper creates a task from a profile containing this field.

If the selected candidate becomes unavailable after `start` but before launch
intent, keep the record and run:

```sh
ac_backend writer-next --record "$RECORD" --unavailable primary-writer \
  --reason "Host verified this candidate has no authorized access and no invocation began"
```

This records the reason and advances to the next eligible candidate, recording
any candidates it skips because they are fixed reviewers. The returned `writer`
is the original logical slot and `execution_agent` is the actual fallback.
Prepare-only assignments are superseded. If the recipe is exhausted, the same
operation retains the last reason and records a `blocked` task with no
execution agent. A recorded launch intent requires the liveness and handoff
checks below.

Use the returned `writer` as `--agent` in the ordinary writer assignment. Read
the actual `requested` selection from the dispatch or record, and obtain the
host's acceptance of the run effort. Record it using `observe --interface-effort`
for running and completed receipts when a run effort was set. `claude-dispatch`
supports a launching Claude writer. Use `freehand-dispatch` for a FreeHand
writer. Follow the corresponding permissions and launch procedure for
[Claude](review-protocol.md#claude-cli-writer) or
[FreeHand](review-protocol.md#freehand-cli-writer).

If a Claude writer already started, use the [recorded continuation](#quota-aware-continuation)
after the host confirms it ended and retains explicit authorization. Supply
the next configured Codex agent as `agent` with `selection: null`. The engine
requires that candidate to be next in the frozen recipe and distinct from the
fixed reviewers. The handoff preserves the run effort, partial work and logical
writer slot. The replacement inherits the deadline under the timing rules below.
If the next candidate cannot use this continuation, leave the task interrupted. Later repairs still use the original logical
`--agent` slot and the execution model that took over. Always check `requested`
for the effective model and effort before dispatch.

## Initial cycle

In interactive Freehand the current session writes. This example uses one
configured `claude-cli` reviewer who needs only the sealed packet. Use the
[matching procedure](#dispatch-a-recorded-assignment) instead for another
transport. Native review requires a host with native delegation tools.

These are checkpoints, **not a script**. Use the [shell function](#select-the-backend)
above. Set `REPO` to the canonical checkout, `TASK` to a fresh task ID and
`REVIEWER` to the selected profile alias. Check access, model, effort, timing
and [Claude controls](review-protocol.md#fresh-claude-cli-review) before
recording intent. If a delegate inherits effort, pass the verified
`--lead-effort` on its assignment. Stop on any failure. Verify both private
paths from `storage` before `start`. Use the returned `record` and `host`
for `RECORD` and `HOST`. Keep briefs and results private.

```sh
ac_backend storage --repository "$REPO" --project demo --task "$TASK"
ac_backend start --repository "$REPO" --project demo --task "$TASK" \
  --writer current-session --reviewer "$REVIEWER" --scope docs/guide.md --scope tests \
  --requirement "R1=Keep documented commands accurate" \
  --criterion "C1=Unit tests pass" --boundary "No publication" --check unit-tests
```

**Write and check.** Skip this block for an existing change under review.
Otherwise prepare the writer brief, record the assignment, then do the work
in the lead session. Set `WRITER_PACKET` from the `context` result's `packet`.
Run `observe` only after finishing the work, checking it and stopping.
Use the actual session ID and observed boundaries.

```sh
ac_backend context --record "$RECORD" --purpose writer_context --round 0 \
  --paths docs/guide.md --omit-other-paths "Unrelated to this edit" \
  --quiescence "No writer active" --instructions "$HOST/write.txt" \
  --output "$HOST/write-context.txt"
ac_backend assignment --record "$RECORD" --id write-1 --packet "$WRITER_PACKET" \
  --agent current-session --role writer --output-destination "$HOST/write-1.txt"
ac_backend observe --record "$RECORD" --assignment write-1 --state completed \
  --invocation "$SESSION" --boundary-observations "$WRITER_BOUNDARIES"
```

**Freeze and review.** Prepare a neutral brief. Include every changed path
and enough supporting files. For a requested pair declare both reviewers at
`start`, then use distinct assignments on the same review packet. Use the
review context's `packet` for `PACKET`. Before rendering, check `show` for
the launching `claude-cli` reviewer. Save the returned JSON privately.

```sh
ac_backend context --record "$RECORD" --purpose review --round 0 --paths docs/guide.md \
  --paths tests/test_guide.py --omit-other-paths "Unrelated to this edit" \
  --quiescence "Writer stopped" --instructions "$HOST/review.txt" \
  --output "$HOST/review-0.txt"
ac_backend assignment --record "$RECORD" --id review-1 --packet "$PACKET" \
  --agent "$REVIEWER" --role reviewer --output-destination "$HOST/review-1.json"
ac_backend show --record "$RECORD"
ac_backend claude-dispatch --record "$RECORD" --assignment review-1 --packet-only
```

**The renderer has not launched a worker.** Follow [Claude dispatch](#claude-dispatch):
start one fresh process with the returned `argv` and exact UTF-8 `message` on
stdin. Verify startup, supervise the invocation and retain the terminal result
at the assigned destination. If interrupted, [reconcile](#observations-and-retries)
before retrying. A launch intent alone does not prove the worker never ran.
The following example assumes verified exit zero. Record actual observations;
omit any unobserved interface fields.

```sh
ac_backend observe --record "$RECORD" --assignment review-1 --state completed \
  --invocation "$REVIEW_SESSION" --exit-code 0 \
  --interface-model "$ACCEPTED_MODEL" --interface-effort "$ACCEPTED_EFFORT" \
  --boundary-observations "$ACTUAL_REVIEW_BOUNDARIES"
ac_backend import-review --record "$RECORD" --input "$HOST/review-1.json"
ac_backend check --record "$RECORD"
```

Confirm every required import before sharing findings. For a review-only
request, report findings and any blockers without editing the source. A
`changes_required` review can be delivered but does **not** approve the
artifact or complete the record. For authorized repairs, use the same record
and [follow-up round](#follow-up-round); otherwise preserve it for handoff.
[Completion](#dispositions-and-completion) requires passing reviews and evidence.

Writer context consumes no review round. Keep initial review packets neutral: no
writer transcript, persuasive report or other initial findings. Select enough
source for adequate context; a diff alone is not enough, and no implicit file
sweep is authorized. `--omit-other-paths` gives one reason for all unselected
inventory.

### Review coverage guard

Scope at `start` must name every path the task may change: docs, CLI entry
points and tests as well as the main source. Use a directory scope (for example
`tests`) when the writer may add files; the frozen scope cannot be widened later.
Freeze review context only after the writer's completion is observed, so the
reviewer receives the complete final source.

Before writing any workflow trace, record object or output, a review `context`
computes changes against the HEAD commit (the artifact's recorded base): staged
and unstaged tracked differences, including deletions and both sides of a rename,
plus untracked files Git does not ignore. Then it requires:

- every changed path inside the editable scope (exact path or directory
  descendant) to be selected; existing exact scope entries ignored by Git count;
- no scoped deletion and no selected absent, binary, symlinked or non-UTF-8 input;
- every changed path outside scope to be selected, or declared with
  `--unrelated-changes REASON`. Use that only for preexisting or unrelated work
  you have not attributed to the task; it is recorded per path in the frozen
  omissions and cannot omit a scoped change. A task change outside scope is a
  scope violation: report it rather than declaring it unrelated.

Directory-shaped scoped changes reported by Git (for example `tests/embedded/`
for an untracked nested repository) are explicitly refused before any write.
The helper neither traverses nor skips them; use another authorized review path
for such task work. Omitting the entry or selecting its name without the trailing
slash still gets that refusal. A raw trailing-slash `--paths` value fails the
shared normalized-relative-path validation first; it is not a supported selection.
A directory-shaped entry that contains a scope entry (scope
`vendor/lib/source.txt` beneath an untracked nested repository listed as
`vendor/lib/`) is treated as scoped for this refusal, so `--unrelated-changes`
cannot cover it. Only the trailing-slash shape is treated this way; an ordinary
file whose name is an ancestor of a scope entry, or a name that merely shares a
prefix such as `vendor/library`, keeps the normal outside-scope rule. Nested
repositories are not traversed or supported.

A **staged** nested repository is a gitlink, which Git lists without a trailing
slash. In scope it receives the ordinary refusals instead: an omission is a
missing task-scoped selection, and a selection is refused as not a regular file.
It is unsupported, not silently admitted.

A staged gitlink **above** a directory or absent scope entry follows a different
rule. For example, Git reports `vendor/lib` without a slash when the scope names
`vendor/lib/pending`. The trailing-slash containment rule does not apply, so that
gitlink is outside scope. Without an unrelated-work declaration the helper
refuses; with a genuinely preexisting unrelated-work declaration, synthetic
cases with the tested engine build freeze and seal the selected regular source
while retaining the gitlink as an explicit omission. The omission includes no
reviewed content beneath the gitlink and adds no nested-repository support.
Task work must never be declared unrelated to use this boundary.

The path guard does not enumerate directory-scoped content beneath a gitlink.
Adding writer content there can leave its reported coverage unchanged; this is
not a claim that Git status metadata is unchanged. A preexisting gitlink does
not establish that the writer did no work beneath it. If the writer may have
written there, do not declare the gitlink unrelated; use another authorized
review path. Adversarial synthetic cases demonstrate the visibility limit, not
permission to make an incorrect declaration.

An existing exact scoped regular file beneath the gitlink must still be
selected: omitting it is refused before writes, even with a declaration. In a
synthetic case with the tested engine build, selecting that file while declaring
the gitlink unrelated passes helper preflight, then the engine refuses the
freeze after the helper writes its workflow and freeze-operation trace. No
artifact, packet or rendered output is created and the record revision is
unchanged. This observation adds no support for selecting nested content; use
another authorized review path rather than treating the declaration as a
workaround.

Observed actual-engine outcomes for two paths that pass this preflight, using
synthetic fixtures with the engine build tested at preparation: an untracked
nested repository outside scope declared with `--unrelated-changes`, and any
untracked nested repository during writer context. The helper passes the exact
trailing-slash Git name to the engine as an omission. The helper first writes
its workflow and freeze-operation trace in `host/`; the engine then rejects the
freeze, with no artifact, packet or output and an unchanged record revision.
Stderr names `incomplete_workflow`. This is an observation of that engine build,
not a support claim; treat such a refusal as a nested-repository limit, not a
reason to delete or hide the entry.

Git errors and non-UTF-8 path names fail closed. After freezing and before
sealing, the helper recomputes the same change set and compares every frozen
manifest object with the live selected bytes; drift fails without a packet,
leaving the frozen artifact as evidence (see partial helper failure). The result's
`coverage` lists the baseline, scope, selected task changes, declared unrelated
paths and ignored in-scope paths that were not inspected. An empty change set
means no task change was found, not that review is unnecessary. Ignored files
under a directory scope are not discovered; select them explicitly when they are
task inputs. There is no flag that skips the guard. Writer context is unchanged.

Coverage limits: the guard sees only what Git reports as changed. Tracked paths
carrying assume-unchanged or skip-worktree index flags, and differences Git
normalizes away (for example through line-ending or clean filters), can hide a
tracked change from it. The baseline is the HEAD current at review time, so
task work already committed before review is not discovered. Keep the writer
from committing, inspect such flags and filters when they may apply, and
select those paths yourself. The guard does not attribute arbitrary changes to
a task; it enforces selection of the change set Git reports.

## Follow-up round

After every required reviewer has a recorded result on the current packet,
use the writer context's `packet` for `FIX_PACKET`. Write the fix and record
the completed writer observation **before** freezing the changed source.
Use the new review context's `packet` for `PACKET`.

```sh
ac_backend context --record "$RECORD" --purpose writer_context --round 1 ... \
  --output "$HOST/fix-context.txt"
ac_backend assignment --record "$RECORD" --id fix-1 --packet "$FIX_PACKET" \
  --agent current-session --role writer --output-destination "$HOST/fix-1.txt"
ac_backend context --record "$RECORD" --purpose review --round 1 ... \
  --output "$HOST/review-r1.txt"
ac_backend assignment --record "$RECORD" --id review-2 --packet "$PACKET" \
  --agent "$REVIEWER" --role reviewer --output-destination "$HOST/review-2.json"
```

Replace `...` with choices for this round. Keep the same reviewer aliases. Refresh review `--paths` against the
**current full change set**, including newly added or edited docs and tests;
copying the initial selection can omit the fix's work. Select every changed
scoped path and enough additional source for review. Use `--unrelated-changes`
only when actual preexisting or unrelated outside-scope changes remain unselected;
it cannot excuse a scoped omission. Reassess `--omit-other-paths`, writer
quiescence and the `--instructions` for the new packet. Dispatch its new reviewer
assignment using the same transport-specific procedure as the initial cycle.
The fix is a new assignment; see
[assignment timing](configuration.md#assignment-timing). A follow-up packet may
include prior findings, labeled as follow-up input.

## Task review allowance amendment

At the cap, report unresolved issues and keep the task blocked by default. Only
an explicit owner-authorized task amendment can add exactly one follow-up round.
Never extend automatically, reset round numbers, rename the task or relabel its
scope to bypass the ceiling. This operation grants no review pass,
implementation, release, waiver or policy approval.

Retain the actual owner decision as evidence first (`evidence --input FILE`),
then provide explicit JSON using the latest **review** packet identity and the
current effective limit reported by `show`:

```json
{
  "packet": "LATEST_REVIEW_PACKET_HASH",
  "previous_limit": 1,
  "new_limit": 2,
  "authority": "lead",
  "decision_evidence": ["REGISTERED_OWNER_DECISION_OBJECT_HASH"],
  "reason": "Owner explicitly permits one further review to resolve the retained capped findings."
}
```

```sh
ac_backend --actor lead extend-review --record "$RECORD" --input "$HOST/extension.json"
```

The low-level command is `task extend-review` with the ordinary `--actor`,
`--key`, `--expect` and `--input` mutation arguments. `authority` must be a
`spec.decision_authorities` identity and equal `--actor`. The engine checks
nonempty registered `decision_evidence` references and a nonempty reason;
these are host declarations, not human authentication or proof of consent.
The host must retain a concrete decision and verify its scope.

The latest reviewed round must be complete for every fixed reviewer and equal
the effective cap. Every invocation must be terminal; completed/cancelled tasks
refuse amendments. A stale packet, stale previous limit or any increase other
than exactly one fails. Normal CAS and idempotency rules apply. The helper
retains one operation receipt and never retries a conflict automatically.

`show` reports `baseline_review_limit`, `effective_review_limit` and the retained
`review_extensions`. The engine derives the effective ceiling from append-only
amendments while preserving the frozen profile/hash, requirements, approvals,
safeguards, reviewer set and all earlier assignments, deadlines and results.
After extension use the next sequential round, changed source and fresh review
through the ordinary workflow. Existing completion gates still apply.

The first amendment upgrades SQL marker and state body to **format 3** in the
same transaction, so older CLIs refuse it before interpreting the new allowance.
A record already at format 4 (after a low-level `task accept-commit`) stays at
format 4. Later quota handoffs and amendments never downgrade the format. This
procedure applies to ordinary records. No saved profile or
backend selector is written.

## Quota-aware continuation

The host owns quota diagnosis, the user prompt and actual dispatch. If the lead
lacks quota, checkpoint and stop; do not promote Claude. If Claude is unavailable,
retain the packet, partial outputs and failed receipt. Without native
delegation, keep the slot pending and wait. Only a host with native delegation
can present **Wait for Claude / Continue with an available configured Codex model**.
Waiting leaves the stage interrupted. Never silently substitute, use another
account or select a paid access path. Required named models or diversity still
need an explicit authorized amendment; a preference permits same-model fresh
review. A frozen experiment remains interrupted/amended or gets a separately
labelled continuation, never an original matched result.

1. Reconcile the original invocation with the host/supervisor. If absence is
   unknown, stop. Record `observe --state interrupted --invocation OLD_SESSION
   --reconciled --absence-established --reason "Actual absence evidence"` with
   the actual boundary observations. Preserve prior receipts and partial results.
2. Retain the explicit owner/user decision (quote or receipt, chosen available
   Codex identity/model/reasoning, reason, access check, condition amendment if
   needed) in a private UTF-8 file. Use `evidence --input FILE` to get its object
   hash. This retains evidence; it authenticates no human and proves no liveness.
   The engine requires nonempty references to registered objects, but does not
   check their type or whether their content records that decision. The host
   must supply actual decision evidence; an unrelated artifact hash can pass
   the structural reference check without establishing consent.
3. Prepare the handoff JSON below. `authority` must equal the acting declared
   decision authority (`lead` by default). `agent` is the execution identity;
   choose an existing frozen-profile Codex entry with `selection: null`, or a
   **new** task-local identity with explicit `selection`. The latter never
   rewrites saved defaults, the frozen profile or an existing alias. Each new
   task-local identity is unique; another handoff must not redefine it. Use a
   distinct output destination to preserve every original partial result.
4. Run `ac_backend handoff --record "$RECORD" --input "$HOST/handoff.json"`. This is a
   single CAS mutation and records a new assignment ID linked to the old logical
   slot, original requested model, exact packet/artifact, evidence and timing.
   Inspect `show` after any uncertain response; never repeat the whole workflow
   blindly. The old assignment becomes `superseded` and cannot resume or import
   a second result. A race loses through CAS or the already-used slot.
5. Dispatch through the [replacement procedure](#dispatch-the-quota-replacement).

Example reviewer handoff (replace symbolic hashes and paths with actual values):

```json
{
  "assignment": "review-1", "replacement": "review-1-continuation",
  "packet": "PACKET", "agent": "continuation-reviewer",
  "selection": {"model": "codex-model-id", "transport": "codex-native", "reasoning": "interface-default"},
  "output_destination": "HOST/handoff-output/review-1-continuation.json",
  "decision": "continue_with_codex", "authority": "lead",
  "decision_evidence": ["DECISION_OBJECT"],
  "reason": "Owner explicitly chose available Codex after quota interruption",
  "previous_invocation": "OLD_SESSION", "timing": "preserve_deadline",
  "instructions": "Fresh review of the original neutral frozen packet. Follow the complete replacement review contract supplied at dispatch. Wait for the exact invocation ID if needed before returning the final JSON.",
  "partial_work": null
}
```

### Dispatch the quota replacement

Prepare the message below and record launch intent. Run the read-only check
against the saved destination of the replacement assignment immediately before
starting the fresh invocation.

```sh
ac_backend observe --record "$RECORD" --assignment "$NEW_ID" --state launching \
  --boundary-observations "Replacement launch intent recorded"
ac_backend check-replacement-output --record "$RECORD" --assignment "$NEW_ID"
```

On success, use the returned `output_destination` for that assignment. The
check uses the same path rules as the ordinary renderers and leaves the
record unchanged. A successful check describes the location at that moment.
Repeat it if the launch is delayed or the location changes. Launch with the
selected model and effort and attach the actual invocation identity once the
host exposes it.

For a reviewer replacement, the check also requires the
[finding identity agreement](#finding-identity) and stops with the upgrade
instruction without it. It returns `finding_identity` and
`prior_finding_keys`, the keys of findings from accepted reviews of earlier
packets. No renderer writes a continuation message. Use the `schema_version` 2
contract in the replacement message and copy those keys into it as the
findings the reviewer may cite in `prior_refs`. A replacement for a chunked
Antigravity review keeps the earlier contract and returns neither field.

For a replacement configured with `inherit`, pass the active `--lead-effort LEVEL`
to `observe --state launching`. Use `effort_resolution.resolved` from the
replacement output check when applying effort to the new invocation.

Pause dispatch after any refusal. For a missing launch intent, stale artifact,
unverified record integrity or inactive task, follow the reported error and
reconcile the record before repeating the check. If an invocation is already
attached, reconcile that worker through `observe` before any further action.

For a destination or storage refusal, use the read-only `show` command to
check whether the helper can still bind the same record. Inspect host or
supervisor evidence to establish whether a worker ran.

If storage validation fails for the record or its `host/` directory, the
binding step also refuses `show`, `observe`, and `evidence`. Keep dispatch
paused and retain host observations in authorized private storage outside
the affected record, host directory, and any Git checkout. The recorded
intent stays as it was. Resume record operations only once authorized
recovery restores the saved layout and `show` and `check` verify the same
record. Then reconcile the actual worker state before recording evidence
or repeating preflight.

If Git covers either task directory, leave the repository and its metadata
intact. An owner-approved storage repair may relocate the conflicting
checkout intact to private storage and restore the original private task
directories from verified copies at their recorded paths. A probe or
environment error needs an authorized correction that allows storage
validation to succeed. If the original layout cannot be restored safely,
leave the task unresolved and retain the observations outside the record.

If the helper can still bind the record and the refusal applies only to
the destination, use the following recovery steps.

- If the host confirms that none ran, keep the registered destination fixed.
  For a stray file or directory layout problem outside Git, restore safe
  storage only with authorization, preserving unexpected files in private
  storage. Then repeat `check-replacement-output` using the original recorded
  launch intent. If Git covers only the output subdirectory, leave that
  repository and its metadata in place and record the replacement as
  `blocked` with the reason.
  Record the same outcome if safe storage otherwise cannot be restored.
- If a worker ran, use `observe` to attach its actual invocation and state.
  If liveness is uncertain, record `unknown` and keep dispatch paused pending
  reconciliation.

An indeterminate Git probe or an explicit Git worktree override is a storage
refusal. Repeat the check only after an authorized correction establishes the
actual private path. The check is for pending launch intents. For an
`unknown` or `blocked` replacement, record the actual host observations and
keep the slot unresolved if no invocation can be safely attached. Preserve the
existing intent history.

Keep host evidence privately while the intent is unresolved. The `evidence`
command refuses while any assignment remains in `launching` state.

For a reviewer, send the original neutral sealed packet and its frozen source
with the **complete [review contract](#review-contract)**, including the JSON
object and its formatting and field rules. Populate `assignment` with the
replacement ID and `packet` and `artifact` with the original registered hashes.
Use that artifact hash for the default verification `object`. Keep the original
packet unchanged. The lead assembles this message because the ordinary
renderers refuse quota continuations.

The reviewer's `fresh_session` must exactly equal the actual replacement
invocation string that the lead records on completion. Use a host path that
can supply that string to the reviewer before its final response. If the
identity becomes available only after launch, instruct the reviewer to wait
for it before finalizing. Attach the real identity and send it to the same
replacement session. Keep boundary observations in `limits` or
`tool_boundary`, and keep the writer transcript and old reviewer session out
of the replacement.

For a writer, `instructions` must say this is a continuation using **current
partial source**, not fresh writing from an old snapshot. Supply `partial_work`
as the existing artifact-selection contract, for example:

```json
{
  "paths": ["source.txt"], "omissions": {"other.txt": "Outside this task"},
  "acknowledged_sensitive": [], "quiescence": "Original invocation absent; source quiescent",
  "atomic_required": false, "base": "HEAD"
}
```

Select every Git inventory path within each editable scope, including tracked
deletions and newly created partial files. Directory scopes cover descendants;
a future path need not exist yet. Omitting any scoped inventory fails. Existing
exact scoped inputs must be selected even if ignored by Git. Ignored descendants
of a directory scope are outside inventory: the host must explicitly select any
such partial inputs; this helper does not discover them or prove their absence.
The engine snapshots that partial work into immutable objects without changing
the current artifact or restoring files;
retain any other partial outputs as well. Give the writer the snapshot reference,
current working source and retained continuation instructions. A reviewer must
have `partial_work: null`; do not attach writer continuation material to its packet.

Only `interrupted`, incomplete Claude assignments qualify. A completed valid
`pass` or `changes_required` review cannot be superseded; blocked/invalid receipts
stay retained. Replacement fills the same unfinished slot and consumes no new
review round or repair allowance. `spec.agent` is the original **logical slot**;
`requested` and `continuation.handoff.agent` identify the actual replacement.
Use `preserve_deadline` for handoff timing. When the original launch committed
its deadline, the replacement inherits it exactly. For a first handoff after an
older launch with no committed deadline, the replacement inherits the earlier
of the cached deadline and the handoff time. Previously committed handoffs
retain their deadlines. Retry timing and the review cap stay unchanged. Required
timing blocks because this engine cannot validate a supervisor. Advisory timing
reports an overrun and leaves the decision to the host.

The first handoff explicitly upgrades the task's SQL and enclosing state format
to **2** in the same transaction; a record already at format 3 (review amendment)
or format 4 (low-level `task accept-commit`, which explicitly binds approved
staged work to its later commit) keeps its higher format. Ordinary records remain
format 1 unless a transport or operation requires a higher format. This
procedure applies to ordinary records. The CLI reads format 6 for the opt-in
route and refuses unsupported formats before interpreting them. Keep using a compatible
binary; no downgrade or automatic backend switch is supported. No quota API,
dispatcher, GUI prompt, absence detection or authority attestation is provided.

## Observations and retries

For delegated `auto`, the helper resolves the [scope policy](configuration.md#opt-in-automatic-effort)
after the packet is sealed. For delegated `inherit`, give `assignment` the
[active lead's effort](configuration.md#lead-effort-inheritance) in `--lead-effort LEVEL`.
If preparation committed before launch intent, provide that level when recording
`observe --state launching`. The helper keeps the captured value in the launch
receipt, including across retries. Already recorded launch intents from older
versions retain their original behavior.

Use `effort_resolution.resolved` from the assignment output or a supported
dispatch renderer or replacement check as the interface effort. The original
profile preference stays in `requested.reasoning`. For running and completed
observations, pass the accepted concrete level in `--interface-effort`. The
helper checks it against the same resolution. Reconcile an unexpected interface
result before further dispatch.

### Dispatch a recorded assignment

Read the applicable procedure's prerequisites before recording launch intent.
After intent commits, use `show` to find the assignment by `spec.id` in
`record.assignments`. Confirm its role and `requested.transport`. Run the
matching renderer or preparation command and pass its exact payload with the
registered assignment, packet and artifact identities.

| Recorded transport | Procedure |
| --- | --- |
| `codex-native` | [Native dispatch](#native-dispatch) |
| `claude-cli` | [Claude dispatch](#claude-dispatch) |
| `antigravity-cli` | [Antigravity dispatch](#antigravity-dispatch) |
| `antigravity-cli-writer` | [Supervised Antigravity writer](#supervised-antigravity-writer) |
| `grok-build-cli` | [Grok Build preparation and dispatch](#grok-build-dispatch) |
| `grok-build-writer` | [Grok proposal and approved file turn](#grok-build-dispatch) |
| `freehand-cli` | [FreeHand dispatch](#freehand-dispatch) |

Every renderer, Grok Build attempt preparation (including a retry) and
replacement output check first runs `task check`. It requires
`"committed_status": "verified"` and an exact 64-hex `record_sha256` that
matches the snapshot that selected the assignment, with the same revision and
status. This requirement applies to every supported record format. An
older CLI binary is refused even when both reads agree, and no attempt state is
created. Install the record CLI built from this skill's source, run `check` and
dispatch again. Records in older formats remain readable and dispatchable
through the updated CLI. Manual mode uses its own dispatch procedure.

A quota continuation uses the
[replacement procedure](#dispatch-the-quota-replacement). After launch,
[observe the actual invocation](#observe-the-invocation). For reviews, retain
its terminal result and use the procedure's witness requirements at import.

#### Native dispatch

For an ordinary `codex-native` assignment with recorded `launching` intent,
construct the dispatch body from the registered immutable objects:

```sh
python3 <skill-dir>/scripts/backend.py native-dispatch --record RECORD --assignment review-1
```

The read-only result includes assignment/packet/artifact identities, requested
controls, a deterministic `task_name` identity digest, a `message` string containing the explicit hashes, the
role's [final-output contract](#review-contract) and the full frozen context, its
`final_output` (contract name and, for reviewers, the identity-filled schema
template) and its UTF-8 `message_sha256`. The identity header lines are unchanged. Pass that message string verbatim to the
native tool with its returned task_name exactly and the required model/effort
and fresh-session controls. Do not substitute a free-form name. The digest uses
all three exact identities with a versioned domain; it is not a message digest
or authorization. A host may join that exact observed call/start/path with a
first-turn opaque AgentMessage payload equal to the same call bytes. This proves
only native invocation identity and opaque delivery, not plaintext/full-context
equality. A name alone, model summary, preview or reconstructed packet proves no
delivery; absent received-input provenance remains unverified. The helper
has no transport-specific payload-size guarantee: the host must confirm that its
interface accepts the complete message and stop if it cannot. Do not truncate
context to preserve just the header. The message_sha256 describes constructed message bytes;
it does not attest delivery or complete delivered-context equality. Do not
send only a context-file path or substitute an older assignment's message for a
new packet. The renderer checks active task, launching/no-invocation state,
native transport, current artifact, role/purpose, immutable record integrity and
the registered output destination's private storage boundary.
It creates no directories, traces, assignments or workers. Rendering is not
permission, a lease, a liveness check or delivery evidence; inspect the host
before any uncertain dispatch and never retry blindly. Quota continuations are
refused here because their dedicated instructions/partial-work handoff must be
preserved. The existing continuation procedure remains authoritative.

#### Claude dispatch

For a Claude reviewer restricted to the frozen packet, add `--packet-only` to
`claude-dispatch`. This changes the returned launch options only, not the
assignment or message. Omit it for an authorized checkout inspection.
The option refuses writer assignments. Retain the original `argv` and
`message` privately. Rendering requires a launching assignment with no
recorded invocation. After a recorded interruption, use the verified original
payload and controls only if the [retry procedure](#retrying-an-assignment)
permits relaunch. If the original inputs cannot be verified, stop.

For an ordinary `claude-cli` reviewer or writer, `claude-dispatch --record RECORD
--assignment ID` applies the same state, identity and immutable-context
checks with the Claude transport. Pass the `message` verbatim on stdin. It
includes the role-specific output contract and full frozen context.
`message_sha256` identifies the intended stdin bytes. Follow the
[review procedure](review-protocol.md#fresh-claude-cli-review) or
[writer procedure](review-protocol.md#claude-cli-writer) for launch, timing and
terminal capture. Confirm the interface accepts the entire
message. If it does not fit, stop and reconcile the launch intent. The renderer
launches no collaborator and does not attest delivery. Use the dedicated
continuation procedure for quota continuations.

#### Antigravity dispatch

For an ordinary `antigravity-cli` reviewer, `agy-dispatch --record RECORD
--assignment ID` applies the same checks. It adds an `argv` array with the
requested model, compatible effort and packet-only launch controls. The host
uses a fresh `agy` process. `assignment` and `observe --state launching`
measure the complete rendered message. At or below 170,000 UTF-8 bytes the
dispatch uses one stdin user event. Above that limit, a CLI advertising
`agy_auto_chunks` supports selecting and recording the chunked mode in the
launch receipt. For forced or automatic chunks, put a trusted `agy` on `PATH`
**before assignment**. Before sealing with `--agy-chunks`, check the client
against the list below: sealing checks the backend, not the client, and a
sealed packet cannot simply be replaced. Preflight requires `agy_chunk_import` and runs
`agy --version` before recording launch intent. Dispatch checks both again;
a client change can still block a recorded launch. Single-turn reviews do
not run this version probe. Keep the dispatch `agy_version` and resolved
executable path with the attempt. If launch is delayed, recheck that exact
executable before sending input; stop on a mismatch. The receipt does not
pin a client binary. On a preflight refusal, a new assignment remains unregistered
and a prepared assignment keeps its observations. Recovery requires the
assignment in the checked record snapshot. Inspect `show` if it is absent.
Follow the [Antigravity review procedure](review-protocol.md#fresh-antigravity-cli-review)
to check the model, terminal response and private output path. The renderer
does not launch a process. CLI 0.1.2 or newer is required for an Antigravity profile.

The [experimental chunked path](review-protocol.md#experimental-chunked-antigravity-review)
uses the recorded automatic launch selection or the explicit packet policy
set by `context --agy-chunks`. `agy-dispatch` returns strictly bounded `turns` for `agy`
1.5.24, 1.5.25, 1.5.30, 1.5.31 and 1.6.4. The adapter submits the private
result and streams to the CLI's
`review import-chunked` operation. The CLI reconstructs the plan from the
sealed source, checks the original sent and received streams, verifies the
byte-exact final local generation record and position witnesses, and commits
one final result. Bare `review import` refuses the chunked assignment.
Sealing an explicit packet or recording automatic chunking upgrades the
record to format 7. The adapter checks `agy_chunk_import` for chunked dispatch
and for sealing with `--agy-chunks`.

#### Supervised Antigravity writer

Use `antigravity-cli-writer` explicitly in a supervised task. The source CLI
reports `agy_writer: 4`. Version 2 is the minimum for one existing file, 3
for two existing files and 4 for `--agy-create-with-scratch`. Check the
separate recovery capability for continuation. Never infer capabilities
from a release version. `assignment --role writer` commits
`writer launch-agy` and returns the sealed launch binding. Verify
`task check` and give that binding to the isolated macOS guest
supervisor in `scripts/agy_writer_macos/`. Run the qualified client on
the existing subscription with one scoped MCP edit tool and a
separately sandboxed acceptance process. Record the ACP session and
child PID with `observe --state running` before delivering the owner's
exact, one-time approval. Preserve the binding, direction-tagged ACP
transcript, tool and test observations, and the child-exit and stdout
EOF evidence in the task's private host directory.

Assemble the receipt with `make-receipt.py` and use
`command --entity writer --action complete-agy`. The backend validates
the assignment, packet, session, approval, edit, child exit and tests
in the same import. Replay with `task check`. Freeze the whole source
inventory with the approved edit unstaged. The backend compares that
inventory to the launch baseline at review seal and task completion.
Proceed through independent review for task acceptance.

##### Continue an interrupted two-file Agy write

This path requires record format 18 and `agy_writer_recovery: 1`. It
supports one continuation after the first of two existing files was
written. Reap the original writer and tool, reconcile their absence in
an `interrupted` receipt, and keep the original owner grant, exact
proposal, and the supervisor's private `checkpoint/` directory.

Reserve a new launch on the original assignment using `command --entity
writer --action launch-agy --input RECEIPT`. The launch receipt needs a
fresh `agy_launch_nonce`, `reconciled` and `absence_established` set to
true, and an `agy_resume` object. Supply the interruption receipt hash
as `interruption`, the original approval envelope as `approval`, the
two exact proposed texts as `proposed`, the checkpoint's two retained
texts as `retained`, and its tool log and ACP stream as `tool_log` and
`acp_jsonl`. Keep both file arrays in the original scope order.

Give the guest the returned version-5 binding, its digest, the second
file's original bytes in `before.txt`, and the preserved first file in
`preserved.txt`. Record the new ACP session as running with reconciled
absence of the previous session. Grant only the exact remaining write
through a fresh owner approval. The launcher and file tool enforce the
original deadline. Import using the existing `complete-agy` path and
verify both files before sealing the artifact for review.

#### Grok Build dispatch

The proposal timer defaults to 120 seconds. On `grok-writer-run`, set
`--timeout-seconds` (1–600) only within the frozen task limits. The helper
caps the wait at the remaining assignment time. Do not change a frozen
limit, upgrade the record CLI or redispatch on your own.

**Proposal retry is distinct from file recovery.** With capability
`grok_proposal_retry: 1` and explicit owner authorization, a declared
decision authority may repeat `grok-writer-run` **once** with
`--approve-retry HASH`. The routine review opt-in route does not allow
this retry. Use the latest interrupted observation's `raw`
hash from `show` and verify `check`. First confirm a timed-out, reaped
first proposal on the same client and active format 13 assignment, empty
stdout and stderr, no output or file work, and an unexpired deadline.
Generic legacy errors alone are not proof. Stop on uncertainty, quota or
access limits. The new session uses the same frozen inputs. Keep both
attempts and use the new inference ID for approval, completion and any
later file recovery. An older CLI cannot replay the new retry receipt.

For a `grok-build-writer`, use `grok-writer-run` and `grok-writer-acp`
as described in [configuration](configuration.md). If the latter reports a
recorded interruption, inspect `show` and `check` before doing anything
else. Only a committed Grok interruption with a reaped child, complete
callback exchanges and confirmed partial work can resume. With
`grok_writer_recovery: 1`, the same authority may run `grok-writer-acp
--resume` once with the same record, assignment and approval file.
The new ACP session gets only unfinished edits and fresh grants. Keep both
transcripts. Check all approved files together, complete with the original
inference ID and obtain independent review. Never resume on an ambiguous
exit, use a reviewer retry, or reset the assignment deadline.

For a `grok-build-cli` reviewer, `grok-dispatch --record RECORD --assignment ID`
previews the witnessed message and headless arguments. Before every launch,
run `grok-prepare --record RECORD --assignment ID` to create the prompt file,
session, and preparation receipt. Verify the sandbox and read-only OAuth
access, then use its `argv`, `cwd`, and `environment`. After observing the
assignment running, save the first complete NDJSON event and run the read-only
`grok-check-init --record RECORD --assignment ID --input FIRST_EVENT`. It
checks the preparation receipt and rejects mismatched sessions, model or
permission settings and unexpected skills, tools or MCP servers. On failure,
the host stops the worker, retains the evidence and records an interruption.
After a clean run, `import-review --input RESULT
--grok-events STREAM` checks the completed invocation against its retained
preparation receipt and the frozen prompt, then verifies the original stream
and exact result bytes. If the stream is inside attempt storage,
the workflow records a private copy outside that storage so cleanup preserves
the evidence. See the [Grok Build review procedure](review-protocol.md#fresh-grok-build-cli-review).

#### FreeHand dispatch

For a **writer**, check the [FreeHand writer prerequisites](review-protocol.md#freehand-cli-writer)
before `assignment` or `observe --state launching`. Live delegated writing
is on hold. The renderer runs after launch intent, too late for this check.

For an experimental `freehand-cli` writer or reviewer, run
`freehand-dispatch --record RECORD --assignment ID` after launch intent commits.
It returns headless arguments, the exact stdin message and its hash. The host
starts a fresh process with the authorized sign-in and separate containment,
then records the invocation ID from the first `session` event. Capture the
original NDJSON on stdout and the observed process exit code.

For a reviewer, observe completion and then import the exact terminal
`result.summary` bytes using the helper:

```sh
python3 <skill-dir>/scripts/backend.py import-review --record RECORD \
  --input RESULT --freehand-events STREAM
```

The engine checks the registered output, completed invocation, fresh session,
selected model and terminal bytes. It rejects observed tool events and
requires a reported tool count of zero. The result remains subject to the
packet and review schema checks.
Retain the evidence and apply the [FreeHand review procedure](review-protocol.md#fresh-freehand-cli-review).
For a writer, use a backend advertising `freehand_writer`. Save the exact
`result.summary` bytes at the registered output destination, then supply the
original stdout stream with the completion observation:

```sh
ac_backend observe --record "$RECORD" --assignment "$WRITER_ID" --state completed \
  --invocation "$SESSION" --interface-model "$MODEL" --interface-effort "$EFFORT" \
  --exit-code 0 --freehand-events "$STREAM" --boundary-observations "$ACTUAL_BOUNDARIES"
```

Use the completion command only after an observed zero exit with a completed
result. For a nonzero exit, preserve the stream and record an interrupted
observation with the actual exit code. Omit `--freehand-events` from that
observation and omit `--interface-effort` when no effort was accepted explicitly.
The writer verifier checks the terminal identity lines
and permits recorded tool calls. Check the resulting workspace and run
acceptance tests before sealing a review packet. See the
[FreeHand writer procedure](review-protocol.md#freehand-cli-writer).
The renderer and evidence checker provide no filesystem containment.

### Observe the invocation

Raw native argument fields can be opaque. An envelope-shaped message without
visible hashes cannot establish what plaintext the caller sent or the child
received. A local preview also proves no delivery. Preserve the original field
and distinguish readable-but-unbound from opaque/unavailable. Only a separate
host-owned, exactly identity-bound delivered-input receipt can supply readable
text when available; do not decrypt, read keys or infer it from packet contents
or participant summaries. Unknown binding remains unverified.

`assignment` prepares the assignment, then records `launching` intent with no
invocation. Dispatch only after both steps commit. `observe` then attaches what
the host actually saw. Record interface model/effort separately; runtime
attestation stays unknown. Omit `--exit-code` when a native host exposes none;
an exit code alone proves no valid review. The backend never cancels a worker.

Native hosts can expose a canonical invocation path separately from a thread
UUID. Retain both identities and use an exact, unique mapping from host-owned
child source/parent metadata before joining lifecycle or review receipts. Do not
match a nickname, role or path suffix, guess a UUID, or use the writer and reviewer
aliases to hide one shared thread. Ambiguous, conflicting or unproven mappings
remain unverified. Resolving identity supplies no missing spawn request,
packet/artifact binding, accepted controls or terminal reviewer output.

`--reconciled` and `--absence-established` default to false and are recorded
host assertions, not proof. Use them only after checking the host or
supervisor, and give that evidence in `--reason`. The engine requires
`--reconciled` to change an `unknown`, `interrupted`, `blocked` or `completed`
assignment, and both flags to attach a different invocation identity. The
helper rejects contradictory flags (absence without reconciliation, either flag
without a reason, launching with an invocation) before writing anything; the
engine's own refusals leave the record unchanged. `--process-start` is optional
supporting evidence.

### Retrying an assignment

A retry keeps the same assignment ID, packet, original target and deadline; it
gets no fresh deadline, cap or assignment ID. The record-only CLI cannot record a
second launch intent and does not prove that a worker is gone. Without host
bookkeeping or a supervisor that can do both steps below, do not relaunch: the
retry stays blocked.

1. Record the old state, for example `ac_backend observe --record "$RECORD"
   --assignment write-1 --state interrupted --invocation session-a
   --boundary-observations "Lead session; no isolation"`.
2. Establish from the host or supervisor that `session-a` is actually gone. If
   that is not possible, do not relaunch. Reattach, wait or report the assignment
   as uncertain.
3. **Before spawning anything**, durably create a new pending-attempt record
   under `$HOST/retries/`. Number labels in sequence (`write-1.attempt-2`,
   `write-1.attempt-3`, ...). Never reuse or overwrite an earlier attempt file.
4. Launch. Then promptly record the actual new invocation in a
   `<label>.launched.json` file (same exclusive creation) **and** with `observe`.

Pending attempt `$HOST/retries/write-1.attempt-2.json` (times are Unix UTC
seconds, deadline values copied from `show`):

```json
{
  "kind": "agents-collab-retry-intent",
  "attempt": "write-1.attempt-2",
  "assignment": "write-1",
  "packet": "WRITER_PACKET",
  "agent": "current-session",
  "original_target": "advisory 30 minutes",
  "original_deadline": 1794220200,
  "previous_invocation": "session-a",
  "previous_absence_evidence": "Supervisor log: session-a exited 1794218950; process list empty at 1794219010",
  "state": "launching",
  "new_invocation": null,
  "created_at": 1794219020
}
```

The file is private host bookkeeping. It is not an engine receipt and does not
show whether a worker is alive. A private copy of the skill's
`assets/task-state.json` invocation entry may hold the same fields instead. Write
the draft JSON to a file `$DRAFT` inside the private `$HOST/` but outside
`$HOST/retries/`, then create the attempt file. Creation rejects invalid JSON,
fails if the label already exists and syncs the file before you launch:

```sh
mkdir -p "$HOST/retries"
python3 -c 'import json,os,sys
d=open(sys.argv[1],"rb").read(); json.loads(d)
f=os.open(sys.argv[2],os.O_WRONLY|os.O_CREAT|os.O_EXCL,0o600)
os.write(f,d); os.fsync(f); os.close(f)
g=os.open(os.path.dirname(sys.argv[2]),os.O_RDONLY); os.fsync(g); os.close(g)' \
  "$DRAFT" "$HOST/retries/write-1.attempt-2.json"
```

Use the same command to create `write-1.attempt-2.launched.json`, for example
`{"attempt":"write-1.attempt-2","state":"running","new_invocation":"session-b","observed_at":1794219040}`.
Only after both steps, attach the replacement:

```sh
ac_backend observe --record "$RECORD" --assignment write-1 --state running \
  --invocation session-b --reconciled --absence-established \
  --reason "Attempt write-1.attempt-2: supervisor log and process list show session-a exited before relaunch" \
  --boundary-observations "Lead session; no isolation"
```

**On resume**, an attempt file without a matching `.launched.json` is a pending
intent. Before any new worker starts, check the host or supervisor for that
attempt. If it launched, record its invocation as in step 4. If it definitely did
not launch, create `<label>.not-launched.json` with that evidence. Then a later
attempt, under the next label, may begin at step 2. If you cannot tell whether it
launched, start nothing. Report the uncertainty and block the task
(`command --entity task --action block`); never risk a duplicate worker.
A `<label>.launched.json` whose invocation `show` does not list means step 4's
`observe` did not commit. Reconcile the actual host or process, then attach that
invocation with its actually observed state and the step 4 flags and reason;
launch nothing. Unknown liveness still blocks any further launch.
`observe --state launching` only re-records missing intent for a still-prepared
assignment.

## Review contract

The reviewer's terminal final message is this complete JSON object and nothing
else: no prose, heading or fences before or after it. Any summary belongs in
`limits`, verification descriptions or findings. If the reviewer also writes the
assigned output file, the file holds the same JSON object as the final message.
For ordinary CLI-backed reviewers, the
[recorded transport procedure](#dispatch-a-recorded-assignment) supplies this
contract with the exact assignment, packet and artifact identities. A writer
instead receives the writer report contract.
Manual mode uses its own output contract. For a quota replacement, the lead
supplies this complete contract using the
[replacement dispatch procedure](#dispatch-the-quota-replacement).

Review instructions must not ask for a different final output, such as "a JSON
file plus a concise summary". Ask for findings in the schema fields. The native
contract states that it supersedes a conflicting request, but a contradictory
packet still wastes the review. A result file, preview, wait summary,
progress note or self-report is not terminal evidence: import the host-retained
terminal final message, and if a written file differs from it, retain both and
treat the review as unresolved. The schema:

```json
{
  "schema_version": 2,
  "assignment": "ASSIGNMENT_ID",
  "artifact": "ARTIFACT_HASH",
  "packet": "PACKET_HASH",
  "verdict": "pass",
  "verification": [{"category":"reviewer_opinion","description":"What was inspected","object":"ARTIFACT_HASH"}],
  "limits": "Checks not run and limits of supplied evidence",
  "findings": [],
  "fresh_session": "Observed session boundary or uncertainty",
  "automatic_context": "Observed instructions, memory, hooks and plugins",
  "tool_boundary": "Actual available tools and source-write restriction",
  "prior_refs": []
}
```

All shown top-level fields are required and extra fields are refused.
`schema_version` is integer `2`; `verification` is a nonempty array, and
`findings` and `prior_refs` are arrays. `limits`, `fresh_session`,
`automatic_context` and `tool_boundary`
are nonempty **strings**, never lists. Each verification item has exactly the
string fields `category`, `description` and `object`; its object must be a
registered evidence hash, not an invented test-output hash.

For an ordinary assignment, `fresh_session` describes the session boundary or
uncertainty. For a quota-continuation assignment, replace it with the **exact
completed invocation string**, with no surrounding explanation. Record the
session-boundary narrative in `limits` or `tool_boundary` instead.

Verdicts are `pass`, `changes_required` or `blocked`. Verification categories are
`source_claim`, `verified_observation`, `interpretation`, `reviewer_opinion`,
`unknown` and `unavailable`. Each finding has nonempty `id`, `location`,
`scenario`, `evidence`, `uncertainty` and `recommendation`, plus boolean
`material`. A pass cannot contain material findings. The assignment must first
be observed `completed`.

### Finding identity

In both review schemas, use 1–40 ASCII characters for each finding `id`.
Start with a letter or digit, then use letters, digits, `_` or `-`. For
example, `finding-1` is valid and `finding.1` is not.

Under `schema_version` 2, number findings `F1`, `F2` and so on without an
assignment prefix. IDs must be unique only within that review, so two
reviewers and a later round may each report `F1`. Under `schema_version` 1,
IDs must be unique across the whole task.

The record CLI derives the full key of every finding as
`ASSIGNMENT_ID/LOCAL_ID`, with each part percent-encoded (letters, digits,
`-`, `.`, `_` and `~` stay literal; every other byte becomes uppercase `%XX`).
`review-1/F1` and `review-2/F1` are different findings. `show` lists each key in
`finding_keys` with its assignment, local ID, review, artifact and decision.

`findings` holds only what this review reports as new. A review that refers to a
finding from an earlier accepted review of the same task, for example to say it
is fixed or still open, puts that finding's full key in `prior_refs` and does not
repeat it in `findings`. A rendered dispatch message lists the keys the reviewer
may cite. For a [quota replacement](#dispatch-the-quota-replacement), whose
message the lead writes, `check-replacement-output` returns them. A
current-client initial review and its follow-up, shortened to the two fields:

```text
review-1    (initial)    "findings": [{"id": "F1", ...}],  "prior_refs": []
review-2    (initial)    "findings": [{"id": "F1", ...}],  "prior_refs": []
review-1-r2 (follow-up)  "findings": [],                   "prior_refs": ["review-1/F1", "review-2/F1"]
review-2-r2 (follow-up)  "findings": [{"id": "F1", ...}],  "prior_refs": ["review-2/F1"]
```

These four results import unedited and record three findings: `review-1/F1`,
`review-2/F1` and `review-2-r2/F1`. Import rejects, with the original bytes
retained and accepted state unchanged:

- two findings with the same ID in one review;
- a `prior_refs` entry that is repeated, not in the canonical encoding, names the
  review's own assignment, or names no finding of an accepted earlier review of
  this task (unknown or belonging to another task);
- a finding ID that contains `/`: an earlier finding is cited in `prior_refs`,
  never reported as new under its earlier assignment.

A rejected result does not use up the assignment's one valid result. Obtain a
corrected terminal result through the documented retry for that transport and
import it for the same assignment. The assignment, deadline and round limits are
unchanged; a completed review is never replaced.

The skill and the record CLI must agree on this contract. The CLI's
`backend capabilities --json` reports `"finding_identity": 1`. Reviewer
dispatch, the replacement output check for a reviewer, and import of a result
that declares `schema_version` 2 or `prior_refs`, stop with an upgrade
instruction when the configured CLI does not
report the same number; nothing is dispatched, imported or changed, and existing
records stay readable after the upgrade. The same instruction appears when an
older CLI is pointed at a record that already holds such reviews. An older skill
with the current CLI keeps working on the earlier contract below.

A Grok Build preparation receipt records the contract version of its frozen
prompt as `finding_identity`. An attempt that an earlier skill prepared has no
such field. Its startup check, import and reconciled retry rebuild the exact
earlier prompt, and the stored digest must still match. That review returns
and imports under the earlier contract.

**Earlier contract.** A result with `schema_version` 1 has no `prior_refs`, and
its finding IDs must be unique across the whole task (the former
`review-1-F1` prefix convention). The CLI still validates, imports and replays
such results byte for byte; a reused ID is rejected with the instruction to
upgrade. [Chunked Antigravity reviews](review-protocol.md#experimental-chunked-antigravity-review)
still use this contract: their fixed final-turn template is bound by retained
chunk evidence. That template asks for no assignment prefix, so a chunked
review that reports an ID another review of the task already recorded, such
as `F1`, is still rejected. This transport has no finding identity support
yet. Once a task accepts a `schema_version` 2 review,
its record moves to format 10 (or 11 for a FreeHand writer record), which an
older CLI refuses to open.

`import-review` checks the assignment named by the result against the registered
owner of the input file before applying transport checks. A file registered to
multiple assignments is ambiguous. If the file has no registered owner, the
named assignment still determines the applicable transport checks.

`import-review` retains original bytes and exits 1 unless `valid_review` is true
(`validation: "valid_structure_only"`); rejected or incomplete results stay as
evidence. Disclose any explicit host adaptation. Structural validity attests
neither truth nor authority.

## Dispositions and completion

`evidence --input FILE` retains actual UTF-8 check output or disposition text and
returns its object hash (`EVIDENCE_HASH`). A stored assertion alone does not prove
that a check ran. The helper stores the text as the reason of a `task reconcile`
mutation, so the call is also a reconciliation: incomplete files in the record's
`staging/` move to `quarantine/` (listed as `quarantined` in the result; nothing
is deleted). Because reconcile would turn an unattached launch intent into
`unknown`, `evidence` refuses while any assignment is still `launching`; attach
the launched invocation with `observe` first. Record each finding decision
through the generic command with this `disposition.json`:

```json
{"finding":"review-1/F1","decision":"addressed","reason":"Follow-up review of the changed artifact passed","evidence":["EVIDENCE_HASH"],"authority":"lead","criterion_compatible":true}
```

```sh
ac_backend command --record "$RECORD" --entity finding --action resolve --input "$HOST/disposition.json"
ac_backend complete --record "$RECORD" --evidence "$EVIDENCE_HASH" --reason "Criteria and checks covered"
```

`finding` is the full key from `finding_keys` in `show` and selects exactly one
finding; the result repeats the key it recorded. A bare ID such as `F1` is the
earlier lookup and works only while one recorded finding has that ID. When
several do, the command is refused, changes nothing and lists the full keys to
choose from.

Decisions are `addressed`, `rejected`, `deferred` or `unresolved`; `authority`
must equal `--actor`. Addressed material findings need a changed artifact and a
passing follow-up; rejections need evidence. `complete` maps the evidence to every
declared criterion and check. Tasks with `--approval` need the low-level contract
via `command --entity task --action complete` and an input such as
`{"artifact":"ARTIFACT_HASH","criteria":{"C1":["EVIDENCE_HASH"]},"checks":{"unit-tests":["EVIDENCE_HASH"]},"approvals":{"owner":["APPROVAL_EVIDENCE_HASH"]},"reason":"..."}`,
where the approval object contains the person's actual approval.

Completion follows verdicts, not dispositions. The latest review packet must name
the current artifact, and every required reviewer's result on it must be `pass`.
While any current result is `changes_required`, `complete` is refused even if
every finding is `rejected` with evidence or compatibly `deferred`. The only path
forward is a changed artifact and a follow-up round, within the
effective task review limit, in which all required reviewers pass. Its baseline
is `max_followup_rounds`; only an explicit [task amendment](#task-review-allowance-amendment)
can increase it. A follow-up packet
on the same artifact is refused and there is no adjudication command for it. A
disagreement with a finding therefore needs a changed artifact and new reviews,
or the task stays blocked: report it, then block or cancel. Do not start a new
task to reset rounds. Material findings also keep needing a resolved,
criterion-compatible disposition after the follow-up passes.

`task block`, `activate`, `cancel` and `reconcile` take `{"reason": "Concrete
reason"}` through `command`. `reconcile` marks unattached launch intents
`unknown`; it never relaunches, resets deadlines or declares a worker stopped.
A read-only writer disposition can remain host-tracked as evidence without a new
source-writing assignment.

## Partial helper failure

`start`, `context` and `assignment` each run several engine mutations and are not
atomic. On failure, stderr names `incomplete_workflow`; that JSON lists each step
as `committed` or `incomplete` with a trace folder holding its request, input,
stdout and stderr. Before continuing:

1. Run `show` and `check`; compare the revision, artifacts, packets and
   assignments with the last committed step.
2. Establish whether any worker was launched and which packet it received.
3. Continue only the missing step. After a committed `assignment prepare`,
   re-record the intent:

   ```sh
   ac_backend observe --record "$RECORD" --assignment write-1 --state launching \
     --boundary-observations "Host dispatch has not occurred"
   ```

   After a committed freeze but rejected seal, rerun `context` with corrected
   flags. The helper has no seal-only step, so this freezes again; the earlier
   committed freeze stays in the record as evidence. Inspect `show` and the new
   workflow JSON afterwards.

Never repeat `start` or `assignment` blindly, and never rerun any helper under
new task/assignment IDs. Rejected operations are not retried automatically;
revision conflicts need inspection. Use `show`, `check` and `packet` for
resumption. Backend selection does not enable automatic skill discovery or
establish quality, token or productivity gains.
