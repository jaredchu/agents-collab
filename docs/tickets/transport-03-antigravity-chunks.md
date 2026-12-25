# 03. Qualify Antigravity chunked review on current clients

**Status** Local source adds [1.6.4](#december-25-client-recheck) and retains 1.5.31 for [bounded experimental review](#december-15-batch-controls)
after a separate [rejected response](#december-15-client-recheck). No writer
support follows from this result. The [December 12 live qualification on 1.5.30](#december-12-live-qualification-on-1530) passed for one three-turn review of about 200 KB and one forced small two-turn control. Both independent follow-up reviews passed, and the collaboration record verified as complete at revision 58. Longer turn sequences, the client's behavior on real quota exhaustion and the planned stop after an acknowledged middle chunk remain untested on 1.5.30. The interruption trial used a different shape, recorded [below](#procedure-as-practiced).

The [chunked procedure](../../skills/agents-collab/references/review-protocol.md#experimental-chunked-antigravity-review) admits `agy` 1.5.24, 1.5.25, 1.5.30, 1.5.31 and 1.6.4. Single-turn success on 1.5.29 leaves chunk compatibility unverified, so 1.5.29 stays blocked.

## Support boundary

- `agy_chunks.SUPPORTED_VERSIONS` admits only 1.5.24, 1.5.25, 1.5.30, 1.5.31 and 1.6.4. Chunked dispatch refuses every other version before rendering turns. The record CLI's import does not check the client version.
- A historical 1.5.25 live trial sent turns of 140,345, 140,377, 123,801 and 3,866 bytes and verified a format 7 record.
- On 1.5.30, the Ticket 02 wrapped strict single-turn clean capture with Gemini 4 Neon verified. A read-only SQLite check matched the conversation metadata. Its sole generation, at idx 0, contained the exact 6,211-byte input. This covers one turn. The chunked trials below cover a three-turn sequence and its `num_turns` ordering.
- On 1.5.30 the tested chunked sizes are framed turns of 140,452, 55,825 and 3,868 UTF-8 bytes, about 200 KB in total, and a forced small control of 3,185 and 3,868 bytes. Sequences with more data turns, such as the historical 400 KB, four-turn shape, remain unverified on 1.5.30.
- Native discovery remains unverified. Keep the proven macOS wrapper for every chunked trial.
- With preview.8, Neon imports verified through 2,218,750 source bytes. Larger runs were blocked by checkpoint steps and by early turns missing from the final generation. That [observed boundary](../verification-history.md#observed-neon-import-boundary-on-preview8) is specific to the tested fixture and runtime.

## December 12 offline coverage

All tests are in [`tests/test_transport_repairs.py`](../../tests/test_transport_repairs.py) unless noted. The synthetic Python fixtures launch no provider.

| Done-when item | Checks |
| --- | --- |
| Below, at and above 170,000 rendered UTF-8 bytes | `test_dispatch_enforces_full_message_byte_limit` (ASCII and three-byte sources at the limit and one byte over). `test_recovered_launch_chunks_only_above_complete_utf8_message_limit` (new: one byte below, plus exact message sizes; chunking is selected only above the limit). |
| Long lines and multibyte boundaries | `test_cut_points_are_bounded_utf8_safe_and_prefer_line_breaks`, `test_single_line_source_is_witnessed_and_restores_exactly` and `test_single_line_sealed_instructions_are_witnessed_and_restore_exactly` (witness cuts). New `test_turn_plan_slices_exact_utf8_bytes_and_caps_every_framed_turn` covers slices at exactly 140,000 bytes and one byte over, the 4,096-byte line-break window edge, cuts moved back inside two-, three- and four-byte characters, and the framed-turn cap at its exact byte value, including a multibyte final turn. |
| Forced chunking of a small control | New `test_forced_small_control_is_one_exact_slice_with_credit_fallback_off`: one slice and a final turn, the exact acknowledgement token, restored frozen bytes, and no witness value in the final turn. |
| Exact reconstruction | `test_opt_in_chunks_preserve_witnessed_context_and_limit_each_turn` and the small-control test above. The integration fixture now mixes a long multibyte line with short lines. Its import therefore requires the record CLI to derive the same slice and witness cuts, both mid-line on character boundaries and after line breaks. |
| Reordered or missing turns, wrong acknowledgements, missing witnesses, direct import | `test_oversized_ordinary_packet_automatically_requires_complete_chunk_evidence` (requires `AGENTS_COLLAB_TEST_BINARY`). Witness refusal for ordinary imports is in `test_valid_witnesses_import_and_missing_wrong_or_repeated_refuse`. The integration test now also refuses a chunked final review that lacks one witness. |
| Mismatched database evidence | The integration test refuses a missing database, a missing or reordered turn in the final generation, a different conversation ID, a second conversation row, an extra generation row and non-empty write-ahead data. |
| Stopped and ambiguous attempts | The integration test refuses imports before recorded completion, after interruption following chunk 2, after a missing middle result, after an unsuccessful middle chunk (synthetic status), with a resent chunk or final turn, a repeated result, a tool step or an event after the final result. Each refusal leaves the record revision and reviews unchanged. |
| Stream shape | [`cli/tests/agy_single_turn.rs`](../../cli/tests/agy_single_turn.rs) checks the shared stream parser: model, effort, strict mode, conversation binding, status, turn count, blank, absent and duplicate results. |
| Credit fallback off before dispatch | The small-control test asserts `useG1Credits: false` and strict tool permission in the chunked `argv`. This checks the rendered setting, not client behavior. |

The integration test runs only against an explicit record CLI. The installed CLI 0.1.10 at the default user path refused at assignment because it lacks `finding_identity` 1. The first pinned gate passed Rust and failed Python because its archive omitted related local ticket inputs. The combined December 12 validation copy passed all 387 Python tests. The subsequent clean pinned gate for [04](transport-04-antigravity-writer.md#current-production-boundary) passed 213 Rust and 388 Python tests. On December 13 the lead verified that its chunk adapter, transport regression tests, backend helper and record engine matched the corresponding local files. The chunk import integration regression passed again against that pinned CLI.

## December 12 live qualification on 1.5.30

The lead ran these trials on Antigravity CLI 1.5.30 with Gemini 4 Neon, using synthetic inputs, the established macOS wrapper, strict tools with the deny list, and `useG1Credits: false`. The ordinary package rejected chunked dispatch on 1.5.30. Turns came from a private adapter variant whose sole change admitted 1.5.30.

| Done-when item | Observation |
| --- | --- |
| Representative large review | Three turns of 140,452, 55,825 and 3,868 UTF-8 bytes. Both exact acknowledgements returned in one conversation. The final review found the planted boundary defect and supplied all three cross-file canaries. The original sent and received streams and the unchanged terminal response imported. Import verified the final generation in SQLite in order. The record verified at revision 10. |
| Forced small control | A 3,185-byte data turn and a 3,868-byte final turn passed with the acknowledgement. The exact terminal bytes were preserved. The checker's restored context was exactly 2,432 bytes. The import, including final-generation SQLite verification, was recorded at revision 9. Separately, the record later replayed as complete at revision 11. |
| Interrupted middle chunk | On a separate record, a 140,478-byte first data turn received its exact acknowledgement. The host then sent the second, 55,758-byte data turn and terminated the process during that turn, after the client emitted its `user_input` event. The client then emitted an `ERROR` result, and the process exited 1. No successful second acknowledgement arrived, and the final review turn was never sent. Process absence was verified. The stable local database had generation idx 0 and 1, and idx 1 contained both exact sent inputs. That record alone does not show that the second turn was accepted. No review was accepted, the blocked record verified at revision 9, and no partial conversation resumed. |
| Failure recovery | An earlier lead harness fault stopped the first large attempt when its capture thread failed after the first input was sent. The lead reaped the process, preserved the original failed packet attempt, reconciled the same assignment and deadline, and launched the passing trial above in a fresh conversation. |
| Credit fallback and quota | A separate synthetic host preflight rejected zero or missing quota, a credential-route override and credit fallback set to true, with zero model calls. No live quota exhaustion occurred. |

The interruption shows that an input in the SQLite generation record does not establish an acknowledged successful turn. Import must keep requiring the successful, acknowledged stream result for every turn as well as the final-generation match. The interruption observed here was a host termination during the second and last data turn, after its `user_input` event and before any acknowledgement. It was not an unsolicited client failure. The planned stop after an acknowledged chunk 2 of a run with three or more data turns was not run and remains untested.

**Handoff to [04](transport-04-antigravity-writer.md).** Chunked review is admitted on 1.5.24, 1.5.25 and 1.5.30, within the tested sizes above, the 170,000-byte per-turn cap and the 140,000-byte slice size. The macOS wrapper remains required because native discovery is unverified. The real exhausted-quota event shape is unknown. Longer sequences and the stop after an acknowledged middle chunk remain untested on 1.5.30. No chunked writer path is qualified.

### Procedure as practiced

The trials deviated from the [procedure](#live-qualification-procedure) below in these ways:

- **Fixture size (step 2).** The representative trial was about 200 KB in three turns, not the planned 400,000-byte fixture matching the historical four-turn 1.5.25 shape.
- **Earlier generation records (step 5).** For the two passing trials, the evidence is the import's final-generation verification. What each earlier idx contained was not separately recorded. For the interrupted trial, generation idx 0 and 1 were observed stable, with the contents stated above.
- **Interruption (step 7).** The host terminated the process during the second and last data turn, before its acknowledgement. The planned stop after an acknowledged chunk 2 of a longer run was not performed.

## Live qualification procedure

The lead owns live inference and its authorization. Use synthetic inputs and one isolated record per attempt.

1. **Freeze the candidate.** Record the `agy --version` output, the record CLI build and capabilities (`agy_chunk_import`, `agy_auto_chunks`, `finding_identity`), and the skill source revision. Before admission, the shipped dispatch refused 1.5.30. Render turns only from a qualification candidate that changes nothing but the allowlist entry. Keep that candidate out of releases until the checks below pass.
2. **Prepare two packets.** Use a representative synthetic fixture of about 400,000 UTF-8 bytes with long multibyte lines, short lines and a planted cross-file defect, sized to match the historical 1.5.25 trial. Also seal a small control with `--agy-chunks`. Run `agy-dispatch` and save the turn count, each turn's `bytes` and `sha256`, and the summed turn bytes.
3. **Check before launch.** Confirm `argv` carries strict tool permission, the deny list and `useG1Credits: false`, and that the macOS wrapper is present. Confirm that 1.5.30 starts with these settings without an unknown-setting warning. Check remaining quota passively. Estimate cumulative model context from the summed turn bytes plus room for the reply. Stop if cumulative context would exceed what the model has handled in verified runs.
4. **Send turns in one process and one conversation.** Append each exact stdin line to the private sent stream before writing it, and save stdout separately. Before sending the next turn, confirm the matching result: same `conversation_id` as the initialization, `status` `SUCCESS`, `num_turns` equal to the turn number, only `user_input` and `agent_response` steps, and a trimmed response exactly equal to `turns[i].ack`. After the final turn, close stdin, wait for exit and save the exact final response.
5. **Inspect SQLite read-only.** Before import, confirm that no non-empty `CONVERSATION.db-wal` exists, that `trajectory_meta` holds only the conversation ID, and that `gen_metadata` has idx 0 through n−1 for n turns. The record at idx n−1 must contain every sent message in order. Record what each earlier idx contains, as no cumulative 1.5.30 layout is established.
6. **Record and import.** Observe completion with the conversation ID and exit zero. Run `import-review` with `--agy-input` and `--agy-events`, then `check`. Repeat for the small control.
7. **Interrupt a middle chunk.** On a separate assignment, stop sending after chunk 2's acknowledgement and terminate the process. Confirm process absence. Preserve the sent and received streams, acknowledgements and database. Reconcile accepted turns with the generation records. Import must refuse. Retry only after reconciliation, under explicit authorization, in a fresh process and conversation. This procedure does not continue a partially sent conversation.

## Stop conditions

Stop before another turn and before any paid fallback when any of these occur. Preserve all inputs, streams and the database, and treat the assignment as unfinished.

- A version other than the frozen candidate, missing capabilities, or a dispatch that is not `agy-chunks-v1`.
- Credit fallback that is not off in `argv`, an unknown-setting or billing warning, ambiguous billing, or exhausted or unknown quota.
- A second conversation ID, a model or strict-mode mismatch, a non-`SUCCESS` result, an out-of-order `num_turns`, an acknowledgement that differs, a tool or checkpoint step, any other unexpected event, or stderr warnings.
- Missing, extra or reordered generation records, a different `trajectory_meta` conversation, or pending write-ahead data.
- Cumulative context near the model limit, a timeout, or a process exit before the final result.

## December 15 client recheck

The installed adapter refused chunked dispatch on 1.5.31. A disposable copy
changed only the version list. A forced small review with Gemini 4 Neon at
requested High effort used the strict macOS wrapper, positive reported quota
and `useG1Credits: false`. The 2,961-byte first turn received the exact
acknowledgement. The 3,864-byte final turn returned `pass` in the same
conversation, with exit zero. The final generation contained both ordered
inputs. The earlier generation did not contain the complete first message.

**Import failed.** The exact terminal JSON omitted `findings`, even though
the supplied template specified `"findings": []`. The record verified as
active at revision 8, with a completed invocation but zero accepted reviews.
Do not fill in missing output or redispatch this completed invocation. A
separate synthetic reproduction with matching stream and terminal bytes
confirmed refusal without a revision change. The valid control imported.

That trial stopped at the failed control. Its record and original response
remain unchanged. The subsequent trials used new batch fixtures, not a retry.

## December 15 batch controls

On macOS arm64, the Freehand lead used a separate 1.5.31 candidate changing
only the client allowlist. The installed adapter refused all three dispatches.
The candidate used the same renderer, importer, strict macOS wrapper and
existing subscription with reported positive quota and `useG1Credits: false`.
The reviewer was Gemini 4 Neon at requested High effort. Each packet required
all schema 1 fields, explicitly including an empty `findings` array on a pass.

| Control | Framed turn sizes in UTF-8 bytes | Observed result |
| --- | --- | --- |
| Forced clean | 3,076 and 3,864 | One exact acknowledgement. The unmodified response included `findings: []`. All 13 host checks passed. Record completed at revision 11. |
| Automatic large | 140,479, 140,477, 108,120 and 3,866 | Three exact acknowledgements. Across 384,662 source bytes the reviewer found the planted strict comparison at the six-item boundary. The host reproduced only that failure in 13 checks. The material finding blocks acceptance at revision 9 as intended. |
| Planned interruption | 140,478 and 140,476 sent out of four planned turns | After the second exact acknowledgement the host terminated the process. It exited 1 and emitted a cancellation `ERROR` for turn two, repeating the acknowledgement text. The assignment was recorded as interrupted. No final review was produced. |

The two finished conversations each returned all three file markers and all
position witnesses. Removing the framing and checkpoints restored the exact
2,325 and 386,741 frozen bytes. Each final local generation contained every
sent message in order; the earlier generations did not contain complete
messages. The two original terminal responses imported with their streams.

For the stop control, the process was absent and the last generation contained
both sent inputs. Submitting the partial acknowledgement as a negative control
failed JSON parsing, leaving the record hash and revision 8 unchanged. That
refusal alone does not test a well-formed result on an interrupted assignment.
The offline regressions separately cover premature imports, unsuccessful turns
and a missing `findings` array with otherwise matching evidence. No continuation
or live quota exhaustion was tested. The reminder is not proof of reliable
model output. Retest without it on a new authorized clean control before removal.

### Independent review and regression

Freehand led an independent patch review. The reviewer recommended keeping
the original turn-two success before the repeated cancellation response in a
separate synthetic case. That case and the replacement-error control passed,
and the focused follow-up cited the advisory with no new findings. The patch
review verified as completed at revision 19. The [combined regression](transport-08-release-regression.md#december-15-chunk-qualification)
matched the tested source. This is not a release or a change to daily installs.

## December 25 client recheck

On macOS arm64 the installed adapter rejected 1.6.4 at chunked dispatch,
after recording intent. A private variant changed only the version list.
Each synthetic review used a fresh wrapped process, Gemini Neon at requested
High effort, strict permission mode and tool denials, with remaining quota
and credit fallback requested off. No tool steps were observed. CLI 0.1.12
imported both unedited schema 1 reviews with their original streams.

| Case | Framed bytes per turn | Result |
| --- | --- | --- |
| Forced clean control | 3,163 + 3,864 | One acknowledgement, three file markers, pass. |
| Automatic, 384,662 source bytes | 140,478 + 140,478 + 108,207 + 3,866 | Three acknowledgements. Found the planted exclusion of six items at the inclusive threshold. |
| Planned stop after two acknowledgements | 140,477 + 140,477 sent | Exit 1. An `ERROR` repeated the last acknowledgement. Importing that text failed JSON parsing without changing the record. No final review or retry. |

In each case only the last local generation contained all sent inputs in
order. No pending WAL was observed. The interrupted process was confirmed
absent. This does not attest provider receipt, effort, billing behavior or
support for more than four turns. Keep the wrapper and status checks until
[discovery](transport-02-antigravity-review.md#december-25-single-turn-control)
and interruption controls pass without the respective workaround.

The integrated adapter now checks chunk import capability and `agy --version`
before new or recovered launch intent and again at dispatch. A synthetic CLI
upgrade to an unlisted version left the sealed and launched records unchanged
at their respective refusals. Single-turn assignment skips the chunk probe.

### Version probe cleanup on macOS

On macOS arm64 27.3.1 an oversized, rapidly exiting shell probe masked the
output-limit error with `PermissionError` in 80 of 80 runs. The probe now
closes stdout and tolerates Darwin's group termination refusal only when a
bounded process listing shows the sole member is the exited, unreaped leader.
All 80 repeats returned the original limit error and reaped the child.
A live group member, absent leader or failed inspection still blocks. Before
removing this exception, repeat the fast-exit and still-running timeout and
overflow cases without it and require the original error, closed pipe and
reaped leader on the affected macOS versions.

## Pending checks

- The client's real status and event shape when quota is exhausted, and its credit-fallback behavior. The offline test uses a synthetic status, and the host preflight made no model call.
- More than four turns on 1.6.4 or 1.5.31, or more than three turns on 1.5.30.
- Removal of the 1.5.31 empty-array reminder after repeated clean imports.
- The planned interruption on 1.5.30: a stop after an acknowledged chunk 2 of a run with three or more data turns, with process absence, stream and generation reconciliation, and refused import.

## Next action

Carry the tested allowlist and bounds into [the combined release regression](transport-08-release-regression.md). Keep the untested 1.5.30 cases open and preserve their limits in release notes.

## Done when

- Exercise rendered inputs immediately below, at and above 170,000 UTF-8 bytes. Include long lines, multibyte boundaries and forced chunking of a small control.
- A current-client trial reconstructs the witnessed source exactly and imports a representative large review with ordered acknowledgements, one conversation, original streams and matching final-generation SQLite evidence.
- Reject reordered or missing turns, wrong acknowledgements, mismatched database evidence, missing witnesses and direct single-turn import of a chunked assignment.
- Verify credit fallback is disabled before dispatch. Simulate exhausted quota and ambiguous billing without spending credits. Stop before another turn or paid fallback.
- Interrupt a middle chunk. Preserve inputs, acknowledgements, streams and conversation evidence. Reconcile process absence, accepted turns and SQLite generation before authorized continuation. Block uncertain state, duplicate turns and premature import.
- Admit additional versions only after these checks. Document unsupported versions and retain the block where evidence is unavailable.
- Hand [04](transport-04-antigravity-writer.md) the tested client versions, size limits, capability decision and unresolved evidence gaps. Single-turn writer eligibility follows 02. Require separate qualification for any chunked writer path.
- Reassess the version allowlist after upgrades. Replace it only when compatibility checks reliably detect unsupported formats.
