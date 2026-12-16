# Build a Rust CLI for live subscription status

## Status

The one-shot report is implemented in the current source build. It returns
one report for all four providers and passed
[offline and live verification](../tickets/subscription-status-verification.md).
[Provider discovery](../subscription-status-sources.md).

The source also includes a terminal dashboard with a configurable refresh
interval. The [Grok Build follow-up](grok-build-migration.md#3-verify-and-add-subscription-status-separately)
replaces Cursor in the dashboard and default human and JSON reports.
Scripts can still request v1 JSON with `--schema-version 1`.
[Usage](../cli.md#live-dashboard) · [Verification](../tickets/subscription-status-watch.md).

## Scope

Build a local Rust command-line tool that checks the currently authorized
subscription through Codex, Claude CLI, Cursor CLI, and the Antigravity CLI
(`agy`). A single invocation should report the four providers independently.
Use each CLI's supported local status surface where one exists.

Separate these observations in the result.

- CLI availability and version.
- Authentication status for the existing session.
- Subscription or entitlement status when the provider exposes it.
- Usage, quota and reset information when the provider exposes it.

Treat authentication, subscription plan entitlement, remaining quota, access
to an individual model, and successful model turns as separate observations.
Runtime observations of sign-in, plan, or remaining quota do not establish
access to an individual model or confirm that a model turn will succeed. Keep
unavailable or unknown fields explicit and attribute each reported value to
its provider status surface.

The existing [profile validator](../../skills/agents-collab/scripts/validate_profile.py)
checks configuration structure. The command reports runtime status
observations separately from profile validation, leaving unverified fields
unknown.

## Done when

- A human can scan all four results and an agent can consume the same facts in
  a stable JSON format.
- A missing CLI, signed-out session, timeout or unexpected response produces a
  provider-specific result without discarding results from the other CLIs.
- Checks use existing authorized access. Probe results omit credentials,
  account identifiers, and raw authentication output.
- Offline fixtures cover success, missing information and failures across the
  four providers. Live verification uses the installed CLIs and states exactly
  which entitlement and usage signals were observable.

## Work tickets

1. [Verify provider status sources](../tickets/subscription-status-discovery.md).
   Completed. [Discovery matrix](../subscription-status-sources.md).
2. [Define the Rust CLI contract and shared runner](../tickets/subscription-status-core.md).
   Completed.
3. Implement the provider adapters against the shared contract. These tickets
   can proceed independently once the contract is ready.
   - [Codex](../tickets/subscription-status-codex.md). Completed.
   - [Claude CLI](../tickets/subscription-status-claude-cli.md). Completed.
   - [Cursor CLI](../tickets/subscription-status-cursor-cli.md). Completed.
   - [Antigravity CLI](../tickets/subscription-status-agy.md). Completed.
4. [Integrate and verify the command](../tickets/subscription-status-verification.md).
   Completed.
5. [Add a live terminal dashboard](../tickets/subscription-status-watch.md).
   Completed in source.
