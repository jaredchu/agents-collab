# Implement the Claude CLI subscription adapter

## Status

Completed. The Claude CLI adapter passed offline tests against the
[shared Rust contract](subscription-status-core.md).

## Scope

Use the supported Claude CLI status surface confirmed in discovery. Where the
interface exposes how the CLI authenticates, distinguish subscription sign-in
from other credential modes without printing credential values.

## Done when

- The adapter reports the installed version, observed authentication, and any
  supported plan label through the shared contract.
- The result keeps sign-in and subscription status separate. It marks quota
  and catalog as unsupported by the unattended interface.
- Sanitized fixtures cover reported session modes, incomplete output, and
  command failures.

## Outcome

The [adapter](../../cli/src/subscription/claude.rs) uses `claude --version`
and `claude auth status --json`. It reads recognized `subscriptionType`
labels for Claude account or OAuth sessions and preserves sign-in evidence
when optional fields are missing. It accepts the documented signed-out
status on exit 1 when the JSON explicitly confirms it.

The [offline fixtures](../../cli/src/subscription/claude/tests.rs) cover
alternate credentials, missing and malformed fields, command failures, and
private-field filtering in both output formats. The installed Claude CLI
also returned signed-out JSON with exit 1 in an isolated credential-free
configuration. The [integration ticket](subscription-status-verification.md)
tracks the existing-account live check and command wiring.

[Parent plan](../plans/live-subscription-status-cli.md)
