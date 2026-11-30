# Verify subscription status sources

## Status

Completed. [Discovery matrix and response contracts](../subscription-status-sources.md).

## Scope

Inspect the installed Codex, Claude CLI, Cursor CLI, and Antigravity CLI (`agy`).
Compare installed help and supported local status commands with vendor
documentation. Use existing sessions and prefer status checks that avoid
launching a model.

## Done when

- Record the installed CLI version and exact invocation for every supported
  surface. Note whether it runs without a terminal or interaction, and record
  format, output channels, and observed exit status where applicable.
- Map each sign-in, entitlement, usage, quota, reset, or model-access signal
  to its field or text label and source. Label it observed locally,
  documented only, or unknown. Keep model access separate from plan and quota.
- Record model launch and quota use separately, with evidence or an explicit
  unknown. Start with documented read-only surfaces. Flag checks with unclear
  effects or authority before running them.
- Link sanitized examples or documented response contracts for usable
  surfaces. Identify the available success, missing-data, and failure
  evidence and gaps for later fixtures. Exclude credentials, account
  identifiers, and raw authentication output from all handoff material.

## Outcome

The matrix covers all four installed CLIs. Codex and Antigravity exposed
quota windows without a model call. Claude and Cursor supplied plan labels,
with unattended quota observations still unknown. The evidence and its
limits are linked from the [shared contract ticket](subscription-status-core.md).

[Parent plan](../plans/live-subscription-status-cli.md)
