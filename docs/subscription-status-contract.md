# Subscription status CLI contract

Run `agents-collab subscription status [--json [--schema-version 1|2]]` from the current source build.
The command uses the read-only [status surfaces](subscription-status-sources.md)
and keeps task records, profiles, interactive login, and model dispatch outside
its path. Both display modes use one typed report.

## Envelope and providers

JSON success is `{"schema_version":2,"ok":true,"data":{"coverage":"complete","providers":[...]}}`
by default. Version 1 uses the same envelope with
`schema_version:1`.
Exit 0 means the report was produced, including runs with no available
providers. Report-production failures exit 1 with the existing
`schema_version`, `ok:false`, and `error` envelope and a sanitized
`subscription_report_failed` kind. Argument errors retain Clap's exit 2
behavior. The status command accepts no record or mutation flags.

Both contracts contain exactly four provider results. The dashboard, human
status, and default JSON use the version 2 provider set.

| Version | JSON flag | Provider IDs in order |
| --- | --- | --- |
| 1 | `--json --schema-version 1` | `codex`, `claude`, `cursor`, `antigravity` |
| 2 | `--json` or `--json --schema-version 2` | `codex`, `claude`, `grok_build`, `antigravity` |

Each result has `provider`, `outcome`, `probes`, and the evidence fields
`executable`, `version`, `authentication`, `plan`, `catalog`, and `quota`.

### Evidence fields

| State | JSON members in addition to `state` | Meaning |
| --- | --- | --- |
| `observed` | `value`, `source` | A validated provider response or local executable lookup supplied a value. False, zero, and validated empty arrays are values. |
| `unknown` | `reason`, optional `source` | `not_reported` covers omitted, ambiguous, or documentation-only values. `invalid_reset` covers an invalid reset in an otherwise usable quota row. `not_applicable` records a deliberate skip and requires the skipped probe's source ID. |
| `unsupported` | `reason:"no_unattended_surface"` | The adapter has no supported unattended source for this field. |
| `unavailable` | `reason`, `source` | A selected probe failed. Use its failure reason, or `prerequisite_failed` if an earlier failure prevented it. |

Use named source IDs. `local.executable_lookup` supplies observed
`executable` booleans. For Cursor and Grok Build, a resolved executable that
fails the required identity check instead reports `executable` as
`unavailable` with source `cursor.version` or `grok.version`.
`version` is a validated provider version token of at most 128 bytes.
Claude and Antigravity accept three numeric components. Grok Build extracts
three numeric components from its version banner. Codex also accepts
known alpha, beta, and release-candidate suffixes. Cursor accepts its dated
build format. A successful version command with no recognized token records
`invalid_response`.
`authentication` is
`{"status":"signed_in"|"signed_out"|"not_required","mode":...}` when observed.
Omit `mode` if unknown. Supported modes are `chatgpt`, `claude_account`,
`cursor_account`, `api_key`, `oauth_token`, and `cloud`. Preserve a
verified signed-out response as an observed authentication state. A missing
account response alone is insufficient to report signed-out.

`plan` is a recognized provider tier label. `catalog` records distinct
advertised entries. Cursor retains recognized public model IDs with known
public option values. It represents other entries as report-local
`unrecognized_model_N` placeholders. Keep at most 128 entries, prioritizing
known IDs, then sort the result. An unrecognized plan label stays unknown.

| Provider | Probe source IDs and field mapping |
| --- | --- |
| Codex | `codex.version`, `codex.account` for authentication and plan, `codex.rate_limits` for quota. `codex.login_status` is an authentication fallback when the account probe fails. Catalog is unsupported in v1. |
| Claude | `claude.version`, `claude.auth_status` for authentication and plan. `claude.status_line` reports opt-in interactive quota snapshots and `claude.delegate_stream` reports account-bound snapshots from an explicit Claude refresh or a legacy delegation stream. Catalog is unsupported in v1. |
| Cursor (v1) | `cursor.version`, `cursor.status` for authentication, `cursor.about` for plan, `cursor.models` for catalog. Unattended quota is unsupported in v1. |
| Grok Build (v2) | `grok.version` and `grok.billing` for sign-in, recognized tier, and quota from the CLI's read-only ACP billing extension. Catalog is unsupported. |
| Antigravity | `agy.version`, `agy.usage` for both model groups by default. `--agy-gemini-only` filters to Gemini Models. The current report and dashboard use `agy.status_line` for direct sign-in and a recognized plan. Version 1 continues to report only quota. Catalog is unsupported. |

The Antigravity adapter requires a valid version token, `usage` listed in
`agy --help`, and `--json` listed in `agy usage --help`. A missing
prerequisite skips quota with `prerequisite_failed`. It runs
`agy usage --json` with stdin closed and accepts a successful built-in
usage response with zero model turns. A reported model turn or nonempty
conversation ID yields `unexpected_model_activity`. Watch suspends
Antigravity for the session after that failure or a failed `invalid_response`
from the quota command. It continues refreshing the other providers.

