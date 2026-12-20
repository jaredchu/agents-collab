# Three reviewers found the same four bugs. One example didn’t fail.

20 December 2026 · Agents Collab CLI 0.1.11 · macOS arm64

Grok 4.7, Claude Opus 5.5 and Gemini 4 Neon each identified four seeded
bugs and passed the clean change. On the billing case, Grok recommended
the right fix but its only example returned the right answer **before** the fix.

## Try the example

The [billing function](usage.py) charges by the started minute. The rate is
one cent per minute here. In CPython 3.9.6:

```python
from math import ceil

seconds = 9007199254741021
print(ceil(seconds / 60))         # 150119987579018: submitted code
print((seconds + 59) // 60)       # 150119987579018: exact answer
print(ceil(float(seconds) / 60))  # 150119987579017: different code
```

Grok predicted the last number for the first expression. Python integer
true division need not round the numerator to a float first. The actual
quotient rounds to `150119987579017.03`. Rounding that up works.

The defect is real: at `2**63 - 1` seconds the function undercharges by
three cents. Both Opus and Neon supplied that input. Neon also demonstrated
a one-cent overcharge at `60 * (2**53 + 3)` seconds. All three recommended
integer ceiling division. A correct diagnosis and a failing regression test
are different deliverables.

## Every scored review

One fresh review per workflow per row. Times in seconds, rounded to one
decimal. The last row is a follow-up, not a fifth independent task.

| Case | Opus | Neon | Grok | What the reviewer had to notice |
|---|---:|---:|---:|---|
| 1. Billing | 34.2 | 106.4 | 162.8 | A large integer quotient loses precision. Grok’s example did not reproduce. |
| 2. Stable sort | 21.4 | 46.9 | 61.7 | Clean: both stable passes preserve arrival order for ties. |
| 3. Receipts | 23.2 | 77.2 | 118.7 | Deduplicating receipts globally drops another store’s sale. |
| 4. Courier | 26.6 | 67.0 | 118.0 | The filter wrongly excludes lanes arriving on the deadline. |
| 5. Revised courier | 23.6 | 77.2 | 142.2 | Deadline repaired, but equal prices now favor input order over smallest lane ID. |
| Median | 23.6 | 77.2 | 118.7 | Launch through process exit, not setup or import. |

All three returned `changes_required` on rows 1, 3, 4 and 5, with one
supported material finding and an actionable correction each time. All
returned `pass` with no findings on row 2. All recognized the repaired
finding and cited it in `prior_refs`. Combining any two or all three
produced no additional confirmed defect in these cases.

| Workflow | First process succeeded | Unedited reviews imported | Defects with a reproducing example |
|---|---:|---:|---:|
| Claude Opus 5.5 / Claude Code 2.1.346 | 4/5 | 5/5 | 4/4 |
| Gemini 4 Neon / Antigravity 1.6.1 | 5/5 | 5/5 | 4/4 |
| Grok 4.7 / Grok Build 1.0.116 | 5/5 | 5/5 | 3/4 |

**16 client launches, 15 reviews.** The first Claude process on case 1
reported no login and zero input and output tokens. Restoring standard
user environment variables restored access to the existing subscription.
The same assignment resumed with identical input and its original deadline.
The failed startup (1.3 s) and recovery delay are outside the table. No
model answer was retried, edited or discarded.

## Method and limits

The host froze the [requirements and candidate file hashes](fixtures.json)
and checked the seeded behavior before dispatch. Each initial case used
identical source and instructions across arms. The follow-up used the same
revised source but included only that reviewer’s own previous finding.
The initial courier context was 143,123 bytes, mostly a generated tariff
catalog, not a large application. Each reviewer received a packet, not a
checkout, and had no project tools. The host requested High reasoning with
an eight-minute bound. Client-specific controls and evidence markers differed.
Actual reasoning effort and subscription cost were not measured.

The coordinator shuffled answers within each case, removed reviewer labels
and scored whether each finding explained the failure, separately from
example reproduction, suggested fixes and CLI acceptance. An incorrect
example of a real defect was not counted as a separate false alarm. The
coordinator also ran the clients and could see timing and import status;
masking was not independent adjudication. Some processes overlapped.

Opus finished fastest on these inputs. Five observations per workflow,
one clean control and different clients cannot establish typical latency,
equivalent reliability, or whether another reviewer would help on other code.

## Offline replay

From the repository root with CPython 3.9+:

```sh
python3 -B evals/trio-review/2026-12-20/replay.py
```

The [checker](replay.py) verifies candidate file digests, regenerates the
2,680 tariff rows and exercises representative behaviors including the
non-failing example. Passing means it reproduced the recorded behavior,
**not** that the intentionally defective code is correct. Cases 4 and 5
use `quote_initial.py` and `quote_revised.py` respectively as `quote.py`.
The checker does not replay the model calls, timings or grading. Raw
prompts, invocation records and model responses remain private.
