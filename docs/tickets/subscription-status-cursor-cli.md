# Implement the Cursor CLI subscription adapter

## Status

Completed for the historical schema 1 report. The current source uses
[schema 2](../subscription-status-contract.md#envelope-and-providers) only.
The Cursor CLI adapter passed offline tests against the
[shared Rust contract](subscription-status-core.md).

## Scope

Use the supported Cursor CLI status surface confirmed in discovery. Keep
installed CLI availability, account sign-in, subscription entitlement, and
remaining usage as separate observations.

## Done when

- The adapter reports plan evidence and the advertised model catalog from
  their respective surfaces. It marks quota unsupported.
- The result identifies any unsupported or unknown fields.
- Sanitized fixtures cover signed-in and unavailable responses, missing
  entitlement information, and unexpected output.

## Outcome

The [preview.13 adapter](https://github.com/jaredchu/agents-collab/blob/v0.2.0-preview.13/cli/src/subscription/cursor.rs) uses JSON from
`agent status` and `agent about`. It retains recognized public IDs from
`agent models` and masks other IDs and private option values. It skips
plan and catalog after confirmed sign-out and
retains independently observed results when another check fails.

The [offline fixtures](https://github.com/jaredchu/agents-collab/blob/v0.2.0-preview.13/cli/src/subscription/cursor/tests.rs) cover
sign-in, signed-out skips, missing plan and catalog, malformed output, and
private-field filtering. A standalone adapter check against the installed CLI
observed authentication, plan, and catalog with the existing session and
confirmed the plan and catalog skips in a credential-free configuration.
The [integration ticket](subscription-status-verification.md)
tracks public command wiring and live verification across all providers.

[Parent plan](../plans/live-subscription-status-cli.md)
