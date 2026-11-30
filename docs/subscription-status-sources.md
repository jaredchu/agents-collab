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
| Cursor CLI 2026.11.22-e9042b2 | Observed in `agent status` text | Observed as `Subscription Tier` in `agent about` | Unknown from tested CLI surfaces. Vendor documents dashboard usage | Account model catalog observed via `agent models`. Invocation eligibility remains unknown |
| Antigravity CLI 1.5.20 | Direct sign-in field unknown. The quota request succeeded | Unknown from the tested report | Observed text rows with quota group, window, percent remaining, and timestamp. Some rows returned the Unix epoch | Group-level quota observed. Individual model entitlement remains unknown |

The commands use status or catalog surfaces. No model turn was requested.
The two Claude terminal attempts sent at most the documented built-in
`/usage` command. The checks did not independently reconcile any debit in
provider billing or quota counters. No sign-out, expired-session, or timeout
scenario was forced. Treat unobserved failure behavior as a fixture gap.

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

### Cursor CLI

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
[Cursor included usage and reset](https://cursor.com/docs/models-and-pricing#included-usage)

### Antigravity CLI

- `agy --print /usage` ran without a terminal. It exited 0 and returned
  four text rows on stdout with empty stderr. The vendor describes this
  slash command as handled by the CLI itself, outside the model stream.
- Observed labels include `Gemini Models`, `Claude and GPT models`,
  `Weekly Limit Remaining`, and `Five Hour Limit Remaining`. Each row had
  tab-separated group, window, percentage, and UTC timestamp fields.
  Two rows carried an epoch timestamp. The adapter keeps those resets
  unknown and preserves each percentage independently.
- The report lacks an explicit sign-in field, plan label, and per-model
  entitlement. The documented `agy models` catalog is a separate surface.
  Include fixtures for absent rows, malformed timestamps, the observed
  epoch case, and unavailable output. Signed-out behavior is unobserved.

[Antigravity quota report](https://antigravity.google/docs/cli/commands/usage) ·
[Antigravity headless CLI commands](https://antigravity.google/docs/cli/headless/#common-mistakes)

## Design handoff

Use structured output for Codex and Claude status and for Cursor
authentication and plan. Use version-scoped text parsers for the
Cursor catalog and Antigravity quota.
Preserve the source and evidence status for each field. Keep percentage used
and percentage remaining distinct and represent missing data per provider.
Treat Claude's terminal display and Cursor's dashboard as documented manual
surfaces. The current evidence supports a single read-only CLI with partial
results. The [shared contract ticket](tickets/subscription-status-core.md)
owns command and packaging choices.
