# Live subscription status sources

Discovery used the installed macOS CLIs, existing sessions, and no API-key or
cloud credential overrides. The results below describe the tested versions
and sanitized response shapes. The active subscription or balance can change
after an observation.

## Capability matrix

| CLI | Sign-in | Plan label | Usage, quota, and reset | Model-specific evidence |
| --- | --- | --- | --- | --- |
| Codex 0.171.0-alpha.13.2 | Observed via `account.type` and `codex login status` | Observed via `account.planType` | Observed structured rate-limit window, percentage used, and reset timestamp | Unknown in these checks |
| Claude CLI 2.1.332 | Observed via `loggedIn` and `authMethod` | Observed via `subscriptionType` | Interactive scope documented. No quota data observed through the tested status command or terminal check | Unknown in these checks |
| Grok Build 1.0.96 | Observed through authenticated ACP billing and a signed-out fixture | Observed in `subscription_tier` | Observed included percentage used, shared-pool status, weekly period, and UTC reset | Outside the billing response |
| Cursor CLI 2026.11.22-e9042b2 (historical v1) | Observed in `agent status` text | Observed as `Subscription Tier` in `agent about` | Unknown from tested CLI surfaces. Vendor documents dashboard usage | Account model catalog observed via `agent models`. Invocation eligibility remains unknown |
| Antigravity CLI 1.5.20 and 1.5.21 | Direct sign-in field unknown. The quota request succeeded | Unknown from the tested report | Observed text rows with quota group, window, percent remaining, and timestamp. Some rows returned the Unix epoch | Group-level quota observed. Individual model entitlement remains unknown |

The commands use status or catalog surfaces. No model turn was requested.
The two Claude terminal attempts sent at most the documented built-in
`/usage` command. The checks did not independently reconcile any debit in
provider billing or quota counters. See each provider below for the tested
sign-out and failure scenarios.

## Reproducible checks and parser handoff

### Codex

- `codex login status` ran without a terminal. It exited 0 and reported the
  authentication mode on stderr, with empty stdout. Use this as a diagnostic
  fallback for the structured account method.
- `codex app-server --listen stdio://` accepted the sequence below. Replies
  arrived on stdout as newline-delimited JSON with request IDs. The process
  exited 0 after stdin closed. Parse replies by ID and allow interleaved
  notifications.

```jsonl
{"id":1,"method":"initialize","params":{"clientInfo":{"name":"agents_collab_status_discovery","version":"0.1"}}}
{"method":"initialized"}
{"id":2,"method":"account/read","params":{"refreshToken":false}}
{"id":3,"method":"account/rateLimits/read"}
```

Send `initialized` after the initialization reply. Select only `account.type`
and `account.planType` for the account summary. The sample rate-limit response
included `rateLimits` and `rateLimitsByLimitId`. A primary window carried
integer `usedPercent`, `windowDurationMins`, and `resetsAt`. A secondary
window was null. Keep windows scoped to the reported limit and treat a null
or absent field as a missing value. Guard fixtures against a null account,
different credential modes, absent limits, and a JSON-RPC error. The
signed-out or alternate-credential behaviors were not exercised locally.

