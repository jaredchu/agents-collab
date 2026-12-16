# 05. Finish Grok Build review qualification

**Status** Qualified on December 13, 2026, for packet-only reviews with
Grok Build 1.0.106 and the [verified macOS host sandbox](../plans/grok-build-migration.md#preview13-live-verification).
The repaired fixture verified the finding identity contract from
[01](transport-01-finding-identity.md). The separate native startup
ticket remains open.

## December 13 qualification

Grok Build 1.0.106 ran four live synthetic reviews with `grok-4.7` at
requested medium effort through the macOS host sandbox. Each had a
fresh home, workspace and session. All four first events confirmed
OAuth, `dontAsk` and empty tool, MCP and skill inventories. There
were no tool calls. Exact terminal bytes and their original stream
receipts verified, and all disposable runtimes were removed.

The clean fixture record completed at revision 16. A one-review
threshold fixture found that count three was incorrectly ineligible.
Its initial result remains at revision 14 under that route's fixed
review limit. A separate multi-round formatter fixture found that
trailing spaces survived formatting. The lead repaired the
implementation and passed all four checks. The changed-artifact review
passed, cited `review-labels/F1` in `prior_refs`, and introduced no
findings. The disposition and record verified at revision 29.

The clean and threshold runs kept the host sandbox and lifted its
bundled-skill cache read restriction. Both starts reported empty skill
inventories. The formatter runs retained the cache restriction.
[Native strict startup](grok-build-native-strict-startup.md) again refused
packet-free startup on the OrbStack socket symlink. Keep the verified
host sandbox and the first-event check for this setup.

All 389 Python tests passed with the pinned record candidate, including
synthetic preparation interruption, startup rejection and retry,
receipt and prompt mismatch, incomplete streams, and OAuth replacement
handling. The live runs used the existing read-only OAuth session.
Credential replacement and interruption controls used synthetic
fixtures. [Grok review procedure](../../skills/agents-collab/references/review-protocol.md#fresh-grok-build-cli-review)

GPT-6.3 Astra passed the evidence review through Codex-native, and its
record verified at revision 11. Astra flagged two inconsistencies in
Grok's prose about the lower threshold cases and the available tools.
The fixture checks and captured startup and terminal events establish
those results. The original reviews remain in the records.

## December 15 two-file recheck

On Grok Build 1.0.106, native strict startup still refused a packet-free
inspection. The macOS host sandbox supported two fresh packet-only reviews
at requested High effort. The first preparation expected the earlier
one-file Medium setting and stopped before launch. It was cleaned up and
the same assignment used the recorded two-file High setting. Both active
sessions passed the first-event checks, original stream imports and cleanup.

The initial reviewer found that trailing spaces survived in both the formatter
and its preview. The lead's repair reduced failures from four of twelve input
and function pairs to zero. The new reviewer passed the changed artifact but
reported that it could not assess `review-labels/F1` without the original
finding text. The lead had supplied only the key. `prior_refs` was empty.
At revision 16 the record remained active with the original follow-up spent.
The verdict did not establish a carried reference.

The owner [authorized one additional round](../../skills/agents-collab/references/backend.md#task-review-allowance-amendment)
on this record. Revision 18 raised its effective limit from one to two without
changing the profile, scope or reviewer. The lead added ten executable examples
across the two files. The original logic failed six examples and eight of 18
input checks; the corrected implementation passed all 28 checks.

The new packet included the complete original finding and both changed files.
A fresh High-effort Grok review under the same host sandbox passed and returned
`prior_refs: ["review-labels/F1"]`. The original response imported unchanged,
the runtime was removed and the lead resolved the finding. The installed and
pinned CLIs verified the same completed record at revision 28. Keep the
[full finding handoff](../cli.md#finding-identity) for fresh reviewers.
Native strict startup remains separate.

## Done when

- Live current-client reviews pass a clean control, identify a planted defect and complete a post-01 changed-artifact follow-up referencing the repaired finding. Verify imported records and dispositions.
- Each attempt has a fresh home, workspace, session and matching preparation receipt. Verify read-only OAuth, exact model and resolved effort.
- Check the first event immediately. Require `dontAsk`, empty tools, MCP and skills, no tool events, original NDJSON, matching witnesses and exact terminal bytes.
- Reject incomplete preparation, contaminated startup, foreign receipts, truncated output and changed prompts. Interrupt preparation and running reviews. Reconcile partial state, verify process absence and exercise authorized retry and cleanup without duplicate acceptance.
- Test blocked credential refresh and unexpected replacements exclusively with isolated synthetic credentials. Verify unchanged access and preserve replacement evidence for reconciliation.
- Record current native-startup and unrestricted bundled-skill retest results, including observed failures and retained controls. Close this ticket once current-client checks and these retests are complete.

## Upgrade-triggered removal checks

- Keep native qualification open under its existing ticket. Retire the host fallback only on setups passing that ticket.
- Repeat startup without bundled-skill cache restrictions after relevant upgrades. Remove those restrictions only when repeated fresh attempts remain clean.