### Quota rows

A successful quota probe supplies an observed list when it reports rows.
An explicit empty list is observed. A missing list stays unknown with
`not_reported`.
Each row has `scope`, optional `window`, `percentage`, `reset_at`, and
`exhausted`. Scope is the provider's supported limit or quota group, normalized
to a stable ID. Use a supported window ID such as `primary`, `secondary`,
`five_hour`, or `weekly`. Scope plus window identifies a row.
Codex reconciles its legacy and indexed quota views per window. A validated
indexed window takes precedence, and an invalid indexed window leaves a
validated legacy window usable. Known public scopes retain their labels.
Codex uses nonempty opaque scope IDs for internal matching. Unrecognized
scopes get per-report ordinals without exposing their raw identifiers.

JSON `percentage` is `{"basis":"remaining","value":number}`. Providers that
report usage are converted to remaining as `100 - used`. Accept finite
values from 0 through 100. `reset_at` is evidence for an RFC 3339 UTC instant.
A missing timestamp is unknown. An epoch sentinel or unparseable timestamp is
unknown with `invalid_reset`, independently of the percentage. `exhausted`
is boolean evidence when the provider explicitly reports the limit state.
A rounded zero percentage alone leaves exhaustion unknown.

Grok Build converts `creditUsagePercent` to remaining. Its scope is
`grok_shared` for a confirmed shared pool, `grok_build` for a confirmed
non-unified Build balance, or `grok_subscription` if the CLI omits that
distinction. The row has a `weekly` or `monthly` window when the period is
recognized and a reset when its UTC timestamp is valid. The adapter uses
the included quota percentage, with no inference from extra credits,
session token counts, or legacy currency balances. If the percentage field
is omitted and the current weekly or monthly period has valid UTC boundaries
that contain the check time, the adapter reports 100% remaining. An explicit
null remains unknown, as does an omitted percentage without a valid active
period.

Claude snapshot rows require a matching eligible account. They have scope
`claude_subscription` and windows `five_hour` or `seven_day`, with
`observed_at_unix` giving the local capture time in epoch seconds. Delegation
snapshots report the latest observation for each window. One-shot reports
recheck expiry after all probes finish. The dashboard omits expired windows
as it redraws.

The Antigravity account probe runs after a usable quota response. It uses a
private terminal, a bounded lifetime, and per-run status-line settings. A
nonempty account field establishes sign-in. The probe keeps an allowlisted
plan label and discards account identifiers and terminal output. A missing
account field leaves authentication unknown or unavailable. The account probe
can fail while the quota observation remains usable.

Omit rows with invalid required data, including a missing or invalid
percentage. If valid siblings remain, retain them as an observed quota list
and record the quota probe as `partial` with reason `invalid_response`.
If the supplied list was nonempty and every row was invalid, record the probe
as `failed` and quota as `unavailable`, both with reason `invalid_response`.
A malformed list container fails the same way. Invalid reset and exhaustion
values leave those fields unknown without invalidating their rows.

## Probe outcomes and coverage

Each `probes` entry exposes only `surface`, `outcome` (`success`, `partial`,
`failed`, or `skipped`), optional `reason`, and optional integer `exit_code`.
The `partial` outcome applies to quota lists with both usable and invalid rows
and requires `invalid_response`.
A failed probe uses one of `executable_missing`, `spawn_failed`, `timeout`,
`output_limit`, `exit_nonzero`, `protocol_error`, or `invalid_response`.
Skipped probes use `fallback_not_needed`, `not_applicable`, or
`prerequisite_failed`. An adapter may recognize a documented signed-out reply
as a successful status observation even when that command exits nonzero.

Coverage counts status surfaces, excluding version checks. An intentionally
inapplicable status probe is skipped. A required status probe prevented by a
failed prerequisite counts as failed for coverage. Codex's login fallback can
supply partial evidence when the structured account probe fails. For Codex,
skip rate limits as inapplicable when `codex.account` succeeds and confirms
sign-out or non-ChatGPT access. For Cursor, skip account tier and catalog
checks after confirmed sign-out. For these skips, return
`{"state":"unknown","reason":"not_applicable","source":"<skipped surface>"}`
for Codex quota or for Cursor plan and catalog respectively. Codex plan
comes from the account probe and follows the ordinary field rules.
Cursor requires a recognized version from the resolved executable before
running status, plan, or catalog probes. A failed version check leaves Cursor
unavailable. After identity verification, independent read-only checks remain
eligible after a status probe fails.

Grok Build checks the canonical `grok` executable before it starts the
bounded stdio probe. A matching authentication-required reply supplies
signed-out evidence with inapplicable plan and quota. If the child fails
during shutdown after that reply, the probe is partial and reports the failure
while the dashboard clears the prior plan and quota. Other RPC failures
leave the fields unavailable. A signed-in response with an omitted percentage
leaves quota unknown. An invalid percentage leaves quota unavailable and
the probe partial while sign-in and validated plan remain usable.

