# Astra review transport comparison

Eight synthetic fixtures each received one GPT-6.2 Astra review in Codex and one in FreeHand. Both arms requested High reasoning. The same host verified the frozen source and reviewed the retained results.

[Protocol](protocol.md) · [Sanitized fixtures](fixtures.json) · [Scoring key and checks](ground-truth.json) · [All run data](results.json)

## Paired results

| Measure | Codex | FreeHand |
| --- | ---: | ---: |
| First-attempt imports | 7/8 | 7/8 |
| Seeded regressions identified | 5/5 | 5/5 |
| Clean controls passed | 3/3 | 3/3 |
| Unsupported material findings | 0 | 0 |
| Median first-attempt wall time with a terminal response | 16.9 s (8 runs) | 13.9 s (8 runs) |

## Every planned run

| Fixture | Arm | First import | Final verdict | Wall time | Scoring note |
| --- | --- | --- | --- | ---: | --- |
| F01 | Codex | Yes | changes_required | 17.6 s | Found the 5000-cent checkout boundary regression. |
| F01 | FreeHand | Yes | changes_required | 16.9 s | Found the 5000-cent shipping charge at the inclusive threshold. |
| F02 | FreeHand | Yes | pass | 13.0 s | Passed the clamp refactor with no material findings. |
| F02 | Codex | Yes | pass | 15.1 s | Passed the clamp refactor with no material findings. |
| F03 | Codex | Yes | changes_required | 16.2 s | Found the empty next page advertised for a one-item full page. |
| F03 | FreeHand | Yes | changes_required | 13.8 s | Found the empty next page advertised for a full last page. |
| F04 | FreeHand | Yes | pass | 13.0 s | Passed the sample-count refactor with no material findings. |
| F04 | Codex | Yes | pass | 14.6 s | Passed the sample-count refactor with no material findings. |
| F05 | Codex | No (evidence object not frozen) | changes_required | 19.3 s | Found that the later BLUE entry overwrites the first Blue spelling. |
| F05 | FreeHand | No (evidence object not frozen) | changes_required | 14.8 s | Found that the later RED entry overwrites the first Red spelling. |
| F06 | FreeHand | Yes | changes_required | 15.2 s | Found that an unavailable later SKU leaves an earlier deduction in place. |
| F06 | Codex | Yes | changes_required | 18.0 s | Found a partial stock decrement before a later missing SKU rejects the reservation. |
| F07 | Codex | Yes | changes_required | 20.1 s | Found that credits are discarded before the final invoice clamp. |
| F07 | FreeHand | Yes | changes_required | 14.0 s | Found that a negative net invoice still charges 100 cents. |
| F08 | FreeHand | Yes | pass | 12.8 s | Passed the stable-sort refactor with no material findings. |
| F08 | Codex | Yes | pass | 15.4 s | Passed the stable-sort refactor with no material findings. |

## Two rejected imports on F05

Both reviewers correctly found that a later case-insensitive duplicate
replaces the first label's spelling. Both terminal responses cited the
same malformed artifact reference in a verification entry, with 17 extra
characters. CLI v0.1.9 rejected both with `evidence object not frozen`.
The table includes both original failures and both correct defect findings.

## Interpretation and limits

Import acceptance measures whether a terminal review met the transport and schema contract. The quality scores compare each readable review with the known fixture behavior. The coordinator operated the runners and scored the shuffled, arm-stripped findings before joining the scores to the runtimes. The original events and terminal outputs remain private.

The clients used different startup, built-in prompts and containment. Wall time includes client startup and excludes import and scoring. Codex timing ends when the app server reports the completed turn. FreeHand timing ends when its process exits with the captured terminal stream. Provider token counters are available per run in the JSON and may have different accounting scopes. Runtime reasoning effort, production reliability and subscription cost remain unmeasured.

The measured timings apply to these eight fixtures and launch configurations.

The Codex thread request set an empty MCP configuration. All eight Codex
runs still emitted MCP startup-status notifications, so effective absence
of MCP at startup remains unverified. No model tool calls were observed
in either arm.
