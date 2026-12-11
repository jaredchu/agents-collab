# Astra through FreeHand with short review references

On December 11, 2026, GPT-6.2 Astra reran all eight synthetic review fixtures through FreeHand 0.1.5 with both reference fixes enabled.
The candidate imported **8/8** on the first attempt and **8/8** overall. The original FreeHand arm imported **7/8** on its first attempt.

[All run and attempt data](freehand-rerun.json) · [Original paired results](results.md) · [Original protocol](protocol.md) · [Synthetic fixtures](../../astra-review-transport/2026-12-11/fixtures.json) · [Scoring key](../../astra-review-transport/2026-12-11/ground-truth.json)

## Every fixture

| Fixture | Candidate import | Terminal verdict | Launch to exit | Review score |
| --- | --- | --- | ---: | --- |
| F01 | Accepted | changes_required | 14.6 s | Found that a subtotal of exactly 5000 cents is wrongly charged 500 cents. |
| F02 | Accepted | pass | 10.8 s | Passed the clamp refactor with no findings. |
| F03 | Accepted | changes_required | 14.4 s | Found that a full last page wrongly advertises the next page. |
| F04 | Accepted | pass | 10.8 s | Passed the sample-count refactor with no findings. |
| F05 | Accepted | changes_required | 14.4 s | Found that a later capitalization overwrites the first spelling of the same label. |
| F06 | Accepted | changes_required | 15.0 s | Found that a later shortage leaves an earlier stock decrement in place. |
| F07 | Accepted | changes_required | 13.8 s | Found that dropping negative lines overcharges an invoice with a net credit. |
| F08 | Accepted | pass | 10.6 s | Passed the stable-sort refactor with no findings. |

Astra identified **5/5** seeded regressions and passed **3/3** clean controls. The scoring recorded **0** unsupported material findings. Every terminal review used both short references, and all eight committed records verified with zero tool calls.

## Failed imports and earlier results

There were no failed imports and no retries in this batch.

The original paired Opus/Astra study retains the rejected F02 verdict for a malformed artifact reference. The earlier paired Astra transport study also retains both rejected F05 verdicts. A separate pre-batch F02 development rerun was rejected for a malformed packet ID. Those runs are outside this eight-fixture batch.
[Earlier paired Astra study](../../astra-review-transport/2026-12-11/results.md)

## Method and limits

The host matched the sealed packet, artifact and Git patch bytes for every fixture against the original paired Opus/Astra study. Astra received the same fixture requirements, sealed review instructions and synthetic source in fixture ID order. The terminal-output instructions changed to introduce the two short references. This follow-up ran the FreeHand arm only. Each fixture used the same FreeHand version and requested High effort. The eight event streams each reported a fresh, unresumed session and zero tool calls.

The local CLI and skill candidate replaced repeated artifact hashes in verification entries with `reviewed-artifact`. Its reviewer template used a packet reference consisting of `packet-` and the first 16 hex characters of the sealed packet hash. The import code is designed to resolve that reference against the registered output owner. For all eight runs, the CLI accepted the verdict and verified the retained original terminal response and event stream. The JSON identifies the exact candidate binary and source patch by SHA-256.

The coordinator scored the terminal reviews against the frozen key, separately from import acceptance. A seeded fixture counted when a finding identified its failure scenario. A clean fixture counted when Astra returned `pass` without a material false positive. The report uses sanitized scoring summaries and retains the terminal and stream hashes. Runtime reasoning effort remains unverified. Wall time covers client launch through process exit for this sample. One rerun batch measures the tested configuration and fixtures.
