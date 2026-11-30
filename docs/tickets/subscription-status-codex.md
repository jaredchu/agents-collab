# Implement the Codex subscription adapter

## Status

Completed. The Codex adapter passed offline tests against the
[shared Rust contract](subscription-status-core.md).

## Scope

Use the supported Codex status surface confirmed in discovery. Identify the
credential mode for the current CLI session where it is exposed. Report
subscription information only when the selected surface supports it and
distinguishes it from other access modes.

## Done when

- The result identifies the installed CLI and reports session, entitlement,
  and usage observations supported by the discovered interface.
- Missing quota or reset details remain unknown. A failed quota probe is
  reported as unavailable. A signed-in session leaves model entitlement and
  remaining quota as separate observations.
- Sanitized fixtures cover available, missing, and malformed responses for
  the selected interface.

## Outcome

The [adapter](../../cli/src/subscription/codex.rs) reads account and quota
through one bounded App Server session. A failed account probe can fall
back to `codex login status` for authentication. Plan and quota retain the
failed prerequisite evidence. Metered windows are reported once per bucket,
with independently validated reset timestamps. The bucket-level reached
state leaves per-window exhaustion unknown.

The [offline fixtures](../../cli/src/subscription/codex/tests.rs) cover the
read-only request sequence, sign-out, alternate credentials, malformed
responses, and filtering private fields. The installed Codex CLI also
returned its sign-out result with exit 1 in an isolated credential-free
configuration. The [integration ticket](subscription-status-verification.md)
tracks the existing-account live check and public command wiring.

[Parent plan](../plans/live-subscription-status-cli.md)
