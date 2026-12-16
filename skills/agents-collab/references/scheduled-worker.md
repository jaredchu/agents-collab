# Scheduled packet worker (experimental source)

This optional local host helper supervises **one** already recorded assignment.
It does not select a worker, start a schedule, install a runner, supply isolation
or authorize a model. No launcher or permission file is shipped. The interactive
review qualification does not extend to scheduled work. Use only on a separately
authorized host with a tested isolation boundary. Otherwise leave work pending.

## Before preparing an assignment

Check [backend status and limits](backend.md#select-the-backend), storage,
access and assignment timing. Use the saved profile and ordinary `start`,
`context` and `assignment` commands. Verify the specific role, packet contents,
project, budget, empty workspace and runner isolation before committing launch
intent. Do not downgrade required timing or attestation. The record-only backend
still refuses those requirements. Use a single trusted coordinator; reconcile
an existing slot and item before creating a record. Never rerender a completed
invocation, substitute a model, or retry an uncertain launch.

Use a dedicated foreground Python process with default child handling and
`os.waitid` with `WNOWAIT` (tested on macOS with Python 3.14). A Python
without that support cannot launch a worker. Check this before assignment.

The operator must separately provision `~/.config/agents-collab/scheduled-workers.json`
(an array) and the approved runner source beside it, regular owner-only files,
outside the project. Use the account's actual home, not a task-supplied HOME.
Each entry has exactly these fields:

- `job`, `project` (canonical scheduled Git root, also the record repository),
  `record_project` (profile storage label), `agent`, `role`, `transport`,
  `model`, `effort` (resolved level). Exactly one entry must match all fields.
- `runner` (canonical absolute path to a self-contained Python host runner),
  `sha256` (approved bytes), `seconds` (integer call cap, 1–3600).

These are operational checks within an already trusted user account, **not**
protection against a process that can edit that account's files. Schedule data
can be forged. Never give an untrusted job access. The runner must independently
check authority for the actual packet, enforce the approved provider, fresh
worker, no tools or unrelated context, and a shorter timeout with cleanup. It
must not let its client inherit the host environment or private work directory.
Do not configure a raw model CLI as the runner. Keep credentials, diagnostics
and transcripts out of output. No paid fallback or extra approval is implied.

## Dispatch and recovery

From the native lead, with its original `FREEHAND_SESSION`, `SCHEDULED_JOB`,
`SCHEDULED_SLOT` (UTC with microseconds), `SCHEDULED_PROJECT` and
`SCHEDULED_DEADLINE_MONOTONIC` intact, invoke the installed script once:

```sh
python3 -I -B <skill-dir>/scripts/scheduled_worker.py --record "$RECORD" --assignment "$ID"
```

The tool-call budget must cover the worker and reconciliation. Never detach
an unattended worker. An exclusive `host/scheduled-<assignment-id-sha256>/`
attempt precedes launch. The frozen runner uses the same Python interpreter
in isolated mode without site packages, a private working directory and a
minimal environment. Stdin is one JSON object containing `run` (job, slot,
project, session), `record_sha256`, `dispatch` from the existing renderer,
`effort`, `runner_sha256` and `deadline_monotonic`. Pass **only** the renderer's
exact UTF-8 message to the worker. Keep host controls outside the prompt.

- `claude-cli` writer: packet-only proposal, no direct edits. The host runner
  independently verifies the worker and returns one JSON object with
  `message_sha256`, `model`, `effort`, fresh `session_id`, `isolated: true`,
  `fresh: true`, `tools: []` and exact terminal `summary`. These are host
  assertions, not runtime proof. The lead must validate the proposal, apply any
  authorized changes separately, and freeze the exact result for review.
- `freehand-cli` reviewer: use the rendered argv in an isolated client. Return
  its original tool-free NDJSON stdout. The helper uses the recorded CLI's
  stream-checked import. A structurally valid result may reject the work.

The effective deadline is the earliest of the local call cap, original
assignment deadline and scheduler deadline (five seconds reserved on the last
two). The helper bounds stdout to 8 MiB and supervises the local process group.
During supervision, ordinary TERM, HUP or INT requests a stop. On runner exit,
failure or cancellation the host signals the local runner group before reaping
its leader. On macOS, signaling a group containing only the exited leader can
return a permission error. Only a bounded check of numeric IDs and process
states confirming that sole zombie permits success. Remove that exception if
supported macOS releases return a missing group for this case instead.
External resources, detached descendants and hard parent termination require
independent runner enforcement. The host CLI's record operations are not a
hard real-time transaction. A timeout, incomplete receipt, interrupted call,
changed policy or ambiguous state is a hold, not evidence of absence. Keep
private attempt files, inspect `show` and `check` on the original record and
reconcile the actual worker before any further action. A failed import can
leave a completed invocation without an accepted review. Do not delete a claim
or use another dispatch method to repeat an attempt. The helper never resolves
findings, approves work, completes a task or publishes anything.