[Codex App Server account API](https://learn.chatgpt.com/docs/app-server#auth-endpoints)

### Claude CLI

- `claude auth status --json` ran without a terminal and returned JSON on
  stdout with exit 0 and empty stderr. Observed fields include `loggedIn`,
  `authMethod`, `apiProvider`, `subscriptionType`, `planTier`, and
  `loginExpiresAt`. Use `subscriptionType` as the observed plan label.
  Treat `planTier` as an optional field pending a separate contract check.
  `loginExpiresAt` describes login expiry.
- Claude documents exit 1 for signed-out status. This case was not forced.
  Fixtures should cover signed-out, a missing plan, and non-subscription
  auth modes without retaining account details from the status output.
- Claude documents `/usage` as a terminal screen with subscription usage
  bars and possibly last-known data after a fetch failure. A fresh
  `claude --safe-mode` attempt in an empty directory closed without a
  validated prompt. A second attempt in the existing project displayed
  a prompt. The host sent the literal `/usage` command and captured no
  usage screen. Both processes exited 0.
  Treat subscription quota and reset as unknown for unattended use.

[Claude CLI reference](https://code.claude.com/docs/en/cli-reference#cli-commands) ·
[Claude subscription usage screen](https://code.claude.com/docs/en/costs#using-the-usage-command)

#### Explicit Claude refresh

On 3 December 2026, Claude Code 2.1.335 resolved the Haiku alias to
Claude Haiku 5.5. In a fresh probe, the CLI reported one turn and an empty
tool list. Its stream supplied the shared five-hour and seven-day windows.
The source CLI then saved both windows to an isolated owner-private snapshot
after rechecking the same signed-in account. A separate status invocation
read both windows and their exact reset timestamps from that snapshot.
The low-effort source build saved both windows again with an inherited
`CLAUDE_CODE_EFFORT_LEVEL=max`. The provider fixture verified that both the
child environment and the command arguments request low effort. Scheduled
refresh was exercised with synthetic provider output for overlapping watchers,
restart cooldown, cancellation, and the usage-credit pause. A mixed-version
probe confirmed the older installed adapter declined the capture plan when
paired with the new engine.
[Refresh command](cli.md#refresh-claude-quota-on-demand)

### Grok Build

- The installed `grok usage --json` advertised plan reporting but exited 1
  and directed both the existing sign-in and an empty home to interactive
  `/usage`. A process-local background-service trial still returned the
  manual hint. The dashboard uses the CLI's ACP billing extension.
- `grok agent --no-leader stdio` accepted ACP v1 `initialize`
  and the `_x.ai/billing` request. No session was opened and no prompt was
  sent. A signed-in account returned a recognized tier, included percentage
  used, the shared-pool flag, a weekly period, and its reset. An isolated
  signed-out home returned the extension's specific authentication error.
  The child exited after stdin was closed in both cases.
- Only validated tier and included quota evidence enter the report. Purchased
  credits, account metadata and billing history stay outside the output.
  The shared pool is account-wide when the provider identifies it as unified.

[Grok Build ACP](https://docs.x.ai/build/cli/headless-scripting#acp) ·
[Provider billing extension source](https://github.com/xai-org/grok-build/blob/2bdd1d6a6369de0e8c68132ea4539e9abd9e14a8/crates/codegen/xai-grok-shell/src/extensions/billing.rs) ·
[Grok usage and limits](https://docs.x.ai/grok/faq#usage--limits)

#### Omitted Grok usage percentage

On 7 December 2026, Grok Build 1.0.104 returned an active weekly period
without `creditUsagePercent` while its `/usage` screen showed 0% used. One
Grok turn completed, and the percentage remained absent in the checks through
45 seconds after the turn. The source CLI uses zero for an omitted percentage
when a successful billing response contains a recognized, active period with
valid start and end timestamps. It reports the period's reset alongside the
remaining percentage. A synthetic response verified the fallback in status
and watch on the installed build. A later live status check on 1.0.104
verified that the build used the explicit percentage when Grok supplied one.
Recheck a zero-usage account on supported Grok builds and retire the fallback
when those responses supply the percentage explicitly.

### Cursor CLI

Historical observations only. Current subscription status no longer probes Cursor.

- `agent status`, `agent about`, and `agent models` ran without a terminal.
  All three exited 0 and wrote plain text to stdout with empty stderr.
- `status` reported a signed-in account. Match the sign-in status without
  retaining the identity. `about` supplied a `Subscription Tier` row.
  `models` supplied the account catalog. It verifies listed model names
  at observation time and leaves call readiness and quota separate.
- The tested surfaces yielded no quota balance or reset. Vendor docs locate
  those fields in supported editor or dashboard settings.
- During adapter implementation, the same CLI version accepted
  `status --format json` and `about --format json`. The adapter reads the
  status and authentication flag from the first, and the subscription tier
  from the second. The credential-free status probe returned
  `unauthenticated` with exit 0. The model command still uses text with an
  `Available models` header and ID-first rows. Fixtures cover missing
  entitlement, sign-out, malformed output, and failed checks.

[Cursor CLI parameters](https://cursor.com/docs/cli/reference/parameters) ·
[Cursor usage by plan](https://cursor.com/help/models-and-usage/usage-limits#how-do-i-check-my-usage)

### Antigravity CLI

- `agy --print /usage` ran without a terminal. It exited 0 and returned
  four text rows on stdout with empty stderr. The vendor describes this
  slash command as handled by the CLI itself, outside the model stream.
- Observed labels include `Gemini Models`, `Claude and GPT models`,
  `Weekly Limit Remaining`, and `Five Hour Limit Remaining`. Each row had
  tab-separated group, window, percentage, and UTC timestamp fields.
  Two rows carried an epoch timestamp. The adapter reports both groups by
  default, supports `--agy-gemini-only`, and keeps invalid resets unknown.
- The report lacks an explicit sign-in field, plan label, and per-model
  entitlement. The documented `agy models` catalog is a separate surface.
  Include fixtures for absent rows, malformed timestamps, the observed
  epoch case, and unavailable output. Signed-out behavior is unobserved.
- On 1 December 2026, CLI 1.5.21 returned the same four tab-separated
  group and window rows with exit 0 and empty stderr when the invocation
  used `--disable-slash-commands=false --print /usage`.
- On 2 December 2026, the installed 1.5.22 listed a standalone `usage`
  subcommand. `agy usage --json` returned a successful CLI command response
  with zero model turns and four structured quota buckets. The adapter reads
  the bucket IDs, windows, remaining fractions, and reset timestamps. Both
  help commands wrote to stderr. The adapter checks for the standalone
  subcommand and its JSON flag, replacing the earlier version allowlist
  and headless prompt route. Older builds without that interface skip quota.
- The interactive status-line schema supplies a signed-in account field and
  an optional `plan_tier`. A separate local startup probe on 1.5.21 received
  both without a model turn. The adapter uses the account field for sign-in
  and retains only a recognized plan label.
- Each status check or watch refresh resolves `agy` once and uses that target
  for help, usage, account, and version probes as applicable. The version
  lookup runs last and can fail independently. An offline regression changes
  the symlink during the first help check and verifies that the replacement
  receives no later commands. Offline checks also verify that quota survives
  an invalid version response and that an unavailable version does not
  prevent the watch pause after unexpected model activity.
- Watch pauses the Antigravity probe after an unexpected model session or an
  unusable quota response. The process deadline bounds local execution.
  Detecting a model response can only prevent subsequent polls.
- The 1.5.22 live check returned both groups and both windows in one-shot
  JSON and displayed both groups in the dashboard. The one-shot status line
  also reported sign-in and a recognized plan.

[Antigravity quota report](https://antigravity.google/docs/cli/commands/usage) ·
[Antigravity status-line fields](https://antigravity.google/docs/cli/statusline#available-json-fields) ·
[Antigravity headless CLI commands](https://antigravity.google/docs/cli/headless/#common-mistakes)

## Quota integration follow-up

**Claude.** The documented status line receives five-hour and seven-day
quota windows after the first API response in an eligible Claude Code
session. The [opt-in capture](cli.md#claude-quota-snapshots) stores selected
window values in a local snapshot for the dashboard. Compare available
windows with `/usage` during a normal session. The dashboard shows snapshot
age and expires windows at reset. Repeated status-line redraws can reuse an
older measurement. A separate `/usage` terminal probe is experimental until it
can reliably distinguish a fresh screen, a last-known snapshot and a
rate-limited response on a supported CLI version.
[Status-line rate limits](https://code.claude.com/docs/en/statusline#rate-limit-usage) ·
[Claude usage fallback](https://code.claude.com/docs/en/costs#when-the-usage-request-fails) ·
[Published terminal approach](https://github.com/steipete/CodexBar/blob/main/docs/claude.md#cli-pty-fallback)

On 30 November 2026, an interactive Claude Code 2.1.332 session with
temporary settings produced five-hour and seven-day snapshots after a
normal model response. Each percentage agreed within one percentage point
with the corresponding `/usage` bar. A combined report read those
snapshots alongside live Codex and Antigravity quota. The same build
reported both Antigravity groups by default and only Gemini Models with
`--gemini-only`.

A separate normal Opus delegation on the same Claude Code version
returned both quota windows through `stream-json`. The experimental
collector saved an account-bound snapshot and forwarded the terminal
envelope byte-for-byte. The exact result imported via the existing
backend. The collector's unfinished-turn and mismatched-session guards
were checked with replay fixtures. [Opt-in delegation capture](cli.md#experimental-capture-from-a-claude-delegation)

On 3 December 2026, Claude Code 2.1.334 emitted both aggregate windows in the
same format. The existing collector preserved the terminal result and skipped
the quota write because it required 2.1.332. The updated collector validated
both windows, refreshed the configured account-bound snapshot from a live
stream, and displayed both windows in `subscription status` and
`subscription watch`.

A replay with the version removed from the initialization still captured
both windows and forwarded the terminal result byte-for-byte. The previous
CLI build could read the resulting snapshot. The account and session checks
also passed their offline regression tests.

An offline rejection fixture reproduced a stale near-limit quota reading
when Claude's rejected event lacked utilization. The updated collector
reports 0% remaining for the rejected shared window when the event supplies
a valid future reset. The other window retains its own reported quota.
On 3 December 2026, a blocked Claude Code 2.1.334 request emitted a
same-session rejection for `five_hour` with a reset. Top-level utilization
was absent, and the nested five-hour utilization was above 1.0. A live
capture through the updated collector displayed 0% in status and watch.
[Claude rate-limit event](https://code.claude.com/docs/en/agent-sdk/python#ratelimitinfo)

**Cursor.** Public CLI and API documentation reviewed for this follow-up
yielded no supported programmatic source for an individual's subscription
quota. Keep the quota manual through the editor or the dashboard for the
plan. The Admin API reports team usage under team credentials. A future
individual adapter needs a documented personal-access source that returns
the same quota pool, units and reset shown in the dashboard.
[Cursor CLI parameters](https://cursor.com/docs/cli/reference/parameters) ·
[Personal usage locations](https://cursor.com/help/models-and-usage/usage-limits#how-do-i-check-my-usage) ·
[Team Admin API](https://cursor.com/docs/account/teams/admin-api)

Subscription quota and local token or cost estimates measure different
things. In particular, the local attribution breakdown in Claude Code covers
the session history on that machine. A quota source needs provider-reported
values and a distinguishable observation time.
[Claude Code plan breakdown](https://code.claude.com/docs/en/costs#plan-usage-breakdown)

## Design handoff

Use structured output for Codex, Claude, and Grok Build status.
The former Cursor catalog has no equivalent in the version 2 provider set.
Antigravity quota requires structured output from the standalone `usage`
subcommand. The [status contract](subscription-status-contract.md) defines evidence states,
percentage normalization, and compatibility.
