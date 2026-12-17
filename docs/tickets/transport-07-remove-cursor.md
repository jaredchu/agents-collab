# 07. Remove active Cursor support

**Status** Shipped in the [preview.14 prerelease](../releases/v0.2.0-preview.14.md#upgrading-from-preview13) on December 16, 2026.
The [combined retirement](#december-14-active-review-retirement) removed active
Cursor review and subscription status. Historical records remain readable.
Upgrade the CLI and skill together and [migrate existing profiles](../guide.md#migrate-an-existing-cursor-profile)
explicitly. No automatic rewrite or reviewer substitution is supported.

## December 13 inventory and status patch

This inventory describes the first patch, before the adapter removal below.

| Surface | Remaining work |
| --- | --- |
| Profiles and routing | Remove active Cursor choices and reject existing configurations with migration guidance in [the Python validator](../../skills/agents-collab/scripts/validate_profile.py) and [the Rust profile](../../cli/src/profile.rs). Verify the packaged wizard and [configuration reference](../../skills/agents-collab/references/configuration.md) agree. Keep the stored transport identity readable. |
| Review CLI | Remove active Cursor preflight and dispatch from [the backend helper](../../skills/agents-collab/scripts/backend.py). Check the terminal-recovery path separately against historical records before removing active import support. Update the [review protocol](../../skills/agents-collab/references/review-protocol.md) and [guide](../guide.md). |
| Subscription status | The staged patch covers the CLI's schema 1 entry point. Remove the internal provider, adapter and watch references in [the subscription module](../../cli/src/subscription/mod.rs), and update the [source reference](../subscription-status-sources.md). Preserve the historical schema examples. |
| Website and package | The December 13 source search found no active Cursor reference in the website pages. The site ZIP packages the backend helper, validation and references above, so rerun the search on the built package after those edits. |

The first patch passed the 13 Rust subscription status tests and 13 Python
watch tests. Three retained Cursor records matched their pre-patch
verification state and revisions, including two completed records and one
blocked record. The patch passed a dry apply against the shared checkout.

GPT-6.3 Astra passed a Codex-native source review of the isolated patch
with two advisories. The follow-up renamed the Python watch regression to
describe schema 2, reran all 13 watch tests and retained the identical
pre-patch and candidate replay outputs with their SHA-256 checksums. The
original review record verified as complete at revision 10.

## December 13 subscription adapter removal

A separate, self-contained status patch replaces the earlier schema-only
patch. Apply only one, not both. It removes the Cursor subscription adapter,
provider, version probe and watch references. Status and watch use the same
four providers. Schema 1 exits 2 with migration guidance before any provider
probe. Default and explicit schema 2 reports use Grok Build and never invoke
the legacy `agent` executable in the synthetic checks. The patch retains the
[historical JSON examples](../subscription-status-examples.json) unchanged.

The candidate passed all 14 Rust status tests and a dry apply against the
shared checkout. Both website builds passed and produced identical skill
ZIPs; the skill still includes legacy Cursor review support. The first gate
run found three broken documentation links to the removed adapter and its
fixtures. The corrected patch points to preview.13, whose two source files
matched the removed files byte for byte. The corrected candidate passed
the full local CLI gate (205 Rust and 389 Python tests, no skips). The
pre-patch snapshot passed 213 Rust and 389 Python tests. The removed
Cursor subscription adapter had eight Rust unit tests. Applying the
separate patch to the pinned pre-patch source reproduced every file in
the corrected candidate before the progress notes were updated.

Two synthetic Cursor review records created with the pre-patch build
returned byte-identical `task show` and `task check` results across the
pre-patch and corrected builds. Both were active at revision 6. One then
completed at revision 10 and the other was blocked at revision 7. Neither
read changed the fixture inventory. This comparison used no real client
and did not repeat the three historical replays or the independent review
of the first patch.

### R1-Team advisory follow-up

Astra and Neon passed the separate status candidate. The follow-up tests
the published schema 1 examples directly, including the original provider
order and representative Cursor results. The migration guide describes
the active Grok status probes and Cursor review renderer in current terms
and links to the retired Cursor status adapter and fixtures in preview.13.

The pre-patch and updated candidate CLI returned byte-identical
`task show` and `task check` output for three retained Cursor records.
The blocked record stayed at revision 8, and the two completed records
stayed at revision 10. Each record verified in both builds.
The updated candidate passed formatting, Clippy, 206 Rust tests, 389 Python
tests and the website build. The replacement patch passed a dry apply
against the shared checkout.

## December 14 active review retirement

The active review patch removes Cursor dispatch, executable probing and
terminal recovery from the current skill. Saved Cursor profiles receive
migration guidance. The Rust CLI rejects new Cursor profiles and mutations
of retained Cursor tasks, while historical records stay readable. The host
tested manual validation, both mixed skill and CLI directions, and an
explicitly selected Grok review profile. The tested retirement refusals
made no provider probes.

Astra found that older helpers could read an archived pending launch and
rely on the legacy integrity field before probing Cursor. The revised
backend keeps history readable and reports that pending launch as
read-only. A control with the released preview.11 helper reproduced one
synthetic probe on the first candidate and zero on the revised candidate.
The revision stayed at 6. The preview.2, preview.8, preview.12 and
preview.13 record dispatch helpers also refused before probing. Astra
passed the follow-up, and the review record verified at revision 19.
An older helper's standalone preflight runs independently of the record
backend. Upgrade the skill and CLI together to retire that entry point.

The combined candidate reproduced the archived read results for one
blocked record at revision 8 and two completed records at revision 10.
The clean pinned gate passed formatting, the locked build, Clippy,
209 Rust tests and 391 Python tests. The website and rebuilt skill
package passed the artifact checks. The combined patch reproduces
candidate `c899c71` from the shared source snapshot and passes a dry apply
against the shared checkout. The active review patch remains available
separately from the status work.

## December 15 host integration

Independent review found that the merged deletion also removed the Freehand
writer procedure. The repair restores it and tests both inbound links. It also
corrects the historical Grok CLI version and covers unused Cursor agent entries
in migration guidance. The follow-up cited all three findings and passed;
the completed review verified at revision 21.

The integrated source retained eight active transports,
including the separate supervised Antigravity writer. The package refused
retired commands and three incompatible profile and binary combinations
without a provider probe. The pending legacy launch remained read-only at
revision 6. The explicitly selected Grok profile started a new record.
Three historical Cursor records kept their original hashes and states.

<a name="next-action"></a>

## December 16 prerelease checks

After the [combined checks](transport-08-release-regression.md#december-15-combined-checks),
[package checks](transport-08-release-regression.md#non-native-admission-and-retirement-checks)
refused three retired profile cases and two retired commands, including
mixed skill and CLI versions. Both tested CLIs kept the historical pending
record read-only at revision 6. [Ticket 08](transport-08-release-regression.md#december-16-preview14-publication)
records the tagged build and download checks and remains open for live qualification.

## Done when

- Remove Cursor profile acceptance, routing, capabilities, manual procedures, preflight, dispatch, executable probes, live import recovery and active examples.
- Remove subscription adapters, provider selection, dashboard and watch paths, legacy Cursor JSON schema selection and associated compatibility code. Document the breaking status change.
- Existing Cursor profiles receive an actionable migration error before launch. Never rewrite profiles, substitute Grok or probe Cursor automatically.
- Test explicit owner-selected Grok configuration and refusal of retired commands and options. Exercise existing Cursor profiles in manual mode, enabled CLI mode and both mixed skill/CLI version directions. Require actionable migration or upgrade guidance before any probe, launch or fallback.
- Preserve immutable records, original transport identities, historical release notes and evaluation evidence. Verify historical replay without restoring active dispatch.
- Search source and built artifacts again. Classify remaining references as historical evidence, migration guidance or retirement regression coverage. Repair links to removed procedures and source files.
- Run `python3 -m unittest discover -s tests -v`, `python3 scripts/check_cli.py` and `python3 scripts/build_website.py`. Record results and reasons for blocked or skipped checks. Repeat on the integrated revision under 08.
