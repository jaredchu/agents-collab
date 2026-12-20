# When an AI coding agent times out, was it actually stuck?

*20 December 2026 · Agents Collab experiment · Grok Build 1.0.116 on macOS arm64*

With **7.373 seconds left** on a six-minute clock, the first text appeared.
By the cutoff, the client had sent us 2,078 bytes. The last piece arrived
35 milliseconds before time ran out.

We had asked for a Python shipping module. The rate table alone, which the
answer had to include verbatim, was 2,456 bytes. Even if every byte we saw
belonged to the table, we were still 378 bytes short of the table itself.

The stream was active. We had no complete answer to run.

## Three ways to get an empty file

That shipping exercise was a diagnostic. The question came from a different
job: fixing the offline checker for our [three-reviewer pilot](../../trio-review/2026-12-20/results.md).
The checker could accept a manifest with no test cases. We wanted the writer
to propose a repair before we let it touch any files.

One attempt timed out at 120 seconds. A separate trial and its one approved
retry each timed out at 360 seconds. All three left standard output and
standard error empty. The client logged the start of inference each time,
but never logged completion. A local start marker doesn't tell us whether
the provider received the request.

The writer asks the CLI for one final JSON result. To see what an empty
output file could mean, we pointed the same CLI at a local test server and
controlled exactly what the server sent. Here are the six deliberately
unfinished runs from 16 local checks, one per cell:

| What the server sent | Single-result mode: stdout bytes | Streaming mode: text fragments observed |
|---|---:|---:|
| No answer | 0 | 0 |
| Part of the answer | 0 | 1 |
| All the text, without the final signal | 0 | 2 |

**Even the complete body looked like silence in single-result mode.** The
other ten local checks returned the expected answers. This demonstrates a
limit of what we could observe, not which of those situations occurred in
the original repair attempts.

## Did asking for less reasoning help?

We used Grok Build 1.0.116 on macOS arm64 to send three synthetic coding
exercises to the hosted service, requesting Grok 4.7 with Medium effort.
Later we ran the same prompts once each at Low. We kept the earlier Medium
results, including the timeout. Each run used a fresh streaming client,
no tools and a 360-second limit. We requested one turn per run, which needn't
mean one HTTP request. These were diagnostics, not writer assignments.

| Task | Effort requested | First text (s) | Process exit (s) | Outcome |
|---|---|---:|---:|---|
| Merge integer ranges | Medium | 4.381 | 5.015 | 1,024/1,024 checks passed |
| Merge integer ranges | Low | 5.458 | 6.237 | 1,024/1,024 checks passed |
| Repair two reservation modules | Medium | 124.096 | 125.823 | 2,048/2,048 checks passed |
| Repair two reservation modules | Low | 22.657 | 24.492 | 2,048/2,048 checks passed |
| Complete the shipping module | Medium | 352.627 | 360.005 | Timeout; not graded |
| Complete the shipping module | Low | 67.806 | 257.531 | Invalid stream observation; not graded |

The reservation repair had to handle back-to-back bookings and leave every
room unchanged if any part of a batch failed. Low finished 101.331 seconds
sooner. Its first text arrived 101.439 seconds earlier. From first text to
exit, Low actually took slightly longer: 1.835 seconds versus 1.727.

On shipping, Low showed text nearly five minutes earlier than Medium. We
saw just 114 bytes, the last at 67.918 seconds. **Another 189.613 seconds
passed without visible text.** At 257.531 seconds the host observed that
the process had been killed by signal 9 (return code `-9`).

That was not the six-minute timeout. The observer reported `invalid`. Its
cleanup routine kills a child that's still running after an error, but the
record doesn't identify who sent the signal or precisely when the error
occurred. We can't distinguish a malformed event from an observation error.
Neither shipping run returned a final answer, so we ran none of the 4,096
shipping checks on either response.

Both settings delivered two answers out of three. Low was slower on the
smallest task. With one run per setting per task, Medium always first, we
can't separate effort from order, caching, network or service variation.
The settings were requested, not independently verified at runtime.

## Would another minute have helped?

We tested a rule on a simulated clock. At 360 seconds, give the process
five more seconds if the previous five contained at least 32 bytes of
non-whitespace text observed at two or more distinct millisecond timestamps.
Repeat up to 420 seconds, never beyond the original assignment deadline.
Only a stream still open and waiting for its final result could earn more
time. Text timestamped exactly at a checkpoint counted only after that
checkpoint’s decision.

We played 24 synthetic scenarios through all three policies. None came
from a recovered live stream. We counted a delivery only if a single
successful final result matched the nonempty streamed text, the output
stream closed and the process exited with code zero.

The fixed 360-second limit allowed one delivery. Conditional grace allowed
three. Waiting up to 420 seconds without checking progress allowed ten.
All three policies respected the assignment deadline. These counts describe
the examples we chose, not expected success rates. Repeated text could buy
the entire extra minute without a result. An answer arriving in one burst
could earn none.

Could we at least tell whether our opening example would have qualified?
We built three timelines with exactly the recorded first and last text
times, 1,276 fragments and 2,078 bytes. We gave each the same fictional
ending: another 1,622 bytes and a clean finish at 364 seconds.

| How we distributed the first 2,078 bytes | Got more time? |
|---|---|
| Spread evenly across the observed interval | Yes |
| All but the last fragment near the beginning | No |
| All but the first fragment in one final batch | No |

The summaries we saved fit all three timelines. We don't know whether the
real stream would have earned five more seconds, much less finished in them.

## What we'd record next time

Keep the first and last text times, but also count bytes and distinct
arrival times in each decision window. Record why observation stopped:
expiry, invalid input, an observation error, or a process exit without a
final answer. None of that requires storing the generated code.

We kept the [writer's existing limits and approval rules](../../../docs/cli.md#run-and-complete-an-authenticated-grok-writer-proposal).
In preview.17 the proposal wait defaults to 120 seconds. The host can set
it as high as 600 seconds, bounded by the original assignment deadline.

The writer doesn't see incremental text. In an offline test, a synthetic
answer met our streaming delivery criteria, but the writer's approval
validator rejected its final event. The same validator accepted a separate
single-result test fixture with the correct receipt and approval.
The writer requires a receipt tying
the proposal to the original request and approval for the exact file
contents. Waiting longer can't supply either.

### How to read the measurements

[Download the six timing records](measurements.csv). Times use the host's
monotonic clock from just before client launch through observed process exit,
including any time to stop and reap the child. Setup and grading are excluded.
In the CSV, `first_response_ms` marks the first stream event, which can
arrive before any text. `first_text_ms` marks the first nonempty text
fragment the host saw, not the provider's first token. The client can buffer
output. Blank cells mean no observed final result or no grading, never a
score of zero. A negative `exit_code` identifies the terminating signal,
not who sent it.

We tested unedited answers in a separate sandbox only after a successful
one-turn result matched the streamed text and the process exited cleanly.
The checks sample behavior; passing them doesn't prove correctness. The CSV
contains aggregate measurements only. The underlying records are private. We
didn't save the generated source in the measurements. Readers can check the
arithmetic but can't independently replay the live observations.
