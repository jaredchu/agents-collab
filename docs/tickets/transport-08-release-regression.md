# 08. Verify the combined transport release

**Status** In progress. The December 15 local integration combines Cursor
retirement with the Freehand lead and supervised Antigravity writer work.
The December 14 baseline below predates those changes. Full live release
qualification is still pending.

## December 20 preview.16 publication

[Preview.16](../releases/v0.2.0-preview.16.md) changes four files in the skill
and reuses the preview.15 CLI archive byte for byte. The [source PR](https://github.com/jaredchu/agents-collab/pull/22)
contains the adapter, documentation and callback regression checks. The
[directed Grok repair](transport-06-grok-build-writer.md#december-20-grok-build-10116)
used 1.0.116. The interruption test was separate. Neither qualifies
unattended writing or the pending live transport matrix.

## December 18 preview.15 publication

[Preview.15](../releases/v0.2.0-preview.15.md) pairs the 26-file skill with
CLI `0.1.11` for explicit Freehand review. The [tagged merge](https://github.com/jaredchu/agents-collab/commit/0c7ea8326b84db141a7169f3ff442633f638d781)
passed the [post-merge gate](https://github.com/jaredchu/agents-collab/actions/runs/50261642003):
214 Rust tests, 421 Python tests and 60 offline writer evaluations. No tests
were skipped or ignored. Test names matched the optimized rehearsal.

Two remapped builds from the merge on the same host and toolchain reproduced
both archives, the checksum list and all 22 site files. Anonymous downloads
of all three [release assets](https://github.com/jaredchu/agents-collab/releases/tag/v0.2.0-preview.15)
matched the prepared bytes. All ZIP entries matched the tag. The CLI manifest,
executable and license verified. The website checksum list covers the ZIP
and example profile, not the CLI. Keep the live checks open: this release
adds writer guidance, not enforcement or live qualification.

## December 16 preview.14 publication

[Preview.14](https://github.com/jaredchu/agents-collab/releases/tag/v0.2.0-preview.14) is a public prerelease for explicit review from Freehand.
The [tagged commit](https://github.com/jaredchu/agents-collab/commit/e99e89f532ad152f6e737517e97627710b3479c6) passed formatting, locked offline
build, all-target Clippy and all 690 tests: 213 Rust, 417 Python and 60
standalone writer evaluations. No tests were skipped or ignored. The test
identities matched the optimized checks on the same tree. The 17 scheduled
helper tests used synthetic workers, not live schedules.

Two remapped builds on the same host and toolchain reproduced both archives
and all 22 website files. The public-branch rebuild matched them. Anonymous
downloads of the ZIP, CLI and checksums matched the candidates byte for byte.
All 26 ZIP entries and the CLI manifest, license and binary were verified.
The GitHub release checksum list covers both archives. The website list
covers the ZIP and example profile. [Release notes](../releases/v0.2.0-preview.14.md)

The prerelease left main, the website and stable release unchanged. Keep this
ticket open for remaining live checks. The offline gate does not establish
writer isolation or unattended operation.

## December 16 combined scheduled host qualification

**Option B selected. The corrected snapshot passed all 690 offline tests.** The owner
included the experimental [scheduled host](../../skills/agents-collab/references/scheduled-worker.md)
in the 26-file skill. No runner, permission grant, schedule or live provider
was enabled. Five private copies matched the same 489-file working tree
snapshot, not a final committed release revision.

On macOS arm64 with Python 3.14.6, formatting, locked offline release build
and all-target Clippy passed. In the first run, 689 tests passed, one errored and none
were skipped. All 213 Rust and 60 standalone writer tests passed. The Python
suite passed 416 of 417, including all 17 new scheduled-worker tests. Those
17 also passed from the extracted ZIP with both the rebuilt and daily CLI.
These repeated checks are not additional test identities.

The full run stopped short of a pass in
`test_task_acceptance_rechecks_freehand_completion_links`. The helper
expected a JSON refusal for an invocation already assigned to another
writer. Decoding stderr failed. The original stderr was not captured
separately. The test and its full module passed in separate diagnostics
that captured the expected refusal. A full-suite diagnostic also captured
valid JSON for that test. The first run's exact stderr remains unknown.

A controlled two-test reproduction collected SQLite connections left open
by an earlier fixture while the refusal was being captured. Python 3.14.6
wrote two `ResourceWarning` messages before the JSON, causing the same
decoding error. The [Freehand fixtures](../../tests/test_freehand_review.py)
now close all four affected connection scopes and explicitly commit two
restored states. With the same collection timing, the refusal stayed the
same and parsed without warnings. Five tests closed all six observed
connections on both Python 3.9.6 and 3.14.6. No parser, warning filter or
production behavior changed.

Two runs without Node skipped six website tests and did not qualify. With
Node 24.22.3 on `PATH`, Python 3.14.6 passed all 417 tests against the newly
built remapped executable. The corrected private snapshot differed only in
the test file. Formatting, locked offline release build, all-target Clippy,
213 Rust tests and 60 standalone writer evaluations passed too. All 690
test identities matched the first run, with no skips or ignored tests.
The CLI archive and all 22 website outputs, including the skill ZIP,
remained byte-identical. The [clean committed gate](../cli.md#local-regression-gate)
and live release requirements remain separate.

Two private builds matched all 22 generated files. The ZIP matched all 26
installed files. A private comparison rejected 39 mismatches, including 36
with matching checksums. Both older ZIPs failed the combined inventory.
The remapped executable and CLI archive matched the earlier candidate;
all 46 retained records verified. The shared downloads were not replaced.
These checks do not establish live isolation or authorize publication.

## December 16 release input comparison

**Do not use the existing local download ZIP as a release input.** It passes
its adjacent checksum, but one of its 24 entries, the Antigravity Swift file
tool, matches an earlier snapshot. The pinned source, current source and
installed tool agree with each other. This observation concerns local build
output, not a published download.

A disposable copy confirmed that all three [build tests](../../tests/test_repository.py)
passed with the obsolete ZIP still present. They compare newly generated
archives with source, not previously built files. The [site workflow](../../.github/workflows/deploy-site.yml)
builds before deployment. In the private transport snapshot a fresh build
replaced the old ZIP and reproduced all 22 expected output files.

A separate offline check compared the ZIP entries with the pinned Git files
and the archive digest with the qualified build. It rejected 36 mismatches,
including 33 with matching checksums: the obsolete ZIP, a same-length byte
change in each of the 24 entries and eight other package or profile changes.
The remaining three had inconsistent checksum lists. This was a private
comparison, not an installed check or a deployment change.

The [remapped candidate](#december-16-remapped-release-candidate) and daily
CLI still matched their respective archives and advertised the same
capabilities. Their executable bytes differ. All 36 files under `cli/`
matched the tested transport snapshot. Keep the daily binary local.

The 486-file transport snapshot gained five documentation updates without
changing package inputs. The 489-file working tree also had seven paths
related to the experimental scheduled host, including one of those documents.
That makes 11 distinct paths different from the pin. The working tree had
52 modified, two deleted and 43 untracked files relative to the shared
commit. Building from that commit alone would omit transport changes.

The installed skill matches all 26 current source files and the current
package list. The tested 24-file ZIP has a different `SKILL.md` and lacks
both the scheduled helper and its reference. The 673-test result belongs
to the earlier snapshot. It does not qualify the 26-file installation.
No new release revision was selected in that comparison. The subsequent
[combined check](#december-16-combined-scheduled-host-qualification)
includes the scheduled host.

## December 16 Freehand reviewer removal checks

**Keep both short references and the Boolean finding example.** The installed
and remapped CLIs verified the same 31 archived records, including 33
Freehand reviews and their original streams. The comparison preserved
rejected imports and matched 28 reviews to published results. It ran no
model and made no new import.

- The [Opus pairing](../../evals/opus-astra-review/2026-12-11/results.md)
  and [Astra transport study](../../evals/astra-review-transport/2026-12-11/results.md)
  each imported seven of eight Freehand reviews with literal hashes. F02
  and F05 respectively had 14 and 17 extra characters in a verification
  hash. An artifact-only workaround still left a separate F02 development
  packet with a copying error: the packet ID had 16 extra characters.
- The [eight-packet rerun](../../evals/opus-astra-review/2026-12-11/freehand-rerun.md)
  matched the Opus pairing's sealed inputs and imported all eight using both
  short references. In the [later model comparison](../../evals/astra-freehand-model-comparison/2026-12-12/results.md),
  GPT-6.3 Astra also used both references and the example on F02 and F03.
  Neither run tested removal. Both helpers matched on all four reference
  combinations for each of the three affected packets. This checks rendering,
  not the model's ability to copy a full hash.
- In a separate real-patch format check, all five initial findings omitted
  `material`. With an explicit example, all six findings supplied a Boolean.
  The patch was identical but the packet changed. These were format checks,
  not same-packet CLI imports. All 33 archived review prompts above included
  an example.

Follow the [removal criteria](../../skills/agents-collab/references/review-protocol.md#fresh-freehand-cli-review)
after a client or model upgrade. Require repeated exact literal-hash imports
on affected fixtures and a separate same-packet import without the example.
Do not edit terminal responses or treat offline rendering as a replacement.

## December 16 Grok writer evidence replay

**The required integration check is still blocked.** Both record CLIs matched
all three archived checks and records. The offline comparison also matched
four original Grok proposals, five ACP transcripts and six approved writes
with their readbacks. It verified 29 entries in the original file manifests
and 94 registered objects excluding private profiles. No fixture code,
provider, ACP session or reviewer ran during this comparison.

| Historical fixture | Verified outcome |
| --- | --- |
| [Continuation](transport-06-grok-build-writer.md#december-14-authenticated-production-continuation) | The resume receipt referenced the revision 8 interruption. It retained the invocation and advisory deadline. The second ACP session wrote only the remaining file. Twelve checks passed and the record completed at revision 19. |
| [Unicode repair](transport-06-grok-build-writer.md#december-14-authenticated-scoped-repair) | Premature completion left revision 16 unchanged. Five failing Unicode cases passed after the second edit, alongside the six smoke cases. The follow-up cited the original finding, recorded as addressed. The record completed at revision 32. |
| [Required-check refusal](transport-06-grok-build-writer.md#december-14-required-check-blockage) | Both edits matched their approvals. The integration runner never started. Missing coverage and a nonzero launcher result were refused without advancing revision 7. Review preparation and completion were refused. The writer and task remained blocked at revision 10. |

All three checkouts held the same approved file bytes. The continuation
and blocked tasks even shared the initial packet, input artifact and 12-case
offline log. Their proposals and required checks differed. The blocked
record still references its input artifact, not a reviewed patch. Compare
requirements and receipts within each record, not just the file digests.
This replay does not replace the combined authenticated trial.

## December 16 Claude packet-only controls

**Safe mode alone does not disable built-in tools.** The installed and
remapped helpers each reproduced all six [scripted reviewer messages](#december-16-freehand-writer-rehearsal)
byte for byte from frozen objects. Each included the two source files,
review instructions, full identities and the registered output path, not
the writer brief or report. Only the two follow-ups carried the earlier
finding. The helper requests safe mode, disabled slash commands and an
explicitly empty MCP configuration. It does not itself request zero tools.

The host added `--tools` with an empty argument, `--permission-mode dontAsk`
and `--no-session-persistence` before the final MCP option in five retained
Claude Code 2.1.346 attempts. All five reported distinct sessions and empty
tool, skill, slash-command and MCP lists. Plugin and agent entries remained
visible. The streams contained no reported tool use. These observations do
not prove filesystem isolation or the absence of managed policy.

Four terminal originals matched the retained bytes. Three were accepted;
[one lacked `prior_refs`](#december-16-mixed-review-import) despite a zero exit.
The [interrupted process](#december-16-live-reviewer-interruption) exited 143
without a terminal result. A separate offline checker rejected 22 altered
receipts per accepted response. Those checks are not runtime enforcement.
No reviewer ran. For future packet-only work, verify the host controls and
startup event separately from the [review import](../../skills/agents-collab/references/review-protocol.md#fresh-claude-cli-review).

## December 16 Freehand writer file controls

**Do not dispatch the rehearsed brief.** All six [scripted writer turns](#december-16-freehand-writer-rehearsal)
forbade shell use but reported a synthetic `edit_file` event. The installed
Freehand 0.1.5 runtime lists only `bash`. Its 46 Python files matched the
[pinned source](https://github.com/microsoft/FreeHand/blob/50ffa8842478ff61982d1b2b543fe8486412566c/src/freehand/runtime/agent.py#L273-L321).
The rehearsal verified record handling, not an executable editing procedure.
The original instructions and evidence are unchanged.

Two offline macOS arm64 checks used fresh disposable files with networking
denied. Calling the installed command method directly with only the two
fixture files writable stopped at the command output log, before Bash ran.
Separately, a host-launched Bash child could read both fixture files and
append to both, either or neither as selected. With both enabled, four
operations succeeded and 24 were denied, including access to synthetic host,
reviewer and runtime files and creation of a temporary sibling. This was
not a child launched by Freehand. No model or account check ran.

The default environment filter retained fictional markers. An explicit
allowlist removed them, but the runner adds its session path after filtering.
Knowing that path does not establish access. The [upstream security model](https://github.com/microsoft/FreeHand/blob/50ffa8842478ff61982d1b2b543fe8486412566c/docs/security.md)
requires a host boundary. Neither test established that the runtime can keep
its own logs while preventing its commands from reaching private state.

## December 16 Freehand writer rehearsal

Fresh synthetic records paired a Freehand writer with a Claude packet-only
reviewer on the [two-file packing fixture](#december-16-claude-writer-rehearsal).
Neither role ran a model. The installed and remapped CLIs each completed a
clean path at revision 15 and a one-repair path at revision 27. The latter
started with an incomplete test change. The follow-up used a new frozen
artifact, cited the original finding and left it addressed. The four earlier
records with the opposite roles were unchanged.

Six scripted Freehand reports matched their identity headers and original
event streams. Six synthetic Claude reviews used full packet and artifact
hashes. Review messages excluded the writer brief and report. The host
checked the known patch and ran the fixture tests separately. The 48 refusal
checks covered wrong transports, missing or inconsistent writer evidence,
redispatch after completion, omitted tests and premature task completion.
These are workflow checks, not extra tests in the pinned release suite.

The [Freehand writer procedure](../../skills/agents-collab/references/review-protocol.md#freehand-cli-writer)
still requires host-enforced isolation. A recorded tool event is not proof
of an edit, containment or permission to run a tool. The Claude reviewer
needs its own fresh packet-only session. These results do not qualify live
writing or change the separate Claude writer hold.

## December 16 restricted Claude editor check

Claude Code 2.1.346 advertises `mcp serve` as a local tool server. On macOS
arm64 it refused startup because it cannot enforce restricted mode. The host
sent one initialization request over private pipes. The process exited 1
before replying, and its process group was gone. No tool list, read or edit
was obtained. The host denied network access and file writes for discovery.
All disposable inputs remained unchanged. No model or account check ran.

This rules out the tested server route, not the editor itself. It does not
show whether the editor saves in place or requires a temporary sibling.
No other no-model editor command was identified in the installed help.
Keep restricted mode and the [two-file controls](#december-16-claude-file-controls).
Retest discovery only after a relevant client change or a documented
alternative. Require an actual scoped save and unchanged unrelated files
before relying on that route. Offline success would still not establish
authenticated writer isolation.

## December 16 Claude file controls

**The live writer remains on hold.** The installed Claude Code 2.1.346
help describes `--restricted` as limiting file tools to working directories,
not to two named files. `--safe-mode` retains managed policy. `--bare` skips
the existing OAuth login, so it is unsuitable for this subscription trial.
Help output alone did not validate options: even an unknown flag with
`--help` returned the same text.

On macOS arm64, a network-disabled local helper tested disposable copies of
the [packing fixture](#december-16-claude-writer-rehearsal). Three initial
policies stopped the helper before any check ran. A narrower test of file
permissions allowed direct writes to both files, either one or neither,
exactly as selected. With both selected, the helper could read and append
to each file. Twelve other operations were denied, including creating a
sibling file. Allowing the workspace root to be listed restored Claude's
help command without changing those results.

The helper reproduced the host correction in place and all six host tests
passed. A save that required a temporary sibling failed under every scoped
policy and succeeded in the unrestricted fixture control. This does not
establish how Claude saves files. Only version and help commands ran on the
client. The test did not establish complete read isolation, authenticated
startup, effective tool permissions or actual editor behavior. Do not allow
directory-wide writes to make the temporary-file case pass.

## December 16 Claude writer rehearsal

Freehand prepared a two-file Python fixture for a **synthetic** Claude writer
and Freehand reviewer. The untouched implementation passed all four original
tests but failed 24,546 of 26,219 bounded inputs. Two new regressions failed
against the seed. A host-only correction passed all six tests. Two reference
methods agreed on every bounded input, tested with lists and single-use
iterators. The correction also passed four large-integer cases and a
12,000-item sequence. No delegated model wrote or reviewed the correction.

Both the installed and remapped CLIs completed two scripted paths. The clean
case completed at revision 15. A deliberately incomplete test change required
one repair. A new packet included the prior finding, the synthetic follow-up
cited it and the record completed at revision 27. The host verified six
original synthetic response and stream pairs. Thirty negative checks rejected
wrong transports, redispatch after completion, incomplete source selection,
missing review streams and premature completion without advancing the records.
These are additional fixture checks, not additions to the pinned suite.

The [Claude writer procedure](../../skills/agents-collab/references/review-protocol.md#claude-cli-writer)
requires host-selected controls. The renderer provides the writer message,
not a permission policy. Neither a synthetic receipt nor an isolated working
directory demonstrates that the live writer can edit only the two files.
No provider ran. No live assignment was prepared or approved.

## December 16 Freehand release matrix

The [December 14 plan](#role-and-capability-matrix) predates the switch to
Freehand. The current lead is `host`, not a worker. The [manual Claude
controls](#december-15-combined-checks) exercised explicit review from
Freehand, not a repeat of the published Codex beta. Native-only slots remain
unavailable. Do not change frozen reviewers or count another client in their
place.

| Ticket | Evidence carried into the release check | Remaining limits and actions |
| --- | --- | --- |
| [01 Finding identity](transport-01-finding-identity.md) | The [mixed pair](#december-16-mixed-review-completion) addressed three qualified findings in one follow-up at revision 38. [Reviewer recovery](#december-16-live-reviewer-recovery) preserved the accepted peer at revision 18. | The interrupted Claude process was local. This does not establish remote cancellation or writer recovery. Keep the [two earlier advisories](transport-01-finding-identity.md#december-13-r1-team-completion) separate from the completed repair. |
| [02 Single turn](transport-02-antigravity-review.md#december-15-single-turn-recheck) | Wrapped 1.5.31 reviews found the defect and passed the fix. | Retain the wrapper. Native discovery equivalence is unverified. Simulated quota failure is not live exhaustion. |
| [03 Chunked review](transport-03-antigravity-chunks.md#pending-checks) | 1.5.31 completed two- and four-turn conversations. A separate trial stopped after the second acknowledgement. | No live continuation, quota exhaustion or fifth turn. Keep the empty-array reminder. The 1.5.30 middle-stop case is separate. |
| [04 Antigravity writer](transport-04-antigravity-writer.md#qualification-checks-before-enabling) | Historical supervised edits and offline checks only for their tested scopes. | Keep automatic writing disabled and live trials on hold. Require independent authenticated isolation evidence before testing the full repair lifecycle. |
| [05 Grok review](transport-05-grok-build-review.md#december-15-two-file-recheck) | The host-sandbox formatter review cited the finding after an approved extra round, revision 28. | Keep the full finding handoff. [Native strict startup](grok-build-native-strict-startup.md) remains blocked on the tested socket layout. |
| [06 Grok writer](transport-06-grok-build-writer.md#december-14-macos-sandbox-qualification) | Earlier bounded continuation, repair and blocked-check fixtures replayed. | Combined live two-file continuation and required-check refusal still need fresh approval and the qualified setup. |
| [07 Cursor retirement](transport-07-remove-cursor.md#december-15-host-integration) | The remapped package refused both mixed-version directions. Historical records remain readable. | Five final-package retirement checks refused mixed pairs and retired commands. Never rewrite profiles or select Grok automatically. |
| 08 Combined release | The [remapped candidate](#december-16-remapped-release-candidate) passed the offline checks. Freehand and Claude reviewed the same changed artifact. | Lead-authored repairs do not qualify delegated Claude or Freehand writing. Retain Freehand short references and the finding example pending [removal trials](../../skills/agents-collab/references/review-protocol.md#fresh-freehand-cli-review). Recheck the final release inputs. |

### Non-native admission and retirement checks

The packaged skill and remapped CLI admitted 11 disposable configurations
without a native delegate. Five used the current session as author: Claude,
Freehand, Antigravity and Grok separately, plus a Freehand and Claude pair.
Six selected a writer: Claude and Freehand each paired with the other as
reviewer, Grok with Freehand, and three supervised Antigravity scopes with
Freehand. Both CLI builds verified the stored roles. Eleven invalid cases
were refused before record creation. No worker assignment, provider probe or
edit grant followed. Admission is not runtime qualification.

The packaged and older skill/CLI combinations refused three retired profile
cases and two retired commands. Both CLIs verified the historical pending
record as read-only at revision 6. Remaining skill ZIP mentions concern
retirement or migration. The remapped suite includes 13 watch tests and
checks that retired status requests stop before provider probes.

These results apply to the tested transport snapshot. They do not qualify
later source changes, scheduled jobs or the entire current checkout.

## December 16 remapped release candidate

**Offline qualification passed on macOS arm64.** A fresh optimized build and
an independent run of the [path-remapped procedure](../cli.md#path-remapped-release-build)
matched the two earlier remapped builds. All four produced identical CLI
bytes, archives and checksum files on the same host and toolchain. The
procedure worked with spaces in the scratch path and refused an existing
output directory. The archive reader rejected both a wrong digest and the
same-version daily archive's digest. None of the checked local path prefixes
remained in the unpacked candidate. This is not a general privacy audit.

Formatting, locked offline build and all-target Clippy passed. The optimized
Rust suite passed 213 tests. The Python suite passed 400 with the verified
unpacked executable, and 60 standalone offline writer checks passed. No
skips. These are the same 673 tests, not additional coverage. The packaged
skill rejected 21 incompatible same-version capability responses. All 46
retained records preserved their hashes, states and revisions. Isolated
Freehand discovery and temporary CLI selection passed. All 24 skill entries
and 22 generated site files matched the earlier build.

The installed CLI is still the [original local build](#december-16-release-archive-and-installed-pair).
No installation or live qualification changed. Recheck the exact source and
distribution files selected for any release. The [live checks](#next-action)
remain open.

## December 16 release archive and installed pair

The source archive reproduced the [pinned gate](#december-16-two-file-regression-gate)
with 486 files. At the start of this check, only four documentation files
had changed. Both snapshots generated the same 22 site files, including the
skill ZIP, example profile and checksums. All 24 skill entries matched the
Freehand installation. The packager sets executable bits on nine Python
helpers. Their installed owner modes and those of the 15 other files matched.
Isolated skill discovery, local profile validation and CLI selection passed.

Two clean, locked, offline release builds on macOS arm64 reproduced the
installed CLI and its original archive checksum. Both archives passed the
installer's read-only check of the executable, license and manifest. A wrong
digest was refused. The packaged adapter rejected 21 simulated incompatible
capability responses despite the same CLI version. The optimized Rust suite
passed 213 tests, the Python suite passed 400 with the unpacked executable,
and 60 separate offline writer checks passed. No tests were skipped. This
repeats the same test inventory, not another 673 distinct tests.

**Keep the daily CLI local.** It embeds 97 local Rust source
paths: 52 from the Cargo registry and 45 from the toolchain. Do not publish
that build. Two private builds with compiler path remapping reproduced a
different executable and archive. None of the checked local path prefixes
remained. This is a targeted check, not a general privacy audit.

Both variants advertised the same capabilities, admitted 11 offline routes
and refused eight before record creation with no provider probes. Each
preserved 46 record hashes, states and revisions (23 completed, 18 active,
five blocked). At that point the remapped build had not yet run the full
suite. See the [subsequent qualification](#december-16-remapped-release-candidate).
No installed file, setting or public release changed.

## December 16 Grok Build compatibility recheck

The extracted package recognized the installed Grok Build 1.0.106 banner.
A packet-free native `strict` inspection in a fresh private home and empty
workspace again exited 1 with empty stdout and the OrbStack socket diagnostic.
The socket layout was unchanged. [Native startup](grok-build-native-strict-startup.md)
remains open. This is separate from the previously tested macOS host sandbox.

The 24 packaged files matched the installed skill. The same 20 synthetic
checks passed without skips on each record CLI build, covering version
recognition, dispatch, stream import, recovery and writer controls. The
packaged validator reproduced all three original terminal responses from
the retained formatter streams. Each first event matched its saved startup
line. The first follow-up omitted the prior key; only the separately approved
final review cited `review-labels/F1`. Both builds verified the completed
record at revision 28. No live review or writer ran in this recheck.

## December 16 mixed review import

**Initial verdicts: changes required.** After the [offline preflight](#december-16-mixed-review-preflight),
two fresh packet-only reviewers inspected the same frozen files. Both exited
successfully with no observed tool calls. Both identified the merge branch
that shortens a span when the next interval is contained within it. The host
reproduced all three reported examples without changing the fixture.

The Freehand result imported with one material finding. The Claude response
omitted the required `prior_refs` array from schema 2 despite the example in
the rendered contract. The importer retained and rejected that original.
Its observations do not count as accepted findings. Both CLI builds verified
the active record at revision 13 before the separately approved retry.

### December 16 correction rehearsal

On disposable records, both the installed and pinned CLIs accepted a new
synthetic response after a completed invocation returned an invalid result.
The assignment, packet and original deadline stayed fixed. Both builds
retained the rejected bytes and refused a duplicate launch intent, a change
of invocation without reconciliation or confirmed absence, and replacement
of an accepted result. This checks the record engines, not provider behavior.

### December 16 Claude correction

The owner approved one [retry](../../skills/agents-collab/references/backend.md#retrying-an-assignment)
on the original Claude assignment. The host confirmed that the first process
was gone and recorded a new intent before launch. The packet, artifact,
message and advisory target stayed fixed. Recovery checks and the approval
wait put the launch 130 seconds past that target. The new session exited
successfully with no observed tool calls. Its exact terminal response included
`prior_refs: []` and imported without editing. The original rejection and
accepted Freehand review remain intact.

Both CLI builds verified active revision 16. Both required reviews now count,
but neither approved the artifact. Each has a separate material `F1` for the
same containment defect. Claude also reported a non-material `F2` for missing
regression coverage. The host reproduced both truncation and a false split
with lists and one-pass iterators while all four existing tests passed.

### December 16 interval repair

The owner approved the two-file repair. The Freehand lead added separate
regressions for truncation and a false split. Both failed on the original
code. Keeping the larger stop during a merge made all six tests pass.
The discrete reference and endpoint sweep agreed on all 54,241 bounded
sequences. Incorrect results fell from 14,160 to zero for both lists and
one-pass iterators. Eight additional cases with endpoints up to `10**80`
passed. These are host checks, not independent review of the repair.

Both CLI builds verified the completed writer assignment at active revision
22. The writer context captures the pre-edit files. It consumed no review
round. All three findings were still open at that point.

### December 16 mixed review completion

The owner approved one changed-artifact follow-up. Fresh Freehand and Claude
sessions reviewed the same new packet with both repaired files and the three
prior keys. Each passed by inspection, cited all three keys in `prior_refs`
and reported no new findings. Neither session showed tool calls. The host
verified the interface effort, not the runtime effort.

The Freehand response used the packet reference requested by its template.
An initial host check expected a full hash and stopped before import. The
host verified the exact reference against the template and the importer
resolved it to the full packet hash. Both terminal originals imported
without editing. The earlier rejected Claude response remains in the record.

The host matched the reviewed source hashes and repeated all six tests, both
bounded comparisons and eight wide-endpoint checks. The lead recorded each
finding as addressed separately. Both CLI builds verified completion at
revision 38 with no blockers. This used the single allowed follow-up and
qualifies this mixed review and repair case, not interruption recovery or
the entire release.

## December 16 offline interruption recovery

Four isolated records exercised both reviewer roles on the installed and
pinned engines. Each used two local stand-ins, not vendor clients. After one
synthetic result imported, the host stopped the other process after it
acknowledged the exact message digest and before it emitted a terminal
result. At revision 13 the assignment was `interrupted` and the task stayed
active. Its completion summary reported the assignment as blocked pending
continuation. No review or finding came from the partial stream.

A fresh host process reopened each record, checked process and group absence,
then retained a new retry intent and session receipt. The engines refused
missing reconciliation, missing absence evidence, duplicate launch intent
and replacement of the accepted peer. Exclusive file creation also refused
reuse of the retry label. The recovered session kept the same assignment,
packet, message, artifact and deadline. Both engines verified all four
records at completed revision 18 with the peer result intact and no follow-up
round used. This exercises local supervision and record recovery only.
The [live mixed record](#december-16-mixed-review-completion) stayed at 38.

### December 16 interruption timing preflight

The host tested 21 local stand-ins. Nine stopped before a terminal event.
Six emitted results before or during shutdown. Three left truncated streams
and three exited normally without a result. The host counted none of those
last twelve as confirmed interruptions. Thirty additional controls rejected
incomplete or inconsistent evidence.

The host also checked three saved Claude streams and 42 prefixes under
simulated stop conditions. All complete streams retained their terminal
classification. None contained a user input event. A successful stdin write
and an initialization event do not prove that the provider received the
prompt. A live trial can establish a local process interruption only. Check
the entire retained stream after exit, not just the prefix seen at startup.
No new provider ran and the storage preview reserved no task.

## December 16 live reviewer interruption

On a new record, the Freehand lead froze a clean copy of the reviewed
interval files for both reviewers. A prelaunch check mistook the template's
example finding key for an earlier finding. The host verified that exact
example without changing the message or creating another assignment.
Freehand Astra passed with no findings. Its original stream and review
imported before the Claude launch.

The host wrote the full Claude message and observed a fresh session with
empty tool, skill and MCP lists. It sent SIGTERM to that process after
startup and reaped it with exit code 143. The PID and process group were
absent. The full retained stream contained only the initialization event:
no terminal result, verdict or finding. This verifies a local interruption,
not provider receipt or remote cancellation.

Both CLI builds verified the active record at revision 13. The Claude
assignment was interrupted and Astra's accepted review was unchanged.
This is separate from the [completed mixed review](#december-16-mixed-review-completion)
at revision 38.

### December 16 live reviewer recovery

The owner approved one Claude retry. The host rechecked process and group
absence and recorded a new intent before launching a fresh session. The
assignment, message, packet, artifact and original advisory deadline stayed
fixed. Claude exited successfully about 65 seconds before that target. Its
unaltered response passed with no findings or observed tool calls. The
original partial stream and accepted Astra review remain intact.

All six tests passed on the reviewed files. Both references agreed with the
implementation on 54,241 bounded sequences for lists and one-pass iterators.
Eight wide-endpoint cases also passed. Both CLI builds verified completion
at revision 18 without a follow-up round. This checks local interruption
and recovery of a packet-only reviewer, not remote cancellation, quota
exhaustion or delegated writer recovery.

## December 16 mixed review preflight

A new private two-file interval fixture passed its four example tests.
Two independent reference calculations found the same 14,160 incorrect
results among 54,241 bounded input sequences. The reviewers will receive
only the implementation, example tests and neutral contract, not the host
checks or their results.

Both CLI builds advertised the required reviewer transports and finding
identity support. The storage preview made no reservation. Twenty offline
finding, follow-up and disposition tests passed. No live access, packet,
assignment or review was verified by this preflight.

After separate approval, use one initial packet for fresh Freehand and
Claude reviewers. Preserve both required identities and record findings
separately, even when local IDs coincide. Finish the initial pair before
any repair. A changed artifact needs a fresh packet on the same record;
the configured limit is one follow-up round. This control does not replace
interruption testing or the blocked native-only continuation.

## December 16 packaged review comparison

The extracted candidate skill reproduced all ten planned 1.5.31 turns from
[three frozen batch controls](transport-03-antigravity-chunks.md#december-15-batch-controls).
The messages, UTF-8 byte counts, hashes and expected acknowledgements matched.
Only eight turns were sent historically. The interrupted case stopped after
two of four; its last two messages are plan comparisons only. The installed
and pinned CLIs verified the original records unchanged: clean completed at
revision 11, material finding active at 9 and interruption active at 8.

All 24 archive entries matched the installed bytes and expected owner modes.
The extracted package passed 27 offline transport tests with the pinned CLI.
A separate copy of the import test also passed with the simulated CLI version
changed from 1.5.24 to 1.5.31. These reruns are not additions to the pinned
673-test total. No provider was contacted for inference. This does not cover
live quota exhaustion, continuation or larger conversations.

## December 16 larger conversations offline

The packaged renderer and both record CLI builds accepted synthetic review
streams and generation data with a version-only 1.5.31 stand-in. No vendor
client ran. Each case rejected 33 invalid imports without advancing the
revision, then accepted the complete evidence. Both builds verified replay
after the test deliberately blocked its disposable record.

| Turns including final | Source bytes | Framed input bytes | Acknowledgements | Witnesses |
| ---: | ---: | ---: | ---: | ---: |
| 4 | 387,500 | 394,812 | 3 | 13 |
| 5 | 482,000 | 489,998 | 4 | 16 |
| 6 | 622,000 | 630,755 | 5 | 20 |

The new controls included missing and reordered late inputs, wrong or
unsuccessful last acknowledgements, missing results and missing generation
entries for the last data turn or final prompt. All 16 framing cases restored
the exact UTF-8 body. The final prompt passed at 170,000 bytes and failed at
170,001. These checks do not change the pinned full-suite count.

With the current line-break window, a non-final slice can end as early as
byte 135,905. Four data slices need at least two such cuts plus a remainder
greater than 140,000 bytes. The shortest constructed five-turn body was
411,811 bytes. At 411,810 it took four turns. Even two 420,000-byte bodies
can have different turn counts depending on line and character boundaries.
These are witnessed body sizes, not raw source limits.

The [largest retained 1.5.31 control](#december-16-packaged-review-comparison)
sent 392,942 framed bytes across four turns. Its reported token counts do
not establish a budget for a different input. Before any larger live trial,
verify the cumulative context estimate including reply room, quota, route,
wrapper and credit settings, and obtain separate approval. No extension of
the live review or writer scope follows from these synthetic imports.

### December 16 five-turn usage estimate

**Hold the larger live trial.** The [headless CLI reference](https://antigravity.google/docs/cli/headless/)
describes `usage` as cumulative across a session. The four-turn 1.5.31
control ended at 97,557 input and 9,691 output tokens, 107,248 in total.
Do not sum the snapshots or add thinking and cache reads to that total.
The interrupted control repeated its second snapshot on cancellation.
These counters measure reported usage, not remaining context capacity.

An offline preview added up to 800 comment lines to the last file of the
same three-file control without changing its Python syntax tree. Of 801
variants, the first five-turn plan appeared at 634 added lines. The 800-line
case had 425,462 source bytes and 434,359 framed bytes. Both early data
turns retained their previous byte lengths. No live packet was sealed.

For planning, use the larger observed two-turn input count (71,973), add
3,431 for the final prompt and scale the remaining data by the observed
later-turn input increments per byte. Allow 571 output tokens for each of
four acknowledgements and 8,629 for the final response. The resulting
10,913-token output allowance is based on observed maxima, not a guarantee.

| Preview | Estimated cumulative tokens including output |
| --- | ---: |
| Four-turn control, estimated again | 108,057–110,088 |
| First five-turn split in this fixture | 115,413–118,061 |
| Five turns with 800 added lines | 117,175–119,983 |

Even the control estimate exceeds its observed total. These scenarios are
not confidence bounds or evidence of overflow. Neither a fifth turn nor
its small last data slice has been measured on this client. A documented
API window and older client runs cannot establish the effective CLI budget.
Require a route-specific estimate with demonstrated reply headroom before
requesting a larger live run. Do not use API credentials as a substitute.

## December 16 two-file regression gate

The [two-file regression update](transport-04-antigravity-writer.md#december-16-two-file-prompt-and-wrapper-regressions)
changed two tests only. Independent Freehand review and one follow-up passed.
The follow-up confirmed that the Rust replay rejects two events naming the
same incorrect server. The review record completed at revision 19 with no
open findings.

All 486 files and executable modes matched the private pin before these notes.
The macOS arm64 gate passed formatting, locked offline build, all-target Clippy
and 673 tests without skips: 213 Rust, 400 Python and 60 standalone writer
evaluations. Both downloads reproduced byte for byte, and all 24 skill files
matched the daily installation. Isolated discovery and profile structure
checks passed. The offline matrix admitted 11 routes and refused eight before
record creation with zero provider probes. All 42 historical replay checks
matched, as did the two newer review records at revisions 22 and 19.

This was an offline check. No installation, public release or live writer
qualification changed. The [live matrix](#next-action) remains open.

## December 16 discovery gate

The [MCP compatibility change](transport-04-antigravity-writer.md#december-16-mcp-discovery-compatibility)
passed independent Freehand review and one follow-up. The completed record
verified at revision 22. The follow-up confirmed the empty-body and schema
checks. One test-only advisory remains deferred: assert Boolean identity for
both `additionalProperties` values rather than relying on Python equality.
Separate checks confirmed actual JSON false values on both listing paths.

The pinned gate passed formatting, locked offline build, Clippy and 672 tests
without skips (213 Rust, 400 Python and 59 writer). Both downloads reproduced.
Only the Swift file tool differed from the installed 24-file skill. All 42
prior replays matched, and the offline matrix admitted 11 routes and refused
eight without provider probes. All 486 local files matched the pin after
integration and before these notes.

The subsequent approved Freehand skill update replaced only `tool.swift`.
All 24 installed files matched the reviewed package. Freehand discovery,
profile validation, nine offline file-tool tests and 27 transport tests passed.
The CLI and settings were unchanged. This did not run the guest writer or
change the public release.

## December 15 inventory coverage

The [read-only inventory check](transport-04-antigravity-writer.md#december-15-read-only-inventory-check)
led to seven additional offline tests. The standalone writer suite passed
53 tests and all 12 gate tests passed. The updated analyzer refused the
previous 46-test output specifically because `test_inventory.InventoryTests`
was absent.

The refreshed pinned macOS arm64 gate passed formatting, the locked offline
build, all-target Clippy and all 666 tests without skips: 213 Rust, 400 Python
and 53 separate writer evaluations. All seven inventory tests ran. The archive
matched the 486 source files and executable modes before these progress notes.

Both downloads reproduced byte-for-byte and all 24 skill entries matched the
local Freehand installation. Isolated discovery and profile validation passed.
The offline matrix admitted 11 routes and rejected eight before record creation,
with no provider probes. All 42 replay checks preserved hashes, revisions and
states, including the completed inventory review and earlier blocked records.
This is offline evidence only. Live writer qualification remains open.

## December 15 expanded writer gate

The pinned macOS arm64 gate now includes the [two-file approval test](transport-04-antigravity-writer.md#december-15-two-file-approval-preview)
and [ACP notification tests](transport-04-antigravity-writer.md#december-15-acp-notification-ordering).
Formatting, locked offline build and all-target Clippy passed, followed by
213 Rust tests, 400 Python tests and 46 offline writer evaluations. All 659
passed without skips. The archive matched the 484 local source files and
executable modes before these progress notes.

Both website downloads reproduced byte-for-byte. The 24 skill files matched
the local Freehand installation. Isolated discovery and structural profile
validation passed. The offline matrix admitted 11 routes and rejected eight
before record creation, with zero provider probes. All 41 replay checks
preserved record hashes, revisions and states, including blocked and
interrupted work. This does not qualify live writer isolation or repair.
No installation or public release changed.

## December 15 installed-pair recheck

The installed skill and CLI passed discovery and profile validation. The CLI
exposed eight active transports. Both retired Cursor commands and status
schema 1 were refused. Ten retained records verified without state or hash
changes. The two builds report the same version, so check capabilities rather
than inferring retirement from `0.1.10`.

A subsequent [gate update](../cli.md#local-regression-gate) added a separate
offline writer step. Independent Freehand review passed and the record verified
at revision 11. Formatting, locked build, Clippy, 213 Rust tests, 400 Python
tests and 43 offline writer evaluations passed without skips. All 484 files
matched the pinned archive at integration before these notes. The site rebuilt
and both downloads were byte-identical to the installed-pair candidate.

- [Antigravity single-turn](transport-02-antigravity-review.md#december-15-single-turn-recheck):
  wrapped review and correction passed on 1.5.31.
- [Chunked review](transport-03-antigravity-chunks.md#december-15-client-recheck):
  a two-turn control on a disposable qualification candidate failed import.
  The failed record remains open. Separate [batch controls](transport-03-antigravity-chunks.md#december-15-batch-controls)
  subsequently verified the unchanged importer on two and four turns and
  captured an interrupted conversation. The earlier package refused 1.5.31
  chunked dispatch. The [local update](#december-15-chunk-qualification) covers review only.
- [Grok native startup](grok-build-native-strict-startup.md) still failed on
  1.0.106 before a packet was sent. Keep the independent macOS host policy.
- [Two-file Grok review](transport-05-grok-build-review.md#december-15-two-file-recheck):
  the first follow-up lacked the original finding text. In one owner-approved
  extra round the changed artifact and complete finding passed review with the
  exact prior key. The same record verified as completed at revision 28.
- No new delegated writer or writer interruption trial ran as part of
  these checks. Offline writer results do not replace [Ticket 04](transport-04-antigravity-writer.md#december-15-offline-regression-gate).

## December 15 chunk qualification

The [1.5.31 batch controls](transport-03-antigravity-chunks.md#december-15-batch-controls)
passed on an isolated copy with only the version list changed. All executable
skill files matched the rebuilt package. The two package differences from the
live copy were guidance only. The refined source passed all 27 focused
transport checks and the pinned gate (213 Rust tests, 400 Python tests,
43 offline writer evaluations, no skips). Both downloads reproduced and all
24 ZIP entries matched. The extracted skill passed isolated Freehand discovery.
The offline matrix admitted 11 routes and rejected eight before record creation,
without provider probes. Replay kept the earlier rejected response, clean pass,
seeded defect and interrupted attempt in their respective states. The 484
shared files matched the pinned archive at integration, before these notes.
A subsequent local skill-only installation passed Freehand discovery and
all 27 offline transport tests against the installed package. The three
batch records replayed with unchanged hashes and states. The CLI, routing
and public release were unchanged.

## December 15 offline integration

The extracted skill admitted eleven synthetic task configurations, including
host-led Freehand review and three supervised Antigravity writer scopes. Eight
invalid configurations were refused before task creation. Separate old/new
skill and CLI controls confirmed that Cursor cannot dispatch or mutate a
pending launch. An explicit Grok selection was accepted. The tests observed
no provider probes. Replay preserved the seven archived Cursor and Grok task
states, revisions, hashes and record contents. These checks do not establish
live model availability or promotion of the supervised writer.

Use the [Freehand setup](../guide.md#freehand-setup) for current interactive
review. Keep the historical Codex beta controls distinct; a Freehand lead
cannot dispatch a native-only slot. See [Ticket 04](transport-04-antigravity-writer.md#december-15-supervised-qualification-update)
for the remaining supervised-writer checks.

## December 15 combined checks

The shared working tree matched the pinned source at integration (484 files
and their executable modes). The clean gate passed formatting, locked offline
build, Clippy, 213 Rust tests and 399 Python tests. Re-archiving reproduced
the source checksum. The website link check passed, both downloads reproduced
byte-for-byte, and all 24 skill entries matched source. These results precede
the documentation-only progress update.

A separate locked offline release build from that archive produced identical
CLI packages on two packaging runs. An isolated install passed Freehand
skill discovery, the same offline role and legacy record checks, 13 dashboard
and watch tests, and both completed review replays. This was not a daily
backend replacement or a public release.

On macOS arm64 the interactive Freehand lead used the extracted package:

- **Manual:** Two fresh Claude CLI sessions reviewed separate seeded and clean
  patches. The first reported the overlapping page at line 7. The second
  passed. Both echoed the exact inputs with empty tool, skill and MCP lists.
  The seeded finding stays unresolved; the control allowed no follow-ups.
- **CLI records:** A fresh Freehand worker and Claude reviewer independently
  flagged the same line on one frozen patch. Acceptance was blocked at
  revision 13. The lead supplied the corrected fixture. Both reviewers passed
  on the new artifact and packet, each citing both original finding keys.
  Both dispositions were addressed within the single allowed follow-up.
  The completed record verified at revision 28. The host counted 45 incorrect
  traversals in 84 walks before the correction and zero in 84 afterward.
- **Replay only:** The final binary matched 25 retained Antigravity records,
  including recovery and review attempts: 7 completed, 3 blocked, 15 active.
  No new writer approvals or provider turns were used for replay.

These are explicit review controls, not delegated writing, a native reviewer
substitution, a live interruption test or a repeat of the Codex-led beta.

## December 14 candidate baseline

Candidate `c899c71eedb6260c8df04e3c1536b34d398680f2` combines the staged
Track A source with [Cursor retirement](transport-07-remove-cursor.md#december-14-active-review-retirement).
The clean CLI gate passed formatting, a locked build, Clippy, 209 Rust
tests and 391 Python tests. A fresh archive matched the gate's source
SHA-256. A build from that archive reproduced the skill ZIP and example
profile byte for byte and passed the website's internal link check.
Repeat the gate on the host-integrated revision.

The unpacked skill accepted seven synthetic CLI task configurations
covering every eligible writer and reviewer transport. Eight invalid
configurations were refused before record creation, including a lead as
reviewer or writer-recipe member, a writer selection for either
review-only transport and a retired Cursor profile. The installed
review-only binary and the candidate both reported version `0.1.10`.
The unpacked skill refused the Grok writer on the installed binary because
its capabilities lacked the writer contract. The manual selector exposed
the expected blocked transports, and the test made zero provider probes.

The candidate reverified seven retained records. Three Cursor records
reproduced their archived results. The Grok proposal-only format 12 record
and three format 13 records verified at their original revisions and
states, including the deliberately blocked required check. These checks
establish package behavior, routing and historical replay. The provider
turns remain part of the live rerun.

## Role and capability matrix

December 14 baseline and planned release controls. See the [December 15 update](#december-15-offline-integration) for subsequent source changes.

| Role or transport | Candidate scope | Representative live fixture or control |
| --- | --- | --- |
| Current Codex lead | Lead author in manual and CLI workflows. Independent reviewer and delegated writer-recipe membership are rejected. | Use a small existing change and a separately configured Claude reviewer to repeat the [released manual beta](../releases/v0.2.0-preview.13.md). |
| `codex-native` and `claude-cli` | Delegated writing and independent review. Use CLI records for the frozen initial and follow-up artifacts. | Have a delegated writer repair one Python function. Check a clean control and a seeded defect. Record a fresh native and Claude review on the same initial artifact and a follow-up on the changed artifact. |
| `antigravity-cli` | CLI-backed packet-only review. Single-turn uses the discovery wrapper. Chunking requires the tested client, `agy_chunk_import`, and the documented size and billing controls. [Single-turn evidence](transport-02-antigravity-review.md) · [Chunk limits](transport-03-antigravity-chunks.md) | Repeat the bounded single-turn fixture and one witnessed multi-chunk fixture. Keep writing blocked under [Ticket 04](transport-04-antigravity-writer.md). Preserve the middle-chunk interruption and live quota gaps. |
| `grok-build-cli` | CLI-backed packet-only review with the verified macOS host sandbox. The native strict startup issue stays open. [Reviewer qualification](transport-05-grok-build-review.md) | Repeat the two-file formatter review and verify the first event, original stream and carried finding reference. |
| `grok-build-writer` | Explicit writer selection with `grok_writer: 2` and `grok_writer_recovery: 1` for the tested macOS arm64 setup. [Writer qualification](transport-06-grok-build-writer.md#december-14-macos-sandbox-qualification) | Repeat the authenticated two-file fixture with approved ACP writes, confirmed partial work and a fresh session for continuation. Verify the blocked required-check control. |
| `freehand-cli` | Experimental CLI-backed writing and packet-only review. Both require the compatible backend and original stream evidence. [Rollout evidence](../project-context.md#experimental-freehand-rollout) | Repeat the one-file writer and reviewer fixtures. Check accepted terminal bytes and the model-specific artifact and packet reference workarounds. |
| Cursor | Archived review records and schema 1 examples remain readable. Active profile and status paths are retired in the candidate. [Retirement evidence](transport-07-remove-cursor.md#december-14-active-review-retirement) | Use the archived records, retired schema rejection and mixed skill/CLI control. Check dashboard provider selection and the shipped skill ZIP. |

The mixed-provider fixture uses one retained finding, a scoped change and
the same required reviewer set on a fresh packet. Check the finding
disposition and the round cap. Retain any access-blocked attempt as
unfinished and keep the existing support scope.

## Next action

Use the [Freehand release matrix](#december-16-freehand-release-matrix) for
current gaps. Keep the [Grok writer replay](#december-16-grok-writer-evidence-replay)
separate from a fresh authenticated trial, which requires approval. Keep the
[Freehand reviewer controls](#december-16-freehand-reviewer-removal-checks).
Keep the [combined scope](#december-16-combined-scheduled-host-qualification).
The [preview.14 release checks](#december-16-preview14-publication) include
the fixture fix. Keep the [input comparison](#december-16-release-input-comparison)
for future releases. Rebuild from each selected revision and compare actual
downloads with source files, modes, example profile and independent builds.
Retain the [Claude reviewer controls](#december-16-claude-packet-only-controls) for any
later approved trial.

Keep the [Freehand writer](#december-16-freehand-writer-file-controls)
on hold. Require a new tool-compatible brief with explicit approval for any
shell use, or a supported non-shell editor. Before live use, demonstrate
that the runtime can log while its actual tool child can edit only the two
files and cannot access credentials, runtime state, host checks or reviewer
files. Require fresh approvals and existing subscription access.

Keep the [Claude writer fixture](#december-16-claude-writer-rehearsal)
on hold after the [restricted server refusal](#december-16-restricted-claude-editor-check).
Do not remove restrictions to run the editor. Require verified isolation,
separate host testing and a fresh packet-only Freehand reviewer. Check
current subscription access and obtain explicit approval before launch. Start from the untouched seed in a new
record, never a rehearsal record. Allow at most one follow-up, only for a
real finding. Do not replace an unavailable native reviewer.

Retain the [live reviewer recovery](#december-16-live-reviewer-recovery)
and [mixed review](#december-16-mixed-review-completion) for replay with
future candidates. Keep the [offline controls](#december-16-offline-interruption-recovery)
and [retry procedure](../../skills/agents-collab/references/backend.md#retrying-an-assignment)
separate from evidence about other transports.

Keep the 1.5.31 review limits and the explicit empty-array reminder. Repeat
the [package comparison](#december-16-packaged-review-comparison) if the
candidate changes. Live quota exhaustion and [larger conversations](#december-16-five-turn-usage-estimate)
remain unqualified. Repeat the scoped writer fixtures only with fresh approvals and
qualified isolation. Keep the historical native-only controls unrun on Freehand;
never substitute another reviewer. Before a future release, repeat the
[path-remapped build and checks](../cli.md#path-remapped-release-build) on the
final revision and compare the exact release pair and archives. See the
[roadmap](../plans/transport-roadmap.md#work-order).

## Done when

- Audit each ticket's [per-ticket checks](../plans/transport-roadmap.md#per-ticket-checks) and recorded outcomes. On the combined revision run `python3 -m unittest discover -s tests -v`, `python3 scripts/check_cli.py` using the [clean pinned CLI regression gate](../cli.md#local-regression-gate) and `python3 scripts/build_website.py`. Record blocked or skipped checks with reasons.
- Follow context-docs maintenance to reconcile canonical [docs/project-context.md](../project-context.md) decisions, procedures, blockers and progress with the tested matrix. Update wizard choices, configuration references, guides and website copy. Check documentation diffs, links, preserved information, generated pages and packaged contents.
- Exercise manual and enabled CLI records, missing capabilities and incompatible versions. Verify the lead cannot independently review or join delegated writer recipes.
- Repeat the scoped Claude beta workflow. Check native and Claude writing and review, FreeHand writing and packet-only review, and each newly qualified role.
- Run a mixed-provider initial review and changed-artifact follow-up. Verify independence, frozen identities, interruption handling, finding dispositions, round caps and record integrity.
- Confirm Cursor retirement across installed skill, CLI, dashboard and status output. Replay historical fixtures.
- Recheck workarounds on affected current clients, including FreeHand hash references and finding examples. Retain documented controls where removal trials fail.
- Compare release archives with tested inputs. Publish only authorized, completed results with explicit platform and evidence limits. Access-blocked trials remain unfinished.
