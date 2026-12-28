# Changelog

## Unreleased

- Point the setup guides, website and checksums to preview.19. Installation
  links in its source tag still refer to preview.18.

## v0.2.0-preview.19

- Start the recorded Freehand example with one Claude reviewer and a shell
  function that works in Bash and zsh. Separate review delivery from approval.
- Add opt-in `claude-dispatch --packet-only` controls for reviewers. Check
  the actual tools and event stream; this is not filesystem isolation.
- Keep the exact preview.18 CLI `0.1.12` archive. No profile migration is needed.
- Include the earlier setup update to preview.18. The preview.18 source
  tag still refers to preview.17.

[Prerelease notes and downloads](docs/releases/v0.2.0-preview.19.md)

## v0.2.0-preview.18

- Check Antigravity chunk compatibility before recording launch intent and
  again at dispatch. Add [bounded 1.6.4 review](docs/tickets/transport-03-antigravity-chunks.md#december-25-client-recheck).
- Keep the whole skill description visible in Freehand 0.1.6 and document
  [dual credit for Codex models in Freehand](skills/agents-collab/references/commit-attribution.md#codex-models-in-freehand).
- Keep the exact preview.17 CLI `0.1.12` archive. No profile migration is needed.
- Preserve the output-limit error when a fast macOS version probe has already exited.
- Include the earlier update pointing the setup guides to preview.17. Installation
  links in the preview.17 tag still refer to preview.16.

[Prerelease notes and downloads](docs/releases/v0.2.0-preview.18.md)

## v0.2.0-preview.17

- Bound the Grok writer proposal wait at 1–600 seconds (default 120),
  subject to the original assignment deadline and any stricter host limit.
- Allow one explicitly approved retry after a verified proposal timeout
  with no output or file turn. CLI `0.1.12` records the new session.
  Older CLIs cannot replay a record containing the new retry receipt.
- This tag includes the earlier update pointing installation guides and
  the website at preview.16.

[Prerelease notes and downloads](docs/releases/v0.2.0-preview.17.md)

## v0.2.0-preview.16

- Add Grok Build 1.0.116 alongside 1.0.106 for supervised macOS writing.
  Remove blanket edit preapproval so the client requests one-time permission.
  Keep the preview.15 CLI `0.1.11` archive and existing record formats.
- Publish the [three-reviewer pilot](evals/trio-review/2026-12-20/results.md)
  and a reproducible offline checker in the source repository.

- This tag includes the earlier update pointing installation guides and the
  website at the preview.15 archives. The preview.15 tag still has preview.14 pins.

[Prerelease notes and downloads](docs/releases/v0.2.0-preview.16.md)

## v0.2.0-preview.15

- Bump the optional macOS arm64 CLI to `0.1.11` so its archive has a
  distinct name from the `0.1.10` downloads in preview.13 and preview.14.
- Document the [Freehand writer hold](skills/agents-collab/references/review-protocol.md#freehand-cli-writer)
  and the tool and isolation checks required before recording launch intent.
- Show which reviewers require CLI records or native delegation in the
  [profile wizard](docs/guide.md#interactive-setup-recommended). Profile defaults are unchanged.
- Explain invalid finding IDs in the CLI and document the syntax in the
  [skill reference](skills/agents-collab/references/backend.md#finding-identity).
  Both schemas accept `finding-1` and reject `finding.1`.
- Update the setup guide and website to use the preview.14 Freehand workflow
  and verify the published ZIP before copying it into a trusted project.

[Prerelease notes and downloads](docs/releases/v0.2.0-preview.15.md)

## v0.2.0-preview.14

- Include the experimental scheduled host for a single recorded assignment.
  No runner, permission policy or schedule is installed. Only synthetic
  scheduled-worker tests have run.
- Pair the 26-file skill with the matching optional macOS arm64 CLI.
  Both preview.13 and preview.14 report `0.1.10`; verify the release digest
  and `finding_identity: 1`, not the version string alone.
- Make interactive Freehand the primary lead for explicit review of an existing
  change. [Source setup](docs/guide.md#freehand-setup) distinguishes manual
  Claude reviews from separate Freehand workers using CLI records. The
  published preview.13 beta scope is unchanged.

- Retire active Cursor review. Existing profiles need an explicit reviewer
  choice; the skill does not rewrite them. Historical records stay readable.
  [Migration](docs/guide.md#migrate-an-existing-cursor-profile)
- Breaking change to subscription status: `--schema-version 1` is retired.
  Use `--json` or `--json --schema-version 2` and match `grok_build` instead
  of `cursor`. The dashboard and human report already use these providers.
  [Migration and historical examples](docs/subscription-status-contract.md#historical-schema-1)

- Give every finding a full key, `ASSIGNMENT/LOCAL-ID`. Reviewers number
  findings within their own review and cite earlier findings in `prior_refs`,
  so two reviewers and a follow-up can each report `F1`. Dispositions name
  the full key; a bare ID works only while it is unique. The skill and CLI
  must both report `finding_identity: 1` before dispatch or import, and
  otherwise stop with an upgrade instruction. Earlier `schema_version` 1
  results and records replay unchanged.
  [Finding identity](skills/agents-collab/references/backend.md#finding-identity)

[Prerelease notes and downloads](docs/releases/v0.2.0-preview.14.md)

## v0.2.0-preview.13

- Pair the skill with optional CLI v0.1.10 for macOS arm64.
- Use short FreeHand review references for artifact citations and packet IDs.
  Validate them against the sealed assignment during import and replay,
  and retain the original response and event stream.

[Prerelease notes and downloads](docs/releases/v0.2.0-preview.13.md)

## v0.2.0-preview.12

- Package experimental FreeHand writer and reviewer support in the skill
  and optional CLI v0.1.9 for macOS arm64. The host dispatches FreeHand CLI
  0.1.5 and the backend verifies and retains the exact terminal result and
  event stream. Reachable FreeHand writers require record format 9.
- Verify legacy review replay against retained evidence and finding IDs,
  including evidence registered by earlier successful imports.
- Restrict user discovery in Claude and Antigravity reviewer launches.

[Prerelease notes and downloads](docs/releases/v0.2.0-preview.12.md)

## v0.2.0-preview.11

- Add the optional CLI v0.1.8 command `review agy-single-turn` for
  validating a completed Antigravity event stream and recovering its exact
  terminal response. The ordinary import still checks position witnesses.
  [Command contract](docs/cli.md#check-a-single-turn-antigravity-stream)

[Prerelease notes and downloads](docs/releases/v0.2.0-preview.11.md)

## v0.2.0-preview.10

- Pass user-supplied normalized absolute paths directly to the backend
  selector and collaboration profile. Keep the guard against traversal
  components and explain how to retry with the intended path.
- Keep the scoped explicit-review beta and reuse optional CLI v0.1.7 for
  macOS arm64.

[Prerelease notes and downloads](docs/releases/v0.2.0-preview.10.md)

## v0.2.0-preview.9

- Keep the routine solo exit for small, non-consequential work without
  requested or required collaboration. Resolve project and profile review
  requirements before routing consequential work.
- Move transport-specific launch and terminal receipt procedures into
  the packaged references. Preserve frozen identities, preflight and
  review-round limits in the core workflow.
- Pair the updated skill with the existing optional macOS arm64 CLI v0.1.7
  archive.

[Experimental prerelease notes and downloads](docs/releases/v0.2.0-preview.9.md)

## v0.2.0-preview.8

- Automatically split Antigravity reviews when the rendered input exceeds
  170,000 UTF-8 bytes. Keep the 170,000-byte limit per turn and import one final
  review after verifying every turn.
- Refresh Claude quota on demand or on an opt-in watch schedule. Remove
  quota capture from collaborator dispatch.
- Package the updated skill with optional CLI v0.1.7 for macOS arm64.

[Experimental prerelease notes and downloads](docs/releases/v0.2.0-preview.8.md)

## v0.2.0-preview.7

- Show reset countdowns in days, hours, and minutes in human-readable
  subscription status and watch. Watch updates the countdown between provider
  checks. JSON reports the exact UTC reset time.
- Package CLI v0.1.6 for macOS arm64 alongside the skill ZIP.

[Experimental prerelease notes and downloads](docs/releases/v0.2.0-preview.7.md)

## v0.2.0-preview.6 · 2026-12-03

- Report 0% remaining for a rejected Claude delegation window with a valid
  reset, including events that omit top-level utilization.
- Bind interactive Claude quota snapshots to the signed-in account. Status
  and watch hide snapshots for a different account and legacy snapshots
  without an account binding.
- Package CLI v0.1.5 for macOS arm64 alongside the skill ZIP.

[Experimental prerelease notes and downloads](docs/releases/v0.2.0-preview.6.md)

## v0.2.0-preview.5

- Restore opt-in Claude quota capture when the CLI omits its version or
  changes its version format. Keep account and session checks as well as
  byte-for-byte forwarding of the terminal result.
- Detect the standalone Antigravity JSON usage command through help output.
  Pause Antigravity polling in watch after unexpected model activity or an
  unusable quota response.
- Check the complete Antigravity review message before recording launch intent.
  Oversized messages leave the frozen record unchanged. The dispatch check still
  protects existing launch intents.
- Run the Rust suite and Python CLI integration tests in GitHub Actions.
- Package the updated CLI as v0.1.4 for macOS arm64.

[Experimental prerelease notes and downloads](docs/releases/v0.2.0-preview.5.md)

## v0.2.0-preview.4 · 2026-12-02

- Add opt-in AI commit attribution with repository and user Git settings.
- Check the first event from a prepared Grok Build reviewer so the host can
  interrupt a rejected startup, retain evidence, and retry the same assignment.
- Refuse Antigravity review messages above 170,000 UTF-8 bytes before dispatch.
  Position witnesses and final import validation still apply.
- Ship the skill ZIP alongside the existing optional macOS arm64 CLI v0.1.3.

[Experimental prerelease notes and downloads](docs/releases/v0.2.0-preview.4.md)

## v0.2.0-preview.3 · 2026-12-01

- Add `subscription status` and a live `subscription watch` dashboard for
  Codex, Claude, Grok Build, and Antigravity. Quota uses remaining percentages.
  JSON defaults to schema version 2. Select `--schema-version 1` to keep the
  Cursor provider and version 1 contract.
- Add opt-in Claude quota snapshots from supported status-line and delegation
  flows. The status and watch commands can read a configured snapshot.
- Add packet-only Grok Build reviewers with a fresh private runtime per
  attempt, preparation receipts, and session-bound import that retains the
  original event stream. Pin the Antigravity executable across status probes.

- Add named writer recipes with ordered delegated candidates, a read-only
  planner and per-run effort. Record confirmed pre-launch unavailability and
  use the existing Claude-to-Codex handoff for an authorized fallback after
  launch. Existing review recipes keep their independent reviewer sets.

- Recover a single assignment-bound review JSON object after plain leading
  prose in a completed Cursor terminal result. Keep the full original in
  private host storage and report the byte offset and both hashes. Ambiguous
  framing and mismatched review identities still fail import.

[Experimental prerelease notes and downloads](docs/releases/v0.2.0-preview.3.md)

## v0.2.0-preview.2 · 2026-11-30

- Add packet-only Antigravity and Cursor CLI reviewers to profiles, the setup
  wizard and sealed review dispatch. An enabled Rust backend needs a compatible
  version 0.1.2 build or newer when a profile includes either transport.
- Check each external reviewer transport in a profile with the backend's
  read-only `backend capabilities --json` probe before `start` creates any task
  state. A build without the probe or a required transport fails with a rebuild
  message. Profiles without these transports still work with older backends.
- Place numbered position checkpoints in Antigravity review messages after
  the sealed packet and between source files. Inside the packet and each file,
  witnesses are at most 32 KiB apart even on a single long line, split at a
  UTF-8 character boundary. Removing the inserted bytes restores the exact
  source. End the message with a marker. All values derive from the frozen
  packet. Refuse to import a result unless its verification entries echo
  every checkpoint and the marker exactly once. Keep a refused result's
  original bytes privately. Witnesses sample visibility only, so a deletion
  between two of them can go undetected. Document a capacity preflight.
- Drop the ineffective `--mode plan` from Antigravity launch arguments. Slash
  commands stay disabled under the strict per-run tool policy and denials.
- Block Antigravity review in manual mode. Its position witnesses need the
  CLI renderer and import gate, and a manual packet carries neither. The
  Antigravity procedure now requires CLI records as its first step and no
  longer describes a manual packet. In manual mode, `backend.py status` lists
  `antigravity-cli` under `blocked_transports` and says to block the
  assignment before writing a packet or invoking `agy`. Other manual reviews
  are unchanged. The configuration still mentions the backend version
  conditionally, but it links to this procedure, which sets the boundary.
- Check Antigravity launch arguments before `observe --state launching`
  records launch intent for a prepared assignment. An inherited lead effort
  that conflicts with the model slug's effort suffix is now refused before
  any launch intent or effort resolution is recorded. Previously it was
  recorded, and `agy-dispatch` refused it afterwards. A matching effort is
  recorded as before. The guide now states that Antigravity needs an enabled
  backend whose capability probe lists `antigravity-cli`.
- Package the skill with the optional v0.1.2 macOS arm64 CLI. At publication,
  Cursor was awaiting a successful live review and result import.

[Experimental prerelease notes and downloads](docs/releases/v0.2.0-preview.2.md)

## v0.2.0-preview.1 · 2026-11-28

- Add opt-in `auto` for delegated writers and reviewers. Bounded one-file
  assignments use Medium. Broader or ambiguous assignments use High.
- Change delegated `inherit` to use the active lead's captured effort. To retain
  the old delegate behavior, use `interface-default`. The host lead can keep
  `inherit`.
- Record the concrete effort separately from the chosen policy and check it
  against dispatch receipts. Continue to use the optional v0.1.1 Rust backend.

[Experimental prerelease notes and profile migration](docs/releases/v0.2.0-preview.1.md)

## v0.1.1 · 2026-11-23

- Harden private task storage and recheck registered output destinations.
- Render sealed review packets for Claude CLI and clarify recovery after
  quota interruptions and partial helper failures.

[Release notes](docs/releases/v0.1.1.md)

## v0.1.0 · 2026-11-21

- Publish the first experimental skill package and optional macOS arm64 CLI.

[GitHub release](https://github.com/jaredchu/agents-collab/releases/tag/v0.1.0)
