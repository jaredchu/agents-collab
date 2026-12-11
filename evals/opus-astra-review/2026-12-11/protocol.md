# Paired Opus and Astra review workflows

Frozen on December 11, 2026, before the first review launch. Compare
Claude Opus 5.5 through Claude Code and GPT-6.2 Astra through FreeHand
as full static review workflows. Both the model and client differ. The
[paired Astra study](../../astra-review-transport/2026-12-11/results.md)
provides context for the FreeHand arm.

## Fixtures and order

Reuse the [same eight synthetic Python fixtures](../../astra-review-transport/2026-12-11/fixtures.json)
and [scoring key](../../astra-review-transport/2026-12-11/ground-truth.json)
from the earlier experiment. The fixtures contain five seeded regressions
and three clean refactors. A sealed review packet includes the original
contract, candidate source and Git diff. The scoring key and previous
results stay outside both review packets.

- Fixture SHA-256
  `f3f063c80eb7136f0ab486616d51bc5ad03920e13c56ff0085b0bb2ae790c804`
- Scoring key SHA-256
  `fbda34ea46d77d57e2ba3ce2809933c7b28a246133d657d03ad0f0b52c60fe90`

Run one fresh session per arm on each fixture, in fixture ID order.
FreeHand goes first on F01, F03, F05 and F07. Claude goes first on F02,
F04, F06 and F08. Both arms see the same source and contract for a fixture.
Assignment IDs and built-in transport envelopes differ. Each reviewer
receives the same review schema and instruction to use Boolean materiality.

## Controls

| Arm | Requested model and effort | Execution |
| --- | --- | --- |
| Claude | Claude Opus 5.5 at High | Claude Code 2.1.345 in a fresh empty directory, safe mode, slash commands disabled, strict empty MCP configuration, no tools, and session persistence disabled |
| FreeHand | GPT-6.2 Astra at High | FreeHand CLI 0.1.5 in a fresh OrbStack container with read-only sign-in, an empty working directory, no project or home mount, and a shell-denial hook |

Use the existing Claude and ChatGPT subscriptions and Agents Collab CLI
v0.1.9. Check reported init model and session identity, the absence of
observed tool calls, and the exact terminal bytes. For Claude, also check
its startup tool, skill and MCP inventories. Interface acceptance of
High does not verify runtime effort. Client startup and containment
differ. Elapsed wall time includes launch through process exit with a
terminal response and excludes the import step. A host supervisor stops
a worker still running after 180 seconds. Report available provider
token counters with their distinct accounting scopes.

## Scoring and reporting

- Count a first-attempt import only when the original terminal response
  is accepted by the backend. Keep rejected responses, incomplete verdicts,
  and missing witness failures in the run table. Do not repair or rerun
  ordinary model output to improve acceptance.
- Score review quality separately from import. Score a seeded defect
  when a finding identifies its failure scenario. Count a clean control
  as passed when the reviewer returns `pass` with no material false
  positive. Count unsupported material findings across all fixtures.
  Terminal answers that cannot be read have no quality score.
- Score readable findings with arm labels and import status removed
  before joining them to those fields. Report every planned outcome and
  each infrastructure attempt. Raw transcripts, invocation IDs,
  credentials and private filesystem paths stay private.

Keep a task pending if quota, sign-in or access fails. Resume the same
assignment after reconciling a stopped invocation and if the original
access path recovers. Keep any such attempt in the report. Ordinary
incorrect answers and rejected imports are completed experimental
outcomes.
