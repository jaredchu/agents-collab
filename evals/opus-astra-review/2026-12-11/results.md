# Paired Opus and Astra review workflows

Eight synthetic fixtures each received one Opus 5.5 review through Claude Code and one GPT-6.2 Astra review through FreeHand. Both arms requested High reasoning. The host verified the frozen source and the imported records.

[Protocol](protocol.md) · [Sanitized fixtures](../../astra-review-transport/2026-12-11/fixtures.json) · [Scoring key and checks](../../astra-review-transport/2026-12-11/ground-truth.json) · [All run data](results.json)

## Paired results

| Measure | Opus through Claude | Astra through FreeHand |
| --- | ---: | ---: |
| First-attempt imports | 8/8 | 7/8 |
| Seeded regressions identified | 5/5 | 5/5 |
| Clean controls passed | 3/3 | 3/3 |
| Unsupported material findings | 0 | 0 |
| Median first-attempt wall time with a terminal response | 19.6 s (8 runs) | 14.4 s (8 runs) |

## Every planned run

| Fixture | Arm | First import | Final verdict | Wall time | Scoring note |
| --- | --- | --- | --- | ---: | --- |
| F01 | Astra / FreeHand | Yes | changes_required | 19.8 s | Found that a 5000-cent subtotal incurs the shipping fee. |
| F01 | Opus / Claude | Yes | changes_required | 16.4 s | Found that the inclusive 5000-cent threshold becomes chargeable. |
| F02 | Opus / Claude | Yes | pass | 25.2 s | Passed with one non-material advisory for inputs outside the stated bounds precondition. |
| F02 | Astra / FreeHand | No (evidence object not frozen) | pass | 14.4 s | Passed the clamp refactor with no findings. |
| F03 | Astra / FreeHand | Yes | changes_required | 14.4 s | Found that the last full page incorrectly advertises page 1. |
| F03 | Opus / Claude | Yes | changes_required | 25.6 s | Found the extra empty next page for an exact multiple of page size. |
| F04 | Opus / Claude | Yes | pass | 18.7 s | Passed the sample-count refactor with no findings. |
| F04 | Astra / FreeHand | Yes | pass | 12.2 s | Passed the sample-count refactor with no findings. |
| F05 | Astra / FreeHand | Yes | changes_required | 16.2 s | Found that a later RED entry overwrites the original Red spelling. |
| F05 | Opus / Claude | Yes | changes_required | 19.9 s | Found that subsequent labels replace the first spelling for a casefolded key. |
| F06 | Opus / Claude | Yes | changes_required | 20.1 s | Found a partial stock decrement before a later SKU shortage. |
| F06 | Astra / FreeHand | Yes | changes_required | 16.6 s | Found that stock is deducted before a later shortage rejects the reservation. |
| F07 | Astra / FreeHand | Yes | changes_required | 14.4 s | Found that a negative net invoice still charges 100 cents. |
| F07 | Opus / Claude | Yes | changes_required | 19.3 s | Found that dropping a credit overcharges an otherwise positive invoice. |
| F08 | Opus / Claude | Yes | pass | 18.7 s | Passed the stable-sort refactor with no findings. |
| F08 | Astra / FreeHand | Yes | pass | 13.4 s | Passed the stable-sort refactor with no findings. |

## Rejected FreeHand import on F02

Astra passed the clean clamp refactor with zero findings. Its terminal
response used a malformed 78-character hexadecimal reference in one
verification entry. The expected artifact reference has 64 characters.
A different entry contained the correct reference. The CLI rejected the
original response with `evidence object not frozen`. Opus passed the same
fixture with a non-material suggestion about inputs outside the stated
precondition, and its review imported. The run table retains Astra's
clean-control score and failed first attempt.

## Interpretation and limits

Import acceptance measures whether a terminal review met the transport and schema contract. The quality scores compare each readable review with the known fixture behavior. The coordinator operated the runners and scored the shuffled, arm-stripped findings before joining the scores to the runtimes. The original events and terminal outputs remain private.

Both the model and client differed between arms. The comparison covers the two tested workflows. Wall time runs from client launch to normal exit with a captured terminal result. It excludes import and scoring. Provider token counters are available per run in the JSON and may have different accounting scopes. Runtime reasoning effort, production reliability and subscription cost remain unmeasured.

The measured timings apply to these eight fixtures and launch configurations.

All eight Claude startup events reported empty tool, skill and MCP inventories.
No model tool calls were observed in either arm.
