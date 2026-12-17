# 01. Make finding identities reliable across review rounds

**Status** Implemented and verified in the shared checkout. Candidate `5f0bc46` passed the Codex-native Astra follow-up and the live Antigravity trial on December 12, 2026. FreeHand Astra and Antigravity Neon both passed the fixed review on December 13. The original R1-Team record verified as complete at revision 100 with its round limit of 3.

A follow-up returned `pass` and reused finding IDs from an accepted review. CLI 0.1.10 rejected the result twice. `check_new_findings` in [the record engine](../../cli/src/lib.rs) enforces task-wide uniqueness. This failure can affect any reviewer.

## December 13 R1-Team completion

GPT-6.3 Astra through FreeHand 0.1.5 and Gemini 4 Neon through wrapped
Antigravity 1.5.30 reviewed the same frozen patch and source excerpts for
`5f0bc46`. The host retained and imported both original terminal responses.
Both passed. The lead resolved the four material findings with the pinned
regression gate, the verified live trial and both passing reviews as evidence.

Two advisory findings remain for follow-up. Astra suggested an older-CLI
replay check for newer rejection history. Neon suggested checking that
cached finding materiality agrees with retained review evidence.

## December 12 live Antigravity trial and integration

Antigravity CLI 1.5.30 ran two fresh, single-turn reviews with Gemini 4 Neon, requested medium effort, and reported strict permissions. The first review found the planted eligibility boundary defect as `F1`. The lead repaired the fixture and checked the counts immediately below, at and above the boundary. The follow-up passed, cited `first/F1` in `prior_refs`, and returned no new findings. Both schema 2 responses imported unchanged. The qualified disposition, task completion and record replay verified at revision 22.

The single-turn checker extracted 2,838 and 2,577 UTF-8 terminal bytes from the two original stdout streams. Both decoded responses matched the inputs submitted for import byte for byte. The trial used the macOS discovery wrapper and established the observed interface controls. Runtime effort and other export routes were outside the trial.

After the trial, the lead applied the three-file integration patch. All 17 implementation, test and documentation paths in scope matched the pinned candidate. Formatting and all 20 focused Python tests passed from the shared checkout. The shared checkout holds the integrated changes without a commit. [Ticket 02](transport-02-antigravity-review.md) uses the two retained streams as a current-client baseline.

## December 12 Codex-native follow-up

Opus completed the previously approved repair after the original record’s round limit was raised from 2 to 3. Codex checked the candidate and opened a linked review record for the owner-requested native Astra route. Astra found that some readable legacy reviews could miss finding ID validation. Codex applied the shared ID checks across readable legacy transports while preserving the existing rules for evidence citations and older shapes.

Native Astra passed a fresh static follow-up with one advisory about regression coverage. CLI 0.1.10 rejected the first terminal response because the advisory reused a bare finding ID. Astra issued a corrected response on the same assignment. The import passed, the initial material finding was resolved, and the linked record verified as completed at revision 20.

The candidate passed 213 Rust tests, 385 Python tests, formatting, Clippy, the website build and internal links. The CLI 0.1.10 compatibility fixture passed for both record formats and preserved the accepted review through a later qualified disposition. Astra’s advisory remains open for focused cross-transport regression coverage.

## December 12 offline checkpoint

The pinned candidate passed 211 Rust tests, 385 Python tests, and the site build with internal-link checks. The Rust suite covered the focused regression for `astra-2-F1` and the genuine historical positional control. A separate compatibility fixture created valid records with CLI 0.1.10 and reopened them with the candidate. Both record formats preserved the accepted review and supported a later qualified disposition.

At that checkpoint, source inspection grouped `astra-3-F1` with `neon-3-F2` as a compatibility eligibility concern and kept `neon-3-F1` as a distinct schema-version concern. Both reviewers had requested changes and the record was blocked at revision 73. The owner had approved one further Opus repair and one R1-Team follow-up. The subsequent session recorded the approval and completed the Opus assignment.

## Previous round

Astra requested changes on `astra-2-F1`. Neon passed. Both reviews imported against the same frozen six-file patch and related source excerpts. The linked record verified as blocked at revision 54.

The lead reproduced a replay regression in [review_import](../../cli/src/freehand_review.rs) using an isolated, deliberately inconsistent record from before format 9. A new live import refuses this input. The issue arises when replay reconstructs an earlier acceptance without the identity agreement.

1. Use [the historical acceptance helper](../../cli/tests/finding_identity.rs) to represent a whole positional schema 1 review from assignment C that repeats the bare ID `A-F1` from assignment A. Update the retained result and cached review together.
2. With the eleven historical fields, `task check` rejects the duplicate. Append an empty array as a twelfth field for `prior_refs`. The revised build reports `verified`. The preceding build refused both fixtures.
3. Restrict historical normalization to shapes the earlier specification could actually read. Refuse the extra field before normalization can bypass duplicate checks. Test accepted and incomplete results, genuine historical rejections and valid eleven-field history.

