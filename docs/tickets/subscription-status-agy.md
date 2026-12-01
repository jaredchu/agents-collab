# Implement the Antigravity CLI subscription adapter

## Status

Completed. The Antigravity CLI adapter passed offline tests against the
[shared Rust contract](subscription-status-core.md).

## Scope

Use the supported Antigravity CLI (`agy`) status surface confirmed in
discovery. Keep observed sign-in, plan entitlement, and usage separate,
especially where the CLI exposes only some of those signals.

## Done when

- The result reports the installed version and fields supported by the
  selected interface, with unavailable fields explicit.
- Authentication, plan, usage, and model access each retain their own evidence
  and status.
- Sanitized fixtures cover incomplete output, a missing CLI or unsupported
  status surface, and malformed responses.

## Outcome

The [adapter](../../cli/src/subscription/antigravity.rs) uses `agy --version`
and a guarded `agy --print /usage`. It runs the quota command on verified
CLI 1.5.20 with slash handling explicitly enabled for the invocation.
It reports remaining percentages for both model groups by quota window.
The `--gemini-only` status and watch option filters to Gemini Models.
It keeps valid selected rows when a sibling is malformed and
reports absent or invalid reset times as unknown. Authentication and plan
are unknown on a usable quota report because it supplies neither field.
Catalog is unsupported by the selected surface.

The [offline fixtures](../../cli/src/subscription/antigravity/tests.rs)
cover zero percentages, epoch and malformed reset timestamps, conflicting
rows, missing executables, command failures, and private-field filtering.
A standalone check against the installed CLI returned four quota rows with
both observed and unknown reset states.
The [integration ticket](subscription-status-verification.md) tracks
command wiring and live verification across all four providers.

[Parent plan](../plans/live-subscription-status-cli.md)
