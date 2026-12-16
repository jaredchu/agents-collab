# Transport roadmap

## Decision and scope

December 12, 2026. Prioritize dependable Antigravity reviews, then add Antigravity writing. Finish Grok Build review support and add writing. Retire Cursor completely from active use.

This is a proposed implementation sequence based on source snapshot `75ed48d`. The [preview.13 beta](../../README.md) remains limited to explicit review of an existing change with one Claude CLI reviewer, manual records and Codex CLI on macOS arm64. The additional workflows remain experimental.

## December 15 integration

The [Freehand lead](../guide.md#freehand-setup) now handles explicit review of
existing changes in local source. [Cursor retirement](../tickets/transport-07-remove-cursor.md)
is integrated. The [combined checks](../tickets/transport-08-release-regression.md#december-15-combined-checks)
cover a manual Claude review and a mixed Freehand and Claude repair cycle.
General Antigravity writing and the full live release matrix remain open.
The work order below preserves the original sequencing, not a release claim.

## Work order

| Order or parallel track | Work | Reason |
| --- | --- | --- |
| 1 | [Shared finding identity](../tickets/transport-01-finding-identity.md) | Remove a known cause of rejected follow-ups across reviewers. |
| 2 | [Antigravity review fidelity](../tickets/transport-02-antigravity-review.md) | Establish where evidence can be lost in an ordinary review. |
| 3 | [Antigravity chunk compatibility](../tickets/transport-03-antigravity-chunks.md) | Record the optional large-packet support decision. |
| 4 | [Antigravity writer](../tickets/transport-04-antigravity-writer.md) | Extend a verified transport with controlled editing. |
| 5 | [Grok Build review](../tickets/transport-05-grok-build-review.md) | Close remaining startup and recovery gaps. |
| 6 | [Grok Build writer](../tickets/transport-06-grok-build-writer.md) | Reuse the writer acceptance checks with Grok-specific controls. |
| B, parallel from 1 | [Cursor retirement](../tickets/transport-07-remove-cursor.md) | Remove the superseded transport and status provider. |
| 8 | [Release and regression](../tickets/transport-08-release-regression.md) | Verify the combined behavior and published support boundaries. |

Track A owns tickets 01–06 in order, including shared engine, transport and writer contracts. Ticket 04 can start after 02 establishes single-turn fidelity. Ticket 03 records chunk eligibility independently. Keep unverified chunked paths blocked.

Track B starts ticket 07 alongside 01 using the [verified Grok migration](grok-build-migration.md#preview13-live-verification). It owns Cursor-only files and retirement tests. Stage Cursor removals in shared files as separate patches for the host. The host integrates Track A in order, rebases and applies Track B including shared-file patches, then runs 08 on the combined revision.

Keep the [native strict startup ticket](../tickets/grok-build-native-strict-startup.md) open and retest after relevant upgrades. The verified fallback supports current-client qualification on its tested setup.

## Roles to preserve

| Transport | Intended role |
| --- | --- |
| `host` | Interactive lead, primarily Freehand for explicit review. May author changes. Never an independent reviewer or delegated writer. |
| `codex-native` | Writer and fresh independent reviewer only with native delegation. Not available from Freehand. |
| `claude-cli` | Writer and independent reviewer |
| `antigravity-cli` | Packet-only reviewer |
| `antigravity-cli-writer` | Explicit supervised writer, pending qualification under 04 |
| `grok-build-cli` | Packet-only reviewer |
| `grok-build-writer` | Explicit experimental writer on the tested setup |
| `freehand-cli` | Experimental writer and packet-only reviewer |

Manual records remain the default. Antigravity, Grok Build and FreeHand require explicitly enabled compatible [CLI records](../cli.md). The host dispatches and supervises workers. Keep unsupported capabilities blocked without silent fallback.

## Per-ticket checks

Run `python3 -m unittest discover -s tests -v`, `python3 scripts/check_cli.py` and `python3 scripts/build_website.py` for every implementation ticket. Record results and blocked or skipped checks with reasons. Check diffs, links, packaged inputs and information preservation. Exercise changed behavior on affected current clients with authorized synthetic fixtures.

Follow context-docs maintenance for [docs/project-context.md](../project-context.md). Update its canonical decisions, procedures, blockers and existing progress view alongside affected wizard choices, configuration references, guides and website copy. Keep role availability, prerequisites and evidence limits consistent.

## Evidence required throughout

Follow the [review protocol](../../skills/agents-collab/references/review-protocol.md) and [project checks](../../AGENTS.md). Use isolated synthetic fixtures, current clients and representative authorized models. Record versions, requested and accepted effort, effective controls, outcomes and unknowns. Preserve exact inputs, terminal bytes and failed attempts privately. Publish sanitized summaries only.

Use existing authorized access. Stop on billing ambiguity, unavailable models or exhausted quota. Preserve unfinished work until access returns. Never infer runtime reasoning, isolation or independent testing from an accepted setting or imported response.

Each workaround needs an affected setup, observed failure and repeatable removal check. Retest without it after relevant upgrades. Keep ticket status and supporting evidence together.
