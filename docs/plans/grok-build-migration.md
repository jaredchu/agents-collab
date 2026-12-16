# Replace Cursor CLI with Grok Build

## Status

The opt-in migration is complete as of December 12, 2026, for packet-only
reviews under the verified macOS arm64 host sandbox. The installed preview.13
skill and CLI v0.1.10 passed the [live verification](#preview13-live-verification)
with Grok Build 1.0.106. The dashboard and default status report also use
Grok Build, and the [status checks](../subscription-status-sources.md#grok-build)
verified sign-in, plan, remaining quota and reset. A real project review
previously imported on retry under the macOS host sandbox.

[Native strict startup](../tickets/grok-build-native-strict-startup.md) has a
separate open ticket. Existing Cursor profiles can migrate explicitly. Their
old records retain the original transport identity.

## Verified inputs

- Grok Build 1.0.96 advertises single-turn mode, prompt files, structured
  output, model and effort controls, and process-level tool controls. The
  installed help also advertises `grok usage --json` for plan usage and says
  that it requires Grok's background service. [CLI reference](https://docs.x.ai/build/cli/reference) ·
  [Headless scripting](https://docs.x.ai/build/cli/headless-scripting)
- `agent` can resolve to the same binary as `grok`. The historical
  [Cursor review renderer](https://github.com/jaredchu/agents-collab/blob/v0.2.0-preview.13/skills/agents-collab/references/review-protocol.md#fresh-cursor-cli-review)
  requires the resolved executable to report a supported Cursor version.
  The retired [preview.13 Cursor status probe](https://github.com/jaredchu/agents-collab/blob/v0.2.0-preview.13/cli/src/subscription/cursor.rs)
  used the same identity check.

## 1. Identify the executable before dispatch

The preview.13 Cursor renderer refused packet rendering if the resolved `agent`
reports a Grok Build alias or an unrecognized version. The `grok-build-cli`
renderer verifies the canonical `grok` executable. The
[preview.13 subscription status tests](https://github.com/jaredchu/agents-collab/blob/v0.2.0-preview.13/cli/tests/subscription_status.rs)
covered both the Grok Build alias and an executable switch after a positive
Cursor status version check.

The dispatcher and status adapter accept the same managed and standalone
Grok Build banners, checked against shared fixtures. The Grok version and
billing probes use controlled startup settings outside the caller's project.
The historical Cursor check used the same startup isolation with the
Cursor-compatible `--version` argument. Both implementations cap version
stdout at 1 KiB and reap timed-out or oversized probes.

## 2. Verify and add packet-only reviews

Use a synthetic packet for the first headless review. Test prompt-file delivery,
structured output, and a fresh session in a private workspace. Verify the
effective tool allowlist, sandbox, and controls for inherited hooks, MCP,
memory and subagents. A session that cannot enforce the packet-only boundary
is ineligible. Use the existing subscription sign-in and verify the actual
model ID and effort the installed CLI accepts. [Grok Build permissions](https://docs.x.ai/build/features/permissions) ·
[Configuration scopes](https://docs.x.ai/build/settings)

Keep the final model output bound to its assignment, packet, artifact, and
invocation. Test import with a complete result, including source witnesses,
then verify rejection of malformed, truncated, wrong-session, and duplicate
terminal outputs. Record one successful synthetic live import before using it
on a project packet. Start as an explicitly selected reviewer and keep recipe
changes outside the transport pilot.

**Pilot outcome.** Grok Build 1.0.96 with `grok-4.7` reviewed a synthetic
arithmetic contract and identified the planted implementation bug in one
turn. The initialization reported OAuth, `dontAsk`, no tools, MCP servers or
skills. The stream contained no tool events. All position witnesses and the
unchanged terminal JSON passed the source skill's import checks. Medium was
requested through the CLI. Internal reasoning effort was unmeasured.

The local native sandbox rejected a Docker runtime socket symlink before
starting the model. The successful turn used an independent macOS sandbox with
verified off-workspace read/write and runtime-socket restrictions. The pilot
established this host-specific path for a synthetic packet. Native startup
and project packets remained open at that stage.

## 3. Verify and add subscription status separately

On 1 December 2026, Grok Build 1.0.96 directed `grok usage --json` to the
interactive `/usage` screen. The installed CLI's stdio billing extension
provided the plan and shared weekly quota on existing sign-in and returned
the expected authentication error from an isolated signed-out home. No model
turn was needed. [Probe evidence](../subscription-status-sources.md#grok-build)

`subscription watch` and human `subscription status` now use Codex, Claude
CLI, Grok Build, and Antigravity. `subscription status --json` uses the
same provider set. Preview.13 offered `--schema-version 1` for the historical
Cursor contract. The current candidate rejects that option before probing.
The [status contract](../subscription-status-contract.md) preserves its examples.

## 4. Switch after each path is verified

The setup wizard offers Grok Build, and the source skill describes the
packet-only review path, including the
[verified macOS fallback](../../skills/agents-collab/references/review-protocol.md#verified-macos-host-sandbox-fallback).
The renderer refuses unresolved inherited effort. The dashboard marks prior
Grok values stale after transient version failures and clears them when
executable identity or sign-in is lost. Keep Cursor records and prior verification readable
under their original transport identity. Migrate saved profiles explicitly after the pilot,
keeping logical reviewer aliases and recipe names stable where possible.

### Project review attempt

On 1 December 2026, native strict mode on Grok Build 1.0.96 again refused to
start because the Docker runtime socket resolved through a symlink. The
independent macOS policy passed canaries for reads from the checkout, including
via a symlink inside the workspace, writes outside the workspace, child process
creation and execution, and access to a local Unix test socket. The isolated
CLI inspection showed no loaded hooks, skills, plugins, or MCP servers.

One Grok 4.7 invocation received an 83,448-byte frozen packet for the default
subscription JSON change, covering four project files. Initialization confirmed
OAuth, `dontAsk`, and an empty tool set. The turn was still streaming reasoning
at the five-minute host cap. The reaped process left only initialization in
its retained event stream. The validator refused the incomplete stream, and
the backend verified the interrupted record with zero imported reviews.
All 13 subscription status tests passed independently.

### Project review retry

A user-approved retry reused the exact frozen prompt on the same assignment
and preserved the original advisory deadline. The host rechecked the sandbox
in a fresh private workspace and used a separate 20-minute process cap.
Grok 4.7 finished one turn in 233 seconds and returned `pass` with no
findings. The record engine accepted the unchanged terminal response, all
four checkpoints and the end marker, and verified record integrity.
The verdict covers the four frozen files for the default and legacy JSON
contract. The review did not exercise the provider adapters or run tests.

### Fresh home for each attempt

On Grok Build 1.0.97, a synthetic review using a previously used Grok home
reported bundled skills at initialization and was rejected. The same frozen
prompt imported from a fresh verified home. The mechanism that loaded the
bundled skills remains unverified.

The source skill now prepares a new private Grok home, workspace, and session
for each attempt. A reconciled retry requires the preparation receipt for its
last recorded session and compares the frozen request. The host verifies the
effective sandbox and read-only OAuth access before launch, then removes the
runtime after the process is reaped. The importer still checks the original
initialization and terminal stream. [Grok review procedure](../../skills/agents-collab/references/review-protocol.md#fresh-grok-build-cli-review)

The source workflow recovered from a controlled interruption before inference
and sent the same 5,908 prompt bytes from a new home. Grok 4.7 found both
planted defects and returned a valid `changes_required` result. The event
stream confirmed OAuth and zero tools, MCP servers, and skills. The record
integrity check passed, both disposable runtimes were removed, and the
original OAuth file was unchanged. Native strict mode still refused the
Docker socket on this Mac, so the live turn used the verified host sandbox.
All 275 Python tests passed.

In the commit-attribution follow-up, Grok Build 1.0.97 exposed 19 bundled
skills in the initialization event despite starting from a fresh home. The
host rejected the result after the turn finished. A retry on the same frozen
packet also used a fresh home and a macOS host sandbox that denied reads from
the bundled skills cache. Synthetic canaries verified that denial. The retry
reported zero skills and passed import. The exact activation trigger remains
unverified.

The [startup check](../../skills/agents-collab/references/review-protocol.md#fresh-grok-build-cli-review)
now validates the first event against the running assignment and its preparation
receipt. It shares the importer's initialization checks. In an offline test with
the record engine, the host rejected a synthetic worker's bundled skill, stopped
the worker before a result, and preserved the original startup event. A clean
retry preserved the assignment, frozen prompt, and advisory deadline and passed
the full stream import.

### Opt-in retry follow-up

An interrupted `route --review-required` Grok reviewer can attach a fresh
session after the host records reconciliation and confirms process absence.
An offline regression imports a review after two interruptions and verifies
the original deadline. It also checks rejection of missing absence evidence,
reuse of a writer or earlier reviewer session, and replacement of a completed
review. [Invocation rules](../cli.md#assignments-and-observations)

The retry regression now rejects missing, invalid, and mismatched preparation
receipts. A matching receipt allows a fresh session with the same prompt bytes.

An offline test exits the preparation process after creating the private
runtime and before publishing the receipt. Once the host confirms process
absence, cleanup records the incomplete attempt, and a new session prepares
the same frozen packet. Cleanup still requires a preparation receipt for an
observed session. [Recovery procedure](../../skills/agents-collab/references/review-protocol.md#fresh-grok-build-cli-review)

The importer now preserves the exact bytes of a verified event stream captured
inside attempt storage. An offline test confirmed the workflow receipt points
to a private copy with the original SHA-256 after runtime cleanup.

A synthetic credential fixture reproduced deletion after renaming a regular
`auth.json` over the staged OAuth symlink. Cleanup now refuses an unexpected
non-symlink entry and leaves the runtime private for reconciliation. The
regression verifies the replacement survives and the original credential is
unchanged. Whether Grok writes such a replacement during OAuth refresh remains
unverified.

### Release-candidate review follow-up

In a mixed native and Grok review, the importer now refuses a result that
names a different assignment from the registered output owner. An offline
regression verifies rejection for both the registered path and another name
for the same file, with no review credited. A matching native result still
imports and the Grok slot still requires its original event stream.
[Review contract](../../skills/agents-collab/references/backend.md#review-contract)

New Grok imports match the completed session to its preparation receipt and
recompute the frozen prompt digest without starting Grok. Offline tests
reject a missing or foreign receipt and mismatched packet, artifact, model,
effort, and prompt values. A valid receipt still supports import after
runtime cleanup when the original event stream is retained.

The Antigravity quota and account probes use the same resolved executable as
the version check. A synthetic CLI regression covers a managed alias change
between those commands. [Antigravity probe evidence](../subscription-status-sources.md#antigravity-cli)

The follow-up confirmed all three changes and found stale launch guidance in
the Grok preview. The command output and backend reference now direct callers
to prepare each attempt and use its supplied launch arguments and environment.
The preview test checks that guidance alongside the prepared import path.

### Preview.13 live verification

On December 12, 2026, the installed skill and CLI v0.1.10 matched the
preview.13 release archives. Grok Build 1.0.106 reviewed a one-file synthetic
pluralization patch using `grok-4.7`. All three host fixture checks passed.
The launch used the configured `auto` effort, which the bounded review policy
resolved to `medium`.

The first process was reaped when the running receipt omitted the resolved
effort. It emitted no startup or terminal bytes. The host recorded the
interruption and retried the same assignment and frozen prompt in a fresh
runtime with the resolved effort recorded. Sandbox canaries verified access
inside the workspace, read-only OAuth, and denial of checkout reads,
off-workspace writes, child processes, and unapproved local sockets.

The first event passed the startup check for the recorded session, model,
OAuth, and empty tools, MCP servers, and skills. Grok returned `pass` with
zero findings in one tool-free turn. CLI v0.1.10 imported the original
terminal bytes and verified the event-stream hash. The task completed and
passed committed-state and integrity checks at revision 17 with no completion
blockers. Both disposable runtimes were removed. This closes the opt-in
migration for the tested preview and host sandbox.
