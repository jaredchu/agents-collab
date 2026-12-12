# Protocol for comparing GPT-6.3 and GPT-6.2 Astra through FreeHand

This is the publication copy of the local protocol recorded before the
launches on 12 December 2026. The study used FreeHand 0.1.5 in the same
arm64 OrbStack image, the same authorized provider account, the
Agents Collab preview.13 skill, and CLI v0.1.10 for both arms. Each launch
used a fresh runtime. The configured automatic effort resolved to High
for the multi-file writer fixture and Medium for the single-file reviews.
Those levels describe the dispatched controls. Runtime effort was
unmeasured.

## Writer comparison

Each model received a fresh checkout with the same baseline, contract,
editable files, and five visible tests. The invoice module had to call the
shared rate helper exactly once per row with the original inputs. FreeHand
could edit the two source files inside the container. The visible tests
were mounted read-only, and the host kept four additional tests out of the
writer workspace. GPT-6.3 Astra ran first. Both arms used one planned
launch with a 180-second process cap.

The host checked the file scope and exact terminal report and event
stream. It ran all nine tests offline, reapplied each saved patch to a
separate clean baseline, and reran the same checks. Completion required
a verified writer receipt, a frozen final artifact, and a passing full
record check.

## Review comparison

Both models reviewed the exact original sealed candidates for the clean
clamp refactor (F02) and the seeded last-page regression (F03). These
fixtures were reused from the [earlier paired review study](../../opus-astra-review/2026-12-11/protocol.md).
Each model ran first on one case. Neither received the other model's
findings or any output from this study's writer runs. The review runtimes
received the frozen packet without a source mount. No tools were used.

The score checks whether the reviewer accepted the clean control or
identified the material seeded defect against the published fixture key.
Verdict quality and import acceptance were checked separately. The
retained experiment includes every attempt. The clean review record
could complete when both verdicts imported. The seeded review record
retains the defective candidate and its findings in blocked state.

## Interpretation

This comparison covers one writing task and two review cases per model.
The fixture selection and grading were visible to the host. The cases
also appeared in earlier trials. Review wall time includes FreeHand
startup, the model turn, and process exit. It excludes fixture
preparation, import, and scoring. Writer timing was not recorded in the
comparable result data. The raw event streams and private task records
remain private. Published hashes refer to the verified originals.

[Sanitized fixtures and scoring keys](fixtures.json) · [Results](results.md)
