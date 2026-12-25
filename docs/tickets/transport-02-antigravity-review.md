# 02. Verify Antigravity single-turn review fidelity

**Status** The live single-turn stdout path and offline recovery checks passed on December 12, 2026. The [1.5.31 recheck](#december-15-single-turn-recheck) passed with the macOS discovery wrapper. The [1.6.4 control](#december-25-single-turn-control) also passed. Keep the wrapper. Native discovery equivalence remains unverified.

A single-turn review worked with `agy` 1.5.29. The cause of reported export or import trouble remains unknown. Investigate transport fidelity separately from finding identity and position witnesses.

## December 12 fidelity checks

The [Ticket 01 trial](transport-01-finding-identity.md#december-12-live-antigravity-trial-and-integration) returned a defect review and passing follow-up in fresh single turns. Offline replay of those two streams and four earlier pairs reproduced all ten saved terminal responses byte for byte. A separate clean control with Gemini 4 Neon passed. Its 2,450-byte schema 2 response retained line breaks and literal multibyte text through import. The clean record replayed as complete at revision 10.

For all three current-client runs, the encoded stdin message matched the renderer and the checked stdout digest matched the original capture. The decoded terminal bytes matched the host-written destination and the retained review object. Agents Collab’s `task export` returned the matching review ID and structured fields for each result.

The installed `agy conversations` help exposes listing, cleanup and compaction. It offers no saved-conversation export command. The CLI refused JSON and text output when paired with the recorded stream-JSON input mode. Strict review settings deny writes, so the host owns the registered destination. The exact terminal byte sequence was absent from the inspected step and generation payloads in the three local conversation databases. That inspection leaves their internal encoding and the cause of the earlier reported fidelity trouble unresolved.

The single-turn checker passed its four focused tests. The transport fixture tests passed 18 checks covering position witnesses and recorded dispatch controls. Offline copies of the clean capture with a missing or truncated terminal event were refused.

## December 12 recovery and discovery checks

An isolated record exercised a local simulated quota exit, a process terminated before a terminal event, and interruption while saving a verified terminal response. The host retained the failure receipts and confirmed process exit before retry. A retry without confirmed absence was refused. Recovery kept the same assignment, sealed packet, original deadline and round limit.

The partial output was retained as a rejected import. The host restored the exact response from the completed invocation's verified stdout and imported it on the same assignment. A duplicate import was refused. The record retained one accepted review and verified as complete at revision 22. The worker was a local fixture, so these results cover record recovery under simulated faults.

The native and wrapped CLI listings both showed zero plugins and no agent entries. Native MCP listing reported zero configured servers. The wrapped listing hit a sandbox denial when opening the MCP configuration. A direct path probe confirmed that the native process could enumerate the shared skills directory and open the MCP configuration, while the wrapper denied both. Neither interactive menu probe reached a signed-in skill inventory, so the matched runtime skill list remains unverified. The authenticated packet review evidence above covers the wrapped route. Retain the wrapper until a native control passes both inventory comparison and an authenticated review.

## December 13 fidelity recheck

On December 13, the wrapped Antigravity 1.5.30 review for [Ticket 01](transport-01-finding-identity.md#december-13-r1-team-completion)
matched the rendered 163,921-byte input. The original 9,033-byte terminal
response matched the imported object's SHA-256. The clean and offline
recovery records also verified at their original revisions, 10 and 22.

## December 15 single-turn recheck

On macOS arm64, Freehand led two fresh packet-only reviews in Antigravity
CLI 1.5.31 with Gemini 4 Neon at requested Medium effort. The wrapped strict
route requested no credit fallback. Both original event streams passed the
single-turn checker. Each exact response imported with two position witnesses.
The first review of a 6,531-byte message found the seeded pagination overlap
at line 7. Acceptance was blocked at revision 9. On the corrected fixture the
6,572-byte follow-up passed and cited `neon0/F1`. The host counted 45 incorrect
walks out of 84 before the correction and none after. The completed record
verified at revision 19.

The ordinary and wrapped listings showed no agent or plugin entries. Ordinary
MCP listing reported no servers; wrapped listing was denied, not a successful
empty inventory. Neither listing establishes the interactive skill inventory.
Only input and response steps were observed. Strict mode did not mean an empty
tool catalog. This does not verify native discovery equivalence, runtime effort,
[chunked review](transport-03-antigravity-chunks.md#december-15-client-recheck)
or writer eligibility.

## December 25 single-turn control

On macOS arm64 a fresh wrapped Antigravity CLI 1.6.4 session used the installed
review path with Gemini Neon (High requested) and CLI 0.1.12. The old harness
expected schema 1. It stopped before launching a reviewer; the corrected
harness reused the same packet and assignment. The 6,903-byte input appeared
in the sole local generation. The original stream passed the single-turn
checker, and the exact schema 2 response passed import on a clean three-file
boundary fixture. Only input and response steps were observed.

The wrapper denied a shared skill directory listing that succeeded without it.
Wrapped plugin and MCP listings were denied, not verified empty. This does not
establish the interactive inventory, isolation or the effect of removing the
wrapper. Repeat the inventory comparison and authenticated control before
retiring it. The [separate chunk trials](transport-03-antigravity-chunks.md#december-25-client-recheck)
cover a planted failure; no single-turn repair cycle was run on this version.

## Next action

Use the verified wrapped single-turn route as the baseline for [Ticket 03](transport-03-antigravity-chunks.md). Recheck native discovery on a relevant CLI upgrade or when an authenticated comparison is available. Preserve the captured stdout path and each failed recovery receipt for follow-up. [Antigravity review procedure](../../skills/agents-collab/references/review-protocol.md#fresh-antigravity-cli-review)

## Done when

- Current-client trials cover a planted defect, its repair and a clean control. Exact UTF-8 response bytes survive export and import, including whitespace and multibyte text.
- Run the checker on valid 1.5.29 streams. Reject truncated streams, conflicting conversations or models, duplicate results, unsuccessful exits, wrapped or malformed terminal JSON, destination mismatches and altered exports. Exercise path and size restrictions through each available export route.
- Simulate quota exhaustion and interruption before terminal output and during export. Preserve original evidence and incomplete state. Reconcile process status, session, destination and accepted records before authorized retry. Verify no duplicate import or reset of limits.
- Missing, repeated or incorrect witnesses block import independently. Document the gaps between sampled positions and the limits of that evidence.
- Confirm strict tool restrictions, clean discovery, exact model and compatible effort. Block ignored controls and unauthorized tool use.
- Record any reproduced failure at its first divergent boundary. Leave unreproduced causes unknown.
- Retest native discovery controls without the macOS wrapper using inventory comparisons and an authenticated review before removing it.
