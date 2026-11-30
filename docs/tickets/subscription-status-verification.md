# Integrate and verify the subscription status command

## Status

Completed in the current source build. Uses the [shared runner](subscription-status-core.md) and the
[Codex](subscription-status-codex.md), [Claude CLI](subscription-status-claude-cli.md),
[Cursor CLI](subscription-status-cursor-cli.md), and
[Antigravity CLI](subscription-status-agy.md) adapters.

## Scope

Connect all four adapters to the chosen Rust command. Run offline scenarios
and a live check using installed CLIs and existing authorized sessions.
Document the command and the evidence each check can report.

## Done when

- A single invocation returns all four results. Offline integration tests
  cover a mixture of successful, missing, signed-out, timed-out, and
  unsupported providers.
- Human and JSON outputs agree. Confirm that normal output and failure
  diagnostics omit credentials, account identifiers, and raw auth output.
- Live verification records what each provider actually returned and which
  subscription, quota, and reset fields remained unavailable. Keep live
  outcomes separate from fixture results.
- The appropriate user guide explains invocation, exit behavior, and how
  to interpret unknown fields.

## Outcome

The [CLI guide](../cli.md#subscription-status) documents invocation, coverage,
and exit codes. Record flags are rejected before provider lookup.

### Offline verification

The [binary tests](../../cli/tests/subscription_status.rs) covered an observed
quota, a signed-out response, a missing executable, a timed-out probe, and
the all-missing report. Human output matched the JSON report's evidence.
Sentinel credentials, account identifiers, paths, and raw diagnostics were
absent from both outputs.

### Live verification

On 30 November 2026, the freshly built binary returned all four results
in both formats with exit 0 and complete coverage. The checks used the
installed CLIs and existing sessions.

| Provider version | Observed | Unknown or unsupported |
| --- | --- | --- |
| Codex 0.171.0-alpha.13.2 | ChatGPT sign-in, plan, one used-quota window and reset | Model catalog unsupported |
| Claude CLI 2.1.332 | Claude account sign-in and plan | Quota, reset, and model catalog unsupported |
| Cursor CLI 2026.11.22-e9042b2 | Account sign-in, plan, and 11 advertised model IDs | Quota and reset unsupported |
| Antigravity 1.5.20 | Four remaining-quota rows across two groups and two resets | Sign-in, plan, and two resets unknown. Model catalog unsupported |

The CLI used the read-only status surfaces. The Antigravity CLI handled
`/usage` directly. The two formats were separate live invocations, so
provider values can change between them.

The follow-up build also returned complete coverage in both formats on the
same installed versions. It used the verified Antigravity version gate and
enabled CLI slash handling for that invocation. Offline regressions cover
unverified-version skips, merging valid quota windows, private values in
version and scope fields, independent provider workers, and interleaved
RPC frames.

The catalog privacy and scope follow-up again returned complete coverage.
All 11 live Cursor catalog entries matched the public list. Synthetic cases
check masking of private aliases and option values in both formats and
preservation of Codex windows under digit-leading and uppercase opaque IDs.

[Parent plan](../plans/live-subscription-status-cli.md)
