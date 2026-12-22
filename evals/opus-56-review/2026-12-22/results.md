# Finding the bug isn’t enough: Claude Opus 5.6 in code review

**22 December 2026 · Synthetic review study** · [Every run](runs.csv) ·
[Matched protocol](protocol.md) · [A–C fixture diffs](fixtures.json) · [Scoring key and replay](scoring.md)

Only the new A–C pairs have reconstruction files here. The earlier Pair,
Shelf and Dock inputs are not published; the historical cases are linked below.

In our first head-to-head test, both reviewers caught the same two bugs.
Only one review counted.

In a disposable copy of the Agents Collab profile wizard, we sorted reviewers
by model name. A person who picked Z first and A second would silently get A
as the first candidate. In the validator, we kept only the most recent name
when checking for duplicates. A team of `[A, B, A]` slipped through. All 73
selected tests passed on the original and on the broken code.

Claude Opus 5.5 and 5.6 both described those failures on the same change.
But 5.5 left out one field in its JSON reply:

```json
"prior_refs": []
```

That empty list means “I am not referring to any earlier finding.” The
schema requires an explicit answer even on the first round. The host kept
the original bytes and rejected the reply rather than filling in the blank.
The 5.6 response imported. Neither reviewer could move to the next round:
the shared record required both imports. This was one observation, not an
estimate of either model’s failure rate.

## A second test with separate records

We gave each model its own record for three new changes. An invalid initial
response would now stop only that model’s follow-up. Both reviewers saw the
same frozen source and instructions per stage, with different output paths.
We reversed launch order for each follow-up. The patches target the same
profile subsystem, not three independent codebases.

| Matched outcome | Opus 5.5 | Opus 5.6 |
| --- | ---: | ---: |
| Untouched replies imported | 6/6 | 6/6 |
| Seeded failures identified | 4/4 | 4/4 |
| Clean controls passed | 2/2 | 2/2 |
| Unsupported material findings | 0 | 0 |
| Follow-ups citing the earlier key | 2/3 | 3/3 |
| Median launch to exit | 25.1 s | 18.3 s |

The earlier rejection did **not** repeat. Each prompt was about 131 KB,
including 98,768–98,908 bytes of Python implementation and tests. Each model ran once
per stage. The times describe these runs only.

**Reviewers could read the existing tests.** We ran `test_bools_are_not_integers`
and `test_delegates_can_explicitly_choose_auto_and_inherit` against the initial
A and B candidates respectively. Both failed. The reviewers could see the
expected behavior in those tests, and A’s diff even removed a comment about
Booleans. These cases are weak evidence for unaided detection. We don’t know
which clues either model used.

- **A.** Both caught `true` passing as an integer and approved the repair
  for JSON inputs. Opus 5.5 also noted a real difference outside that domain:
  a direct Python caller could pass an `int` subclass. We reproduced it;
  serializing and loading the same value as JSON removed the difference.
- **B.** Both caught the swapped `auto` and `inherit` menu choices, then
  passed the refactor that put them back in order.
- **C.** Both caught a validator that prevented two recipes sharing one writer.
  Both then caught a different failure: `Writer` and `writer` had become the
  same name for duplicate checking. The final artifacts remain deliberately
  blocked. We gave both models a short description of the initial problem and
  the available key, not the full prior finding. The diff was against the
  original baseline, not the defective first stage. Opus 5.5 said it could
  not confidently map the issue to the key and returned `[]`. Opus 5.6
  inferred the link and cited it. **Empty and missing are different**:
  both follow-up responses imported.

## Where the other numbers come from

- **Two preliminary workflows, 5.6 only.** The shelf and dock exercises
  produced four first-attempt imports, including two follow-ups citing prior
  issues. Most of the larger dock packet consisted of generated examples,
  not code. [What was tested](scoring.md#earlier-runs-in-the-table)
- **Eight historical cases replayed on 5.6.** Eight imports, five seeded
  defects identified, three clean controls passed, no unsupported material
  findings. That matches [5.5 on December 11](../../opus-astra-review/2026-12-11/results.md).
  Median launch-to-exit time was 10.9 seconds versus 19.6 seconds historically.
  The client, backend and ID guidance changed, so this is not a speed test.
- **Shared record (Pair).** 5.5 ran first (29.3 seconds), then 5.6 (19.7).
  Each prompt was 133,520 bytes; 98,918 were Python and tests. The only
  prompt differences were assignment identifiers. We didn’t retry the
  rejected reply. Both follow-ups were unrun and are not quality misses.
  The planned follow-up fixed the two defects but overrode an explicit
  opt-out from default review. We verified that third failure offline.

Across these different exercises there were 26 live calls on December 22:
19 with 5.6 and seven with 5.5. Only the last 12 calls form the matched
three-case comparison. Do not compare pooled rates across unlike tasks.

The new [wizard tests](../../../tests/test_setup_profile.py) and
[validator test](../../../tests/test_validate_profile.py) fail against the
corresponding mutations and pass on the unchanged implementation. They were
not in the review packets. This is a coverage improvement, not a product fix.

## How to read the evidence

Each December 22 evaluation invocation used a fresh Claude Code 2.1.346
process on macOS
arm64 with High requested, no tools, the installed review contract and Agents
Collab CLI 0.1.12. The model identifiers were `claude-opus-5-5` and
`claude-opus-5-6`. Every 5.6 invocation emitted `unrecognized_model`, although
initialization, assistant messages and usage all named the requested model.
The client warning warrants another check after an upgrade. We cannot attest
runtime effort or infer subscription cost. No claim of filesystem isolation.

[The run table](runs.csv) includes each December 22 evaluation invocation,
not the separate editorial review, the historical December 11 calls or the two
blocked Pair follow-ups. `turns` counts CLI turns, `material` counts findings
marked material, `prior_refs` is the number of earlier keys or `missing`,
and `model_warning` flags the client’s `unrecognized_model` message. `bytes`
measures the complete prompt. Seconds cover launch to process exit, not import.
`found` means the response located the seeded failure, `clean` means a clean
control passed. `imported` concerns the untouched terminal response, not whether
the code was approved. The operator graded the new comparison with model and
import labels stripped before joining the results. This was not independent
grading. No reply was repaired or retried. Raw receipts remain private.

These were deliberately small, synthetic checks. They do not establish general
superiority, production reliability, or that the record layout caused any
change in model behavior. The practical lesson is to measure diagnosis and
handoff separately: a useful observation and a valid review are different
outcomes.
