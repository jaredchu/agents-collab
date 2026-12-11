# Add a live subscription status dashboard in the terminal

## Status

Completed in the current source build. The terminal dashboard reuses the
same four provider checks as human status and v2 JSON. See the
[Grok Build follow-up](../plans/grok-build-migration.md#3-verify-and-add-subscription-status-separately)
for the current provider set and the [one-shot verification](subscription-status-verification.md)
for the original rollout.

## Scope

Reuse the [status contract](../subscription-status-contract.md) and the existing
Codex, Claude CLI, Grok Build and Antigravity CLI adapters. Keep the one-shot
human and JSON commands available for scripts and occasional checks.

Run `agents-collab subscription watch` for the 60-second default or supply
`--refresh-interval SECONDS` with a positive whole number. Each interval begins
after the previous checks finish. See the [CLI guide](../cli.md#live-dashboard).

## Done when

- A single terminal view shows all four providers, including sign-in, plan,
  quota, and reset information as available. It shows when results were
  checked and distinguishes an unavailable result from a stale observation.
- The first check starts on launch. The configured positive interval controls
  subsequent checks. A slow check does not start overlapping refreshes or create
  a queue of missed checks. Provider failures leave the other results visible.
- The dashboard updates in place, handles terminal resize and exits cleanly
  with Ctrl+C. The one-shot commands remain suitable for redirected output.
- Recurring checks use existing authorized sessions and verified status
  surfaces. They launch no model inference and display no account identifiers,
  credentials or raw provider output.
- Verification covers timed refreshes, a slow provider, a transient failure,
  terminal cleanup and live observations from all four installed CLIs.
  Document how the terminal finds the Codex executable when it is bundled
  with the desktop app but absent from a normal shell's `PATH`.

## Outcome

A [pseudo-terminal test](../../tests/test_subscription_watch.py) verified
that other providers remain visible during a slow check and that the next
refresh waits for it to finish. The test also exercised a transient failure,
stale values, recovery through sign-out, resize, and scrolling. Separate
checks verified that Ctrl+C and SIGTERM reap an active probe and restore the
terminal. The [CLI guide](../cli.md#live-dashboard) covers the bundled Codex
executable on macOS.

Before the Grok Build switch, on 30 November 2026, three one-shot checks across the installed CLIs took
4.0 to 5.2 seconds each. Two consecutive dashboard cycles with a 10-second
configured delay displayed results from all four providers. Ctrl+C restored
the original screen. These checks used existing sessions and the same
[read-only provider status surfaces](../subscription-status-sources.md).

### Grok Build follow-up

On 1 December 2026, the source dashboard completed two consecutive refreshes
with Grok Build in the four-provider report. Its card showed the recognized
plan, weekly shared quota as a remaining percentage, and the reset time.
The Gemini-only Antigravity filter remained active. Pressing `q` restored the
screen. [Provider check](../subscription-status-sources.md#grok-build)

### Claude snapshot-lock follow-up

Closed on 1 December 2026. The collector waits up to two seconds for the
snapshot lock and rejects acquisition at or after the deadline. On timeout, it
preserves the exact result envelope and leaves the saved quota untouched.
[CLI guide](../cli.md#experimental-capture-from-a-claude-delegation).

The [Rust regressions](../../cli/src/subscription/statusline.rs) use real file
locks to verify contention and expiry. The [CLI regression](../../tests/test_subscription_watch.py)
checks the busy warning, unchanged snapshot bytes, and exact result output.
The revised patch passed both independent reviews, 381 local tests, and Clippy.
Both reviewers noted an optional test for acquisition completing at the deadline.

A separate first-create race affected parallel captures before the lock-wait
deadline started. The collector now opens the existing private lock or
creates it exclusively. The concurrent regression checks that each open
returns the same inode. The fix passed focused independent review and
two-process stress testing.

### Claude watch shutdown check

The preview.13 hosted CLI run and its retry both reported a SIGKILL in the
Claude shutdown regression. A local reproduction filled the test's
pseudo-terminal output buffer. Watch reached screen restoration, then
blocked while flushing terminal output until the harness killed it.
The harness now drains output during the three-second graceful shutdown
window. The regression fills the buffer before SIGTERM and verifies
screen restoration, a clean exit, and cancellation without a quota snapshot.
[Hosted failure](https://github.com/jaredchu/agents-collab/actions/runs/48827757559/attempts/2) ·
[Regression](../../tests/test_claude_refresh.py)

[Parent plan](../plans/live-subscription-status-cli.md)
