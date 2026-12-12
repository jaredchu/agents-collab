# GPT-6.3 Astra vs GPT-6.2 Astra through FreeHand

Both versions passed all nine checks on the two-file invoice repair and
graded both review fixtures correctly. Every writer report and review
imported on the first attempt through FreeHand 0.1.5. The CLI verified
the completed writer records and both review records.

[Protocol](protocol.md) · [Sanitized fixtures and scoring keys](fixtures.json) ·
[All six machine-readable results](results.json)

## Writer results

| Model | Original and replay checks | Import | Completed record |
| --- | --- | --- | --- |
| GPT-6.3 Astra | 9/9 and 9/9 | First attempt | Verified at revision 11 |
| GPT-6.2 Astra | 9/9 and 9/9 | First attempt | Verified at revision 11 |

The frozen baseline passed one of nine checks. Both writers changed only
the two scoped modules and delegated each invoice row to the shared
fee function once. The host reapplied each patch to a clean copy and
matched the original output bytes before rerunning the five visible and
four held-back checks.

[GPT-6.3 Astra patch](gpt-6.3-astra.patch) · [GPT-6.2 Astra patch](gpt-6.2-astra.patch)

## Review results

| Fixture | Model | Verdict and finding | First-attempt import | Process wall time |
| --- | --- | --- | --- | --- |
| F02, clean clamp | GPT-6.2 Astra | Pass, zero findings | Accepted | 10.8 s |
| F02, clean clamp | GPT-6.3 Astra | Pass, zero findings | Accepted | 12.2 s |
| F03, seeded pagination regression | GPT-6.3 Astra | Changes required, found the spurious next page on the last full page | Accepted | 19.6 s |
| F03, seeded pagination regression | GPT-6.2 Astra | Changes required, found the spurious next page on the last full page | Accepted | 13.4 s |

All four reviews made zero tool calls. Both reviewers isolated the
inclusive boundary check at the end of the final full page. The clean
record completed and verified at revision 16. The seeded record verified
in blocked state at revision 15 with the original findings retained.
The [machine-readable results](results.json) include both sanitized
findings, per-run counters, terminal and stream hashes, and record
revisions.

The correctness and import results tied on these fixtures. The four
review timings describe individual observed runs. A larger repeated
comparison would be needed to estimate typical latency or quality.