## Schema 1 repair and focused review

Opus made new imports require named objects and preserved genuine historical positional records. The lead verified replay of a record created by CLI 0.1.10 and a rejected import followed by a successful corrected retry. Both checks failed on the preceding build.

The clean gate passed 210 Rust and 385 Python tests. The website and links, five prior records, a Grok preparation using the earlier skill and a fresh live Neon review and follow-up all passed. The new inconsistent-history probe is separate from the gate.

In the preceding round, both reviewers identified a positional schema 1 finding that imported as `valid_structure_only` and then failed replay with “cached findings differ from the findings of their accepted reviews”. The installed pre-ticket CLI accepted and replayed the same fixture.

## Additional repair and focused review

Opus fixed the three earlier blockers below. The new regression cases failed on the preceding candidate and passed on the revised one. The mixed-version case uses a stub. The original schema 2 fixture now rejects the malformed input, accepts a corrected retry and verifies.

The clean gate passed 208 Rust and 385 Python tests. The website build, four prior record checks, an earlier-skill Grok preparation fixture and a fresh live Neon review with a repair and qualified disposition passed. The separate schema 1 probe above ran after the gate.

Astra and Neon reviewed the complete six-file repair diff with related source excerpts. Neon passed with an advisory. Astra requested changes for the same issue. Both results imported. The linked record verified as blocked at revision 26. The original record remains blocked at revision 56.

## Earlier blockers addressed by Opus

1. Reject positional arrays for verification and finding entries before committing a schema 2 review. In an isolated copy, change a verification object to an array of its category, description and object values. Import returned `valid_structure_only`, then `task check` failed with “cached reviews differ from their committed imports”. Include this case in [the integration tests](../../cli/tests/finding_identity.rs) and verify a refused import leaves the record usable.
2. Apply the same parsing and reference checks during replay to every result known to have used the new contract. Test that an invalid schema 1 original containing `prior_refs` cannot replay as accepted under the new agreement. Preserve genuine legacy rejections.
3. Test a mixed-version pairing where `task show` succeeds and a later `task check` or mutation fails while reading `prior_refs`. Give specific upgrade guidance for that failure without mislabeling unrelated errors.

## Earlier evidence and remaining limits

- The baseline reproduced task-wide ID rejection. The first repaired snapshot passed the [pinned CLI gate](../cli.md#local-regression-gate) with 206 Rust and 384 Python tests. The website build and internal link checks passed. The separate failing consistency probe above ran after that gate.
- Antigravity CLI 1.5.29 identified a synthetic boundary defect as `F1`. The changed-artifact follow-up passed, cited `first/F1` in `prior_refs` and reported no new findings. Both terminal responses imported unchanged. Qualified resolution, completion and record verification succeeded.
- The new binary verified one previously blocked and one completed record with their original states. A synthetic Grok preparation using the previous skill passed retry and import with the revised skill.
- Both initial reviewers requested changes. After repair, Opus passed and Astra requested the three changes listed above. The collaboration record verified as blocked at revision 56. No release or installed configuration changed.
- Retained Grok preparations and [chunked Antigravity reviews](transport-03-antigravity-chunks.md) use the old contract and can still collide on bare IDs. Check mixed-contract recovery and whether typed legacy findings retain their original materiality in the cache. Keep these advisory issues distinct from the remaining schema 1 blocker.

## Required behavior

Keep each finding traceable to its original review. Preserve terminal bytes and historical replay. Give reviewers an explicit identity rule and distinguish a reference to an earlier finding from a newly reported finding.

Have the engine derive each new finding key from the immutable assignment ID and reviewer-local ID. Render disposition lookup as `assignment-id/local-id` with each component percent-encoded. Resolve prior references through a separate `prior_refs` field containing qualified keys from accepted earlier reviews of this task. Validate both structures at import and replay. Prompt prefixes alone cannot enforce identity.

Advertise a versioned identity capability in the skill and CLI. Require agreement before dispatch and import of the new contract. Mixed versions lacking support must give an upgrade instruction and preserve existing records. Retain legacy replay and accept legacy unqualified disposition lookup only when unique.

## Done when

- Two reviewers and a changed-artifact follow-up each report local `F1`. The engine creates three distinct keys. Qualified dispositions select exactly one finding. Ambiguous unqualified lookup fails with available qualified keys.
- A passing follow-up references accepted earlier findings and creates no new findings. A separate follow-up references an earlier `F1` and reports a new local `F1`. Import and replay preserve both identities.
- Reject duplicate local findings, unknown or cross-task references and references presented as new findings under an earlier assignment. Test both mixed skill/CLI version directions and legacy replay.
- A rejected import leaves accepted state unchanged. An authorized retry preserves evidence, assignment, deadline and round limits. Completed reviews cannot be replaced.
- Historical records replay unchanged. A current-client initial review and follow-up complete without hand-editing either result.
