# Define the Rust CLI contract and shared probe runner

## Status

Completed. The shared Rust report, renderers, and probe runner passed
offline tests. Astra and Neon passed the design.
[Provider discovery](subscription-status-discovery.md) is complete.
[Discovery matrix](../subscription-status-sources.md).

## Scope

Implement the shared code for `agents-collab subscription status` in the
[existing Rust CLI](../cli.md). The shared code serves the human-readable
report and `--json` for Codex, Claude CLI, Cursor CLI, and Antigravity.

Each field reflects provider evidence. Antigravity can report quota with its
plan field unknown. Manual plan overrides are outside the first version.
Keep the shared runner and adapters independent of task records and profiles.

## Contract

The [concrete result and runner contract](../subscription-status-contract.md)
defines the wire fields, coverage rules, quota encoding, process budgets,
and privacy boundaries. [Synthetic full reports](../subscription-status-examples.json)
cover successful probing, partial results, missing executables, deliberate
skips, malformed quota rows, and the Codex login fallback after an account
probe failure.

## Done when

- The command, stable JSON contract, and exit behavior are documented.
  The contract distinguishes unknown or unsupported values from signed-out,
  unavailable, or exhausted states.
- The runner handles missing executables, bounded waits, failures, and
  unexpected process output without leaking raw output or credentials.
- Offline tests establish field provenance, failure isolation, and consistent
  human and JSON results with synthetic inputs.
- The provider tickets can implement their adapters against the shared
  contract.

## Review outcome

Astra and Neon agreed on the command scope. Both requested more detail
before implementation.

- Define provider IDs, field states, source identifiers, and the rules for
  provider outcomes and overall coverage. Add examples for fully probed,
  mixed, and all-unavailable results.
- Specify the quota row shape and reset encoding. Preserve observed zero
  values and distinguish an empty quota list from an unavailable probe.
- Specify runner-owned deadlines, output limits, cleanup, and retention
  of valid sibling evidence. Define which diagnostics may be shown and
  test both display modes for credential and account identifier leakage.

Both follow-up reviews imported successfully and requested changes.

- Both reviewers asked for exact field evidence for deliberate skips and a
  signed-out example that shows how those skips affect coverage.
- Astra asked how malformed quota rows affect valid siblings, and how a
  response with only malformed rows differs from an explicit empty list.
- Neon asked for a deterministic executable lookup and exact results for a
  missing binary. It also asked how the Codex adapter issues conditional
  requests in one session and records initialization failures.
- Neon suggested clarifying how child deadlines use the remaining provider
  budget, what output reaches the adapter after a nonzero exit, and how the
  report caps version and catalog data.

Both reviews of the revised contract and five example reports imported.
Neon passed. Astra requested a precedence rule for when the Codex account
probe fails and the login fallback confirms sign-out or non-ChatGPT access.
The draft permits both `prerequisite_failed` and `not_applicable` for the
skipped quota probe. Codex coverage remains partial because the primary
account probe failed.

Neon noted two optional clarifications. Define which failed probe supplies
authentication provenance when both account probes fail, and use
`not_reported` for a malformed exhaustion value.

Both final reviews passed and imported on the revised contract. When the
Codex account probe fails, a conclusive login fallback supplies authentication
while quota remains unavailable with `prerequisite_failed`. The sixth
synthetic report illustrates that behavior and partial coverage. A successful
direct account probe can still establish `not_applicable` for quota.

## Implementation outcome

The [shared module](../../cli/src/subscription/mod.rs) computes coverage and
renders both formats from one report. The [runner](../../cli/src/subscription/runner.rs)
supports injectable lookup, bounded one-shot commands, and an interactive
JSON-RPC session with process-group cleanup. The
[report tests](../../cli/tests/subscription_status.rs) use all six synthetic
reports, and the [runner tests](../../cli/src/subscription/runner/tests.rs)
exercise subprocess timeout, output limits, reaping, and RPC failures.

The parent plan tracks the provider adapters. The
[integration ticket](subscription-status-verification.md) owns command wiring
and live verification. Carry Neon's optional clarifications into the
relevant provider adapters.

[Parent plan](../plans/live-subscription-status-cli.md)