- Provider `complete`: at least one status surface succeeded and all
  applicable primary status probes succeeded.
- Provider `partial`: a status surface supplied usable results (`success`
  or `partial`) and an applicable primary probe was partial, failed, or
  was prevented by a failed prerequisite.
- Provider `unavailable`: zero usable status probes. Executable and version
  observations can still be present.
- Report `complete` when all four providers are complete, `unavailable` when
  all are unavailable, and `partial` otherwise. Field omissions and deliberate
  v1 exclusions do not change a successful probe into a failure.

[Version 1 synthetic full report examples](subscription-status-examples.json) cover
successful and mixed runs, missing executables, deliberate skips, and
malformed quota rows. The signed-out Codex and Cursor results remain complete.
The malformed quota example retains Antigravity's usable rows and marks
Codex quota unavailable because every supplied row was invalid.
The Codex login fallback example retains confirmed sign-out while quota
remains unavailable after initialization fails.

## Runner limits and adapter interface

Adapters use injectable executable lookup, one-shot commands, and a bounded
interactive stdio JSON-RPC session. Offline tests supply lookup results
without consulting host `PATH`. A missing executable emits a single failed
`local.executable_lookup` entry with `executable_missing`, observes
`executable: false`, and runs no child or fallback. Every supported field
that depends on that executable is unavailable with reason
`executable_missing` and source `local.executable_lookup`. Fields with no
selected surface remain unsupported. A successful lookup supplies the executable
field without a separate lookup entry. Cursor and Grok Build still require a
successful version check before reporting that the provider executable is available.

One-shot probes use fixed argument arrays and null stdin. On normal exit,
the runner returns bounded stdout, stderr, and the exit code to the adapter,
including on nonzero exit. The adapter can recognize a documented signed-out
reply. Other nonzero exits contribute only allowlisted diagnostics to the report.

The JSON-RPC session lets the adapter send requests and inspect replies within
one child and one deadline. Codex initializes, sends `initialized`, reads the
account, and conditionally reads rate limits using [the discovered protocol](subscription-status-sources.md#codex).
Match responses by unique outstanding request IDs and ignore request and
notification frames. Skip frames whose start was buffered by the runner
before the complete request was written. Grok Build uses the same runner for
ACP initialization and one billing request, then closes stdin and reaps the
child. Both its version and billing probes run outside the caller's project
with updates, telemetry, and workflows disabled. They keep the CLI's configured
home and sign-in and filter process overrides for API keys and alternate
endpoints. The legacy Cursor identity probe uses the same startup settings
because `agent` can resolve to Grok Build. The billing probe uses `--no-leader`.
On Codex initialization
failure, record the root failure reason against `codex.account`, skip
`codex.rate_limits` with `prerequisite_failed`, and leave the login fallback
eligible within the provider budget. Apply the same dependent skip when the
session cannot reach a valid account result. A successful login fallback
can supply observed authentication with source `codex.login_status`.
Plan remains unavailable with the reason and source from the failed account
probe. Even when the fallback confirms sign-out or non-ChatGPT access,
`codex.rate_limits` stays skipped and quota stays unavailable, both with
reason `prerequisite_failed`. Quota's source is `codex.rate_limits`, and
provider coverage is partial when the fallback succeeds. Validated replies
received before a later failure may survive as independent method results.
Child operations allocate no terminal.

| Limit | Initial default |
| --- | --- |
| One-shot child | 10 seconds |
| JSON-RPC child, including initialization and requested replies | 20 seconds |
| Elapsed provider budget used to limit child processing and later launches | 30 seconds |
| Retained output per child, checked while draining both streams | 256 KiB stdout and 64 KiB stderr |
| Cleanup after a terminal failure | 1 second per child, within the provider deadline where possible |

Run up to four providers independently, with at most one live child per
provider and fixed report order. Clamp each child deadline to the earlier of
its own limit and the provider deadline. If the provider budget has expired,
record an otherwise eligible unlaunched probe as failed with `timeout`.
Executable lookup and OS process creation are synchronous. Those operations
can delay a worker beyond its budget. The deadline limits pipe I/O, child
waiting, and later launches, and the report waits for each worker.
Count bytes per stream as output arrives. On timeout, overflow, or
another early stop, terminate the child process group on the supported Unix
host, close the pipes, and reap the child. On success, close the pipes and reap
within the same bounds. Cleanup stays bounded even when a descendant holds a
pipe open. Successful sibling probes always survive.

Diagnostics use the closed `probes` shape. Both formats emit only validated
status fields and bounded known labels. Keep credentials, email addresses,
account and organization identifiers, local paths, raw stdout, raw stderr, and
free-form provider error strings out of output.

Offline acceptance covers signed-out and missing providers, explicit
exhaustion, zero percentages, malformed quota rows and resets, initialization
failure followed by a conclusive login fallback, out-of-order and unmatched
RPC replies, nonzero signed-out replies,
expired launch budgets, overflow, timeouts and reaping, and secret sentinels
in both display modes.
