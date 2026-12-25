# Local record-and-packet CLI

**Experimental local backend, 9 November 2026.** The separate `cli/` crate
builds `agents-collab`; its executable is packaged separately from the skill.
It stores local records and frozen inputs and can check installed provider CLIs.
An authorized host still dispatches and supervises collaboration workers.
Provider CLIs handle authentication. The subscription CLI can run a bounded
Claude turn when the user explicitly requests a quota refresh.

## Optional backend installation

The skill includes a reusable adapter and offline archive installer. Installing
the skill alone keeps the manual workflow. The
[preview.17 downloads](releases/v0.2.0-preview.17.md#downloads)
include CLI `0.1.12` for macOS arm64. Verify the archive SHA-256 against that
release's `SHA256SUMS`, not the website download list. Use the preview.17
skill with CLI `0.1.12`, not the `0.1.11` archive shared by previews 15 and 16.
Do not reuse a `0.1.10` archive: preview.13 and preview.14 used that same
filename for different bytes.
Check `agents-collab backend capabilities --json`
for `finding_identity: 1` and the selected transport.

Earlier versions introduced Grok Build review (v0.1.3), Antigravity review
(v0.1.2), automatic chunking and subscription status/watch (v0.1.7), and the
[single-turn stream check](#check-a-single-turn-antigravity-stream) (v0.1.8).
These are historical milestones, not upgrade targets. For preview.17, check
that each external transport is listed, and require `agy_auto_chunks` for
automatic Antigravity chunking.

For [FreeHand reviewing](#import-a-freehand-review-with-its-event-stream)
or [FreeHand writing](#complete-a-freehand-writer-with-its-event-stream), use
the preview.17 pair. Live delegated edits remain on hold. The experimental
route expects a separately installed FreeHand CLI 0.1.5 and host-supervised
execution.
Older backends cannot open FreeHand writer records in format 9.

For a release candidate, use the [path-remapped build](#path-remapped-release-build).
The packager preserves the supplied executable byte for byte, including any
local paths. To package an existing build for local use, choose a private
output directory:

```sh
python3 scripts/package_cli.py --binary "$CARGO_TARGET_DIR/release/agents-collab" --output-dir "$collab_package"
```

The archive contains the executable, MIT notice and a version/platform/binary-hash
manifest; `SHA256SUMS` accompanies it. Only macOS arm64 packaging is currently
supported. See [build instructions](#build-and-checks) below.

Install a trusted archive using its expected digest, then explicitly enable it.
These commands use the Freehand project-local skill from the project root:

```sh
python3 .agents/skills/agents-collab/scripts/install_backend.py --archive "$collab_archive" --sha256 "$collab_sha256" --enable
python3 -B .agents/skills/agents-collab/scripts/backend.py status
```

The variables name your selected archive and its SHA-256. The default binary
location is `~/.local/bin/agents-collab`. Separate preferences in
`~/.config/agents-collab/backend.json` record the absolute binary path and enabled
mode. The profile, shell PATH and project instructions are not rewritten.
Unrelated existing targets require explicit replacement authorization.

The [backend procedure](../skills/agents-collab/references/backend.md) is
self-contained for installed skills: initial and follow-up command examples,
observation and retry receipts, review and disposition JSON, conservative CLI
limits and recovery after a partial helper failure. Helper subcommand help
describes its flags. Low-level contracts below remain available.

## Validation status

On 9 November 2026, independent review and focused follow-ups resolved five
findings: cached-response integrity, detached record inspection, Git
file/directory transitions, recorded writer handoff, and a writer recovery/launch
guard. The last correction used one explicitly authorized additional review
cycle. No material implementation-review finding remains from that cycle.
All 24 offline integration tests pass.

New writer launch intent rechecks every other writer's current state in the
serialized mutation transaction. Prepared, launching, running or unknown writers
block that intent. Truthful observations of existing workers remain recordable,
including conflicting activity; original invocation identities and deadlines
are preserved. Recovery tests check refusal without mutation and successful
handoff after prior work is reconciled as terminal.

This validates the local record-and-packet core within its documented platform
and evidence limits. A later [six-workflow live pilot](../evals/cli-usefulness/2026-11-09/report.md)
compared the same skill with and without the CLI. Both paths produced passing
final code and recovered the same reviewer invocation after a controlled missing
receipt. No added CLI usefulness was demonstrated; the frozen rule returned
inconclusive. One coordinator provenance mistake affected two CLI rows and
required correction. These small observations establish no general quality,
speed, token, cost or equivalence advantage. The host still dispatches models;
the CLI records the handoff rather than providing a model transport.

## Build and checks

Rust/Cargo 1.99 or newer and a C compiler are required; only Rust/Cargo 1.99.1 on
macOS with local APFS was tested. SQLite is bundled in the crate build; no SQLite
server or system installation is needed. First build may download public crates.
The crate includes a lockfile. Python helpers remain standard-library only.

Set an external build and temporary directory in accordance with your storage
policy; the following uses an already selected private scratch directory:

```sh
export CARGO_TARGET_DIR="$SCRATCH/target"
export TMPDIR="$SCRATCH/tmp"
mkdir -p "$TMPDIR"
cargo build --locked --manifest-path cli/Cargo.toml
CLI="$CARGO_TARGET_DIR/debug/agents-collab"
"$CLI" --help
cargo fmt --manifest-path cli/Cargo.toml --check
cargo clippy --locked --manifest-path cli/Cargo.toml --all-targets -- -D warnings
cargo test --locked --manifest-path cli/Cargo.toml
```

The integration suite executes the real binary against disposable synthetic Git
repositories and private records under the system temporary directory. Its full
handoff, repair and interruption scenarios need no provider or credentials. It
also invokes the unchanged Python profile validator for compatibility cases.
These tests establish offline structural behavior, not real review quality,
provider access, effort attestation, faster coordination or token savings.

### Path-remapped release build

On macOS arm64, an optimized executable can still contain local paths to
Rust dependencies and the toolchain. Start from the unmodified `source/`
snapshot of a passed [local regression gate](#local-regression-gate). Set
`GATE_SCRATCH` to that gate's directory and `CARGO_CACHE` to its populated
Cargo home. Use absolute paths, the same toolchain and a clean build
environment. The following runs in a subshell, requires a new `release-check/`
directory and does not install or enable the CLI.

```sh
(
  set -eu
  umask 077
  root=$(cd "${GATE_SCRATCH:?}" && pwd -P)
  cache=$(cd "${CARGO_CACHE:?}" && pwd -P)
  cd "$root/source"
  out="$root/release-check"
  mkdir "$out"
  mkdir "$out/tmp"
  export TMPDIR="$out/tmp" CARGO_TARGET_DIR="$out/target" CARGO_HOME="$cache"
  export CARGO_NET_OFFLINE=true RUSTUP_AUTO_INSTALL=0
  sysroot=$(rustc --print sysroot)
  sysroot=$(cd "$sysroot" && pwd -P)
  flags=$(printf '%s\037%s\037%s' "--remap-path-prefix=$cache=/cargo" \
    "--remap-path-prefix=$sysroot=/rust" "--remap-path-prefix=$root=/build")
  export CARGO_ENCODED_RUSTFLAGS="$flags"
  cargo build --locked --offline --release --manifest-path cli/Cargo.toml
  python3 -B scripts/package_cli.py --binary "$CARGO_TARGET_DIR/release/agents-collab" \
    --output-dir "$out/package"
  cd "$out/package"
  shasum -a 256 -c SHA256SUMS
)
```

The separator in `printf` keeps each mapping intact even when paths contain
spaces. The archive and `SHA256SUMS` are in `release-check/package/`.
The checksum checks this local copy, not its provenance. Repeat in a fresh
scratch directory from the same pinned source. Compare both executables,
archives and checksum files. Inspect the decompressed contents for local
paths, including any additional build roots. Remapping does not remove
arbitrary strings or establish reproducibility on other hosts.

Before distribution, verify the exact archive and run the release-mode Rust
checks with the same mappings. Set `AGENTS_COLLAB_TEST_BINARY` to the
verified unpacked executable for the Python suite and run the separate
writer evaluations. Keep the [qualification results](tickets/transport-08-release-regression.md#december-16-remapped-release-candidate)
distinct from the debug gate and from live provider checks.

### GitHub Actions

The [CLI checks workflow](../.github/workflows/check-cli.yml) runs on pull
requests, pushes to `main`, and manual dispatch. It installs Rust 1.99.1 and
Python 3.14 on a macOS arm64 runner, checks non-reaping `waitid` support
before compiling, installs the Radar conversion test dependencies, fetches
locked Cargo dependencies and runs the regression gate below. The gate runs the full Rust suite and the
Python suite against the freshly built CLI, including the subscription
status, quota capture, and terminal dashboard regressions.

### Local regression gate

`scripts/check_cli.py` (Python 3.9+, standard library) runs all of the above
plus the full Python suite against the freshly built binary, from one pinned
commit. The script requires macOS arm64, the Swift toolchain available through
`xcrun`, and scratch on local APFS.

For a no-skip run, put `node` on `PATH` for the [website tests](../tests/test_site_copy.py).
Use a Python build that exposes `os.waitid`, `P_PID`, `WEXITED`, `WNOHANG`
and `WNOWAIT` for the [scheduled-worker tests](../tests/test_scheduled_worker.py).
The gate script can start on Python 3.9 even when those tests cannot run.

Before the offline gate, install the [Radar conversion test](../tests/test_radar_render.py)
dependencies in the same Python environment you will use for the gate. From
the checkout root, in an activated virtual environment (Python 3.14 in CI):

```sh
python3 -m pip install --only-binary=:all: -c scripts/radar-requirements.txt beautifulsoup4 markdownify
```

`-c` uses the [operator pins](../scripts/radar-requirements.txt) as constraints,
not as a list of packages to install. The fixtures convert local HTML without
Playwright or a browser. Without these libraries, two fixtures skip and the
no-skip gate fails. The gate itself does not install packages.

Cargo runs offline. Fetch the locked public crates once beforehand, into a cache
you select (setting `CARGO_HOME` per command changes no global configuration):

```sh
CARGO_HOME="$CARGO_CACHE" cargo fetch --locked --manifest-path cli/Cargo.toml
```

Then, from a **clean** checkout, name a new scratch directory whose parent exists:

```sh
CARGO_HOME="$CARGO_CACHE" python3 scripts/check_cli.py --scratch "$SCRATCH/gate-1"
```

`--revision REV` selects another commit (default `HEAD`). Before writing anything,
the gate refuses a dirty working tree (tracked changes or nonignored untracked
files), an unknown revision, a relative path, an existing scratch path, a
missing parent, scratch overlapping the source or inside any Git repository, an
unsupported platform and storage that `df`/`mount` do not report as local APFS.
It never deletes or replaces caller files; remove old scratch yourself.

The gate creates the scratch directory exclusively, writes `source.tar` with
`git archive` and extracts it to `source/` (regular files and directories only).
It then runs, in order and stopping at the first failure:

1. `cargo fmt --check`;
2. `cargo build --locked --offline`, then copies the binary to `bin/agents-collab`;
3. `cargo clippy --locked --offline --all-targets -- -D warnings`;
4. `cargo test --locked --offline`;
5. `python3 -m unittest discover -s tests -v` in the snapshot, with
   `AGENTS_COLLAB_TEST_BINARY` set to the frozen binary copy;
6. `python3 -m unittest discover -s evals/antigravity-writer -v` for offline
   record, launch asset, stream, inventory, bridge, supervisor and tool checks.
   These use synthetic fixtures and no signed-in client. They do not qualify live writing.
   The [inventory evaluator](../evals/antigravity-writer/check_inventory.py) compares
   direct fields in preselected declaration objects from one source, session,
   configuration and phase. It distinguishes unreported, empty, populated,
   invalid and conflicting lists. It does not parse raw transcripts or verify
   permissions. Keep model answers, outbound requests and tool outcomes separate.

`CARGO_TARGET_DIR`, `TMPDIR` and all logs stay in scratch, with
`PYTHONDONTWRITEBYTECODE=1` and `CARGO_NET_OFFLINE=true`; test fault hooks are
removed from the environment. A zero exit is not enough: Cargo test output must
show passing tests, none failed or ignored. The Python suite must end with a
plain `OK`, skip nothing and run `test_backend.RealBackendTests`, the real-engine
cases. The separate writer suite must also finish without skips and report
passing tests from all seven required classes. A missing binary or a binary changed during the run also fails.

`result.json` records the status (`incomplete`, `passed`, `failed` or
`interrupted`), failure reason, revision, tree, archive and binary SHA-256, tool
versions, selected environment, each command with its exit status and times,
and `logs/` paths. A step left `running` marks an interrupted run. Exit codes
are 0 passed, 1 failed, 2 refused before writing and 130 interrupted.

Limits: the snapshot contains committed files only, so uncommitted work is never
checked. The debug binary hash identifies the bytes tested; it embeds build paths, so it
is not a reproducible-build identity. Tool versions are recorded, not pinned; the environment (`PATH`,
`CARGO_HOME`, toolchain manager settings) is inherited. Cargo may update its own
cache metadata in `CARGO_HOME`. The storage preflight inspects mount metadata;
the real-engine tests separately exercise the engine's runtime storage check in
scratch `TMPDIR`. The gate makes no model, provider or API calls. The website
build is a separate check. Results are unsigned local
evidence reported by whoever runs the gate: they establish offline structural
behavior on that machine, not provider access, review quality or other platforms.

## Invocation and output

Every command takes two words (`task show`, for example). All record operations
use `--record "$RECORD"`. Inputs are explicit regular UTF-8 JSON files supplied
with `--input FILE`; duplicate keys and unknown contract fields are rejected.
There is no inferred active task, global registry or profile auto-discovery.
Input files are limited to 16 MiB (profiles to 256 KiB); repository paths must
be UTF-8. Large frozen objects can still require substantial memory/storage.

Every mutation requires `--actor NAME --key UNIQUE_OPERATION --expect REVISION`.
Creation expects revision 0; its returned revision is 1. Subsequent mutations
use the last returned revision. A repeated key returns its original response
only for the identical command, actor, input bytes and expected revision. A
contradictory repeat or stale revision fails. Cached success is returned only
after current committed object integrity and record location are checked; the
returned operation receipt remains historical, including its source observation.
Callers must inspect the current
record and reconcile, rather than overwriting on conflict. Distinct input
formatting counts as distinct bytes. No automatic retries occur.

For record operations, `--json` returns `{ "schema_version": 1, "ok": true, "data": ... }`, or
`{ "schema_version": 1, "ok": false, "error": { "kind":
"operation_rejected", "message": "..." } }` with exit 1. Human output is indented
JSON. Mutation data contains `revision`, `state`, `result`, and `blockers`.
`task show` also includes the private record and possible operation names; these
names are candidates, whose input-dependent gates still apply. Observation times
are Unix UTC seconds; compare them with current time to assess age. A historical
`running` receipt proves no present liveness.

**Import success is separate from result validity.** `review import` durably
preserves malformed or invalid originals and returns exit 0 with
`result.validation: "rejected"` or `"incomplete"`. Only
`"valid_structure_only"` counts toward review coverage. No exit code or imported
claim establishes truthful evidence, identity, independence or authority.
For chunked Antigravity assignments, direct `review import` refuses
the result. `review import-chunked` refuses missing or inconsistent transport
evidence before writing a review.

## Subscription status

With CLI v0.1.7 enabled, run either output mode:

```sh
agents-collab subscription status
agents-collab subscription status --json
```

The current report looks up `codex`, `claude`, `grok`, and `agy` on `PATH` and
uses their existing sessions. On macOS it also checks desktop app bundles for
Codex. This command and the profile validator answer different questions. The
profile validator checks profile structure, and this report collects runtime
observations from provider status surfaces. Reported sign-in, recognized plan,
and remaining quota do not establish access to an individual model or confirm
successful model execution. Reports show remaining quota where a provider
status surface supplies it, and unavailable or unknown fields stay explicit.

The terminal views show the time until reset in days, hours, and minutes,
rounded up to the next whole minute. Use `--json` for structured output with
exact UTC reset timestamps. The four provider checks run independently. Child
I/O and waits have deadlines and output caps. Synchronous executable lookup
and OS process creation can delay the overall report.

| Provider | Observations available through the selected surface |
| --- | --- |
| Codex | Authentication, recognized ChatGPT plan, quota and reset times |
| Claude | Authentication, credential mode, a recognized plan, and opt-in status-line quota snapshots |
| Grok Build | Sign-in, recognized plan, subscription quota remaining, and reset time where reported |
| Antigravity | Sign-in and recognized plan when the status line reports them. Gemini Models and Claude + GPT Models quota remaining and reset times |

Some Claude plans have a separate weekly Fable limit. The documented Claude
Code subscription status line exposes shared five-hour and weekly windows.
Use Claude **Settings > Usage** to check the Fable limit on an eligible plan.
[Claude Fable plan limits](https://support.claude.com/en/articles/15424964-claude-fable-models-on-your-plan) ·
[Claude Code status-line fields](https://code.claude.com/docs/en/statusline#rate-limit-usage)

Pass `--agy-gemini-only` to `subscription status` or `subscription watch` to
filter Antigravity to its Gemini Models windows. `--gemini-only` remains an alias.

Agents Collab CLI v0.1.3 read Antigravity quota on `agy` 1.5.20
and 1.5.21 through the headless `/usage` command. Since v0.1.4, the CLI requires
the standalone `agy usage --json` interface verified on 1.5.22. It checks
the command and flag in help output, runs with stdin closed, and validates
that the response came from the built-in command with zero model turns.
It checks the executable's version afterward for diagnostics.
Watch pauses Antigravity for the rest of the session after unexpected model
activity or an invalid quota response. Other providers continue to refresh.
[Verified quota surfaces](subscription-status-sources.md#antigravity-cli)

The current report reads Antigravity account fields from a short-lived
interactive CLI with temporary status-line settings. It sends no model prompt
and saves only the recognized plan in its private temporary receipt.
[Antigravity status-line fields](https://antigravity.google/docs/cli/statusline#available-json-fields)

Both formats report the installed executable and version where available.
`observed` has a validated value and source. `unknown` means the source
omitted the value or the value could not be interpreted. `unsupported` marks
fields outside the selected interface. `unavailable` means a probe failed
or could not run. A complete report can contain unknown or unsupported fields.
Grok Build reads the installed CLI's billing response over stdio. The check
opens no model session, sends no prompt, and uses no shared background service.
When Grok identifies a shared pool, the report labels it as shared across Grok
products. Individual model access and extra credits stay outside this check.

Exit 0 means the command produced a report. The aggregate `coverage` and
each provider's `outcome` indicate whether probe results were complete,
partial, or unavailable. A failure to produce the report exits 1.
Argument errors exit 2. This source build accepts only schema version 2.
Replace `--json --schema-version 1` with `--json` or `--json --schema-version 2`.
The third provider is `grok_build`, not `cursor`. Version 1 is rejected
before provider probes. See the
[result contract](subscription-status-contract.md) and
[historical version 1 synthetic examples](subscription-status-examples.json).

### Live dashboard

Run the dashboard in an interactive terminal with the current CLI build.

```sh
agents-collab subscription watch
agents-collab subscription watch --refresh-interval 30
```

The first checks start immediately. Results appear as each provider finishes.
Each provider card shows sign-in and plan together on one line beside or below
the provider name.
The refresh interval is a positive whole number of seconds measured from
the last check to finish. It defaults to 60 seconds. `--interval` remains an
alias. The dashboard keeps prior observations visible while it checks again. If a
field becomes unavailable, any retained value is marked stale with its
age. Grok Build retains prior values after a version timeout, spawn failure,
or nonzero exit. A missing executable, unrecognized version, sign-out, or
change of credential mode clears its prior plan and quota. Quota labels,
bars, and colors show remaining capacity. Reset countdowns update between
provider refreshes and align to the right in a fixed-width slot. Countdown
values that include days show days and hours. The optional Claude snapshot
below supplies quota during normal Claude Code use. The dashboard points to
[Claude Code's interactive `/usage` command](https://code.claude.com/docs/en/costs#using-the-usage-command)
when a snapshot is unsupported. If Grok Build quota is missing or unavailable,
the card points to [Grok Build's interactive `/usage`](https://docs.x.ai/build/modes-and-commands).
Failed checks show the check name and any exit code in the provider card.

Cards share borders and appear in two columns from 80 terminal columns.
They stack on narrower screens.
Use the arrow keys to scroll and `q` or Ctrl+C to quit. Set `NO_COLOR=1`
for a monochrome dashboard.
Use `subscription status --json` for structured output.

If Codex is missing from `PATH` on macOS, the report checks `~/Applications`
and `/Applications` for the CLI bundled with Codex or ChatGPT Desktop.
For a desktop app stored elsewhere, set `AGENTS_COLLAB_CODEX_APPLICATIONS_DIR`
to its absolute containing directory. Empty and relative values leave the
standard `/Applications` lookup in place. The per-user lookup requires an
absolute `HOME`.

### Schedule Claude quota refresh

Enable Claude model turns for the current watch session with
`--refresh-claude`. The default model is Claude Haiku 5.5. Supply an exact
first-party Claude model ID to override it. The refresh uses low effort for
[models that support it](https://code.claude.com/docs/en/model-config#adjust-effort-level).

```sh
agents-collab subscription watch --refresh-claude
agents-collab subscription watch --refresh-claude claude-sonnet-5-5 --claude-refresh-interval 1800
```

Each attempt can use Claude subscription allowance or usage credits. The
Claude schedule defaults to 30 minutes (1,800 seconds) and requires at least
5 minutes (300 seconds).
The existing provider checks keep their own interval. At startup, watch
checks the snapshot and any recorded cooldown before starting a turn. While
watch is running, it measures the next interval from completion. Watchers
using the same snapshot share a private lock and cooldown marker next to the
snapshot. Use one snapshot path per account.

Transient failures retain the previous snapshot and delay the next attempt.
The delay doubles from the configured interval up to four hours for intervals
shorter than four hours. A known exhausted window delays refresh until its
reset. Account, model, or configuration failures pause the schedule. If Claude
reports usage credits, watch pauses this schedule and records a cooldown of at
least four hours for restarts. The Claude card shows the available snapshot age
and schedule state on one line below its heading, with shorter wording on
narrow terminals. The age is shown as a range when the visible quota windows
were observed at different times. Closing watch stops scheduled attempts.

### Claude quota snapshots

In a trusted Claude Code workspace, supply a temporary settings file with a
[status-line command](https://code.claude.com/docs/en/statusline#rate-limit-usage).
Use the full path to the current Agents Collab build and an existing
owner-private directory with no symlink components for the snapshot.

```json
{
  "statusLine": {
    "type": "command",
    "command": "'/path/to/agents-collab' subscription claude-statusline --claude-quota-snapshot '/path/to/private/claude-quota.json'"
  }
}
```

```sh
claude --settings /path/to/claude-quota-settings.json
agents-collab subscription watch --claude-quota-snapshot /path/to/private/claude-quota.json
agents-collab subscription status --json --claude-quota-snapshot /path/to/private/claude-quota.json
```

The capture command reads the official status-line JSON on stdin and emits
no status-line text. If you already use a status line, have its wrapper pass
the same input to the capture command and your existing renderer. For usable
quota samples, the capture command checks the eligible local sign-in with
`claude auth status --json`. The private file stores the quota windows,
observation times, bounded session deduplication metadata, and a salted
account fingerprint. The account identifiers stay out of the snapshot and
subscription report.

Status and watch display the snapshot only when its fingerprint matches the
current eligible account. Watch clears mismatched quota on its next Claude
check. Use a separate snapshot path for each account and start a fresh Claude
Code session with that account's status-line settings. The callback payload
itself carries no account identity.

After upgrading from an older interactive capture, choose a new snapshot
path and let a fresh Claude Code session capture quota there. Older files
without account bindings are left in place and their quota stays hidden.

Claude Code supplies quota after the first API response in an eligible
Pro, Max, or Ultra session. Use Claude as usual to produce a snapshot.
Each dashboard refresh reads the file and shows the observation age. The
dashboard hides windows at their reset time, even between refreshes. Identical
values keep their observation time on redraw. The snapshot records what the status line
supplied, with an age based on local capture time.

#### Refresh Claude quota on demand

The current source build can run a dedicated low-effort turn to capture the shared
Claude subscription windows before a collaboration starts. An explicit refresh
uses subscription allowance or available usage credits. The refresh output
names the model used. Pass `--model` to select an exact supported Claude model
ID. The default is Claude Haiku 5.5.

```sh
agents-collab subscription refresh claude --claude-quota-snapshot /path/to/private/claude-quota.json
agents-collab subscription status --json --claude-quota-snapshot /path/to/private/claude-quota.json
```

All three subscription commands accept the same `claude_quota_snapshot` path in
`backend.json`. Choose an absolute path outside Git in an existing
owner-private directory with no symlink components. Use a separate path for
each account and for interactive status-line capture. An existing, compatible
delegation-stream snapshot can be reused. The refresh verifies the first-party
Claude subscription account before and after the turn. It uses a fresh Claude
Code session with tools disabled. Claude Code's managed policies still apply.
The refresh captures only the account's reported shared
windows. The snapshot keeps any window that the new stream omits, with its
original observation age. A validated quota rejection can record an exhausted
window when Claude supplies its future reset.

Status and watch read the snapshot and report its age. Refresh on demand or
[opt into a schedule](#schedule-claude-quota-refresh) for watch. Claude
collaboration dispatches use their standard output path.

<a name="experimental-capture-from-a-claude-delegation"></a>

Earlier releases offered an opt-in delegation stream capture. The
`subscription claude-stream` collector and the `claude.delegate_stream` JSON
source remain compatible with explicit callers and stored data. The current
CLI retires the capability older adapters used to opt into capture. That JSON
source also identifies a snapshot produced by the explicit refresh, which uses
the same Claude Code rate-limit stream. [Earlier verification](subscription-status-sources.md#quota-integration-follow-up)

## Task creation and profile

Project names support nonempty dot-separated segments such as `example.com`,
with a 40-character total limit. Each segment follows the existing name rule:
start with an ASCII letter or digit, then use ASCII letters, digits, `_` or `-`.
Leading, trailing and consecutive dots are rejected. Task, requirement, agent
and assignment IDs keep their existing validation. The complete dotted project
name remains one storage directory; symlink and traversal guards still apply.
See the [adapter contract](../skills/agents-collab/references/backend.md#identities-and-arguments)
for adapter/CLI compatibility and records-root handling.

Create the configured `records_root` on the intended volume first. Supply the
selected existing v1 profile explicitly; the CLI never writes it:

```sh
"$CLI" task create --profile "$PROFILE" --input "$INPUT/task.json" \
  --actor owner --key create-1 --expect 0 --json
```

The returned `record` is
`records_root/{project}/{task}/collaboration`; use it as `$RECORD` below.
`--record` is optional on creation and, if given, must match that exact target.
`task` is a safe 1–40-character name beginning with an ASCII letter/digit and
containing only ASCII letters/digits, `_` or `-`; project names follow the dotted
name rule above.
An existing task cannot be overwritten. The CLI cannot detect a human creating
a differently named task to evade policy; renamed tasks do not authorize resets.

`task.json` has exactly these fields (replace the illustrative absolute path):

```json
{
  "schema_version": 1,
  "project": "synthetic",
  "task": "change-1",
  "repository": "/absolute/synthetic/repository",
  "requirements": [
    {"id":"R1","kind":"requirement","text":"Verbatim requested behavior","source":"ticket"},
    {"id":"C1","kind":"criterion","text":"Acceptance condition","source":"ticket"},
    {"id":"S1","kind":"safeguard","text":"No external publication","source":"policy"}
  ],
  "authority_boundaries": ["Owner approval required before publication"],
  "writer": "writer",
  "editable_scope": ["src/file.rs"],
  "reviewers": ["reviewer"],
  "required_checks": ["offline-tests"],
  "required_approvals": ["owner"],
  "decision_authorities": ["owner"]
}
```

The repository must be a canonical absolute Git root with an existing HEAD.
Requirement IDs are unique safe names, with nonempty verbatim text and source;
`kind` is `requirement`, `criterion` or `safeguard`. Boundaries and declared
request/disposition authorities are mandatory. Writer and reviewers resolve from
the profile; `current-session` is allowed only as writer. The fixed reviewer set
cannot include the writer or a host entry. The task registers exactly one writer
and its editable scope. Empty reviewer lists are allowed only when the profile
allows no consequential review. Empty check/approval lists must reflect actual
policy; declaring them does not waive external requirements.

A direct `task create` with a writer recipe applies the skill helper's
FreeHand effort rule. Its reachable candidates are the members after the
initial unavailable prefix, excluding fixed independent reviewers. If one is a
`freehand-cli` writer, a run effort must be `none`, `low`, `medium`, `high`,
`xhigh` or `max`. Fixed reviewers and initially unavailable writers are
excluded. A recipe with only reachable Codex or Claude writers accepts the
effort settings those transports support.

Native profile checks follow the existing v1 contract: required/unknown fields,
references, names, bounds, transports and enums, including duplicate JSON keys.
JSON integer fields use Rust's unsigned 64-bit range (Python accepts larger
integers); deadlines also must fit checked arithmetic. The private profile bytes
and resolved preferences are frozen in the record. They are not credentials,
authority, actual model availability or runtime evidence.

## Freeze and seal

Stop the writer cooperatively before capture. `selection.json` lists individual
paths, never directories or globs:

```json
{
  "paths": ["src/file.rs", "Cargo.lock", "removed.txt"],
  "omissions": {"unrelated.txt":"Outside the approved change and its context"},
  "acknowledged_sensitive": [],
  "quiescence": "Writer has stopped; coordinator holds the editing turn",
  "atomic_required": false,
  "base": "HEAD"
}
```

```sh
"$CLI" artifact freeze --record "$RECORD" --input "$INPUT/selection.json" \
  --actor owner --key freeze-1 --expect 1 --json
```

Every tracked, base/HEAD-deleted or nonignored untracked file needs explicit selection
or a reasoned omission. Ignored files are never swept; they require an explicit
path. Sensitive-looking names additionally require a matching acknowledgement.
This name heuristic is not a secret scanner: inspect every selected input.
Include necessary surrounding source, tests and lockfiles; coverage is a host
responsibility, not inferred from file extensions. The binary itself does not
check that a selection covers a task's change. The skill helper's review
`context` adds a read-only [coverage guard](../skills/agents-collab/references/backend.md#review-coverage-guard)
before freezing: every staged, unstaged and untracked change since HEAD inside
the editable scope must be selected, and changed paths outside scope must be
selected or explicitly declared unrelated. Writer context and this low-level
command are unchanged.

The artifact identity is the SHA-256 of its versioned manifest. It captures HEAD,
resolved base, complete Git status/index objects, selected working bytes, selected
base/HEAD/index blobs and their modes (including pre-deletion bytes), lengths,
binary files, deletion markers and literal symlink
target bytes. File/directory replacements record the old tracked blob path as a
deletion and new file/child paths separately, for staged and unstaged changes.
Symlink targets are not followed. Paths with a symlink ancestor,
traversal, Git metadata, special files, unmerged entries and submodules are
rejected. An ordinary directory cannot be selected; a historical tracked blob
path now occupied by a directory is represented only as a deletion. Unsupported external content must be represented as explicit selected
regular evidence bytes, or a selected document stating URL/revision, retrieval
time and mutable/unavailable limits. External services and test environments are
not frozen by source hashing.

Capture scans before and after publication, verifies stored bytes and rejects
detected drift. Repeated scans cannot prove an atomic multi-file view against an
external editor. `atomic_required: true` is refused: arrange an independently
established immutable snapshot and resolve the stronger requirement outside this
prototype. No restore command exists; objects are inert bytes, never a checkout.

A `packet.json` references the returned artifact hash (`ARTIFACT` below):

```json
{
  "purpose": "review",
  "artifact": "ARTIFACT",
  "round": 0,
  "instructions": "Inspect frozen source against the complete requirements",
  "access_policy": "Fresh read-only review; report automatic context and tool boundaries",
  "coverage": {"R1":["ARTIFACT"],"C1":["ARTIFACT"],"S1":["ARTIFACT"]},
  "evidence": [{"category":"source_claim","description":"Supplied frozen tree","object":"ARTIFACT"}],
  "neutral_initial": true
}
```

All coverage lists must refer to known immutable objects and cover every ID
exactly. The packet embeds the complete verbatim requirements and boundaries;
coverage references navigate them, not replace them. Evidence categories are
`source_claim`, `verified_observation`, `interpretation`, `reviewer_opinion`,
`unknown`, and `unavailable`; categories are declarative, not truth validation.
Initial neutrality excludes writer transcripts, persuasive reports and other
reviews. The schema cannot recognize such material hidden in arbitrary text;
the host must inspect the preview.

```sh
"$CLI" packet preview --record "$RECORD" --input "$INPUT/packet.json" --json
"$CLI" packet seal --record "$RECORD" --input "$INPUT/packet.json" \
  --actor owner --key seal-1 --expect 2 --json
"$CLI" packet show --record "$RECORD" --input "$INPUT/packet-id.json" --json
```

`packet-id.json` is `{ "packet": "PACKET" }`. `packet show` returns
`sealed_packet` (the exact decoded frozen common body) and `live_source`
(inspection metadata, outside that body). The sealed packet hash identifies
the exact common body, including requirements and boundaries. Recipient envelope
fields live only in assignments. `purpose` is `review` (the default when omitted)
or `writer_context`. Only review packets consume review rounds. The initial
review packet cannot be replaced in place,
even before a result: this conservative prototype requires reconciliation and
reports a blocker instead of implementing initial-round restart. All required
reviewers receive this same identity. After every required review result is
recorded, repair creates a new artifact and the next sequential packet round.
Each follow-up requires the full fixed reviewer set and a changed artifact.
The frozen profile supplies the baseline follow-up cap; no replacement reviewer
resets it. Only an explicit owner-authorized [task review amendment](../skills/agents-collab/references/backend.md#task-review-allowance-amendment)
adds exactly one round through `task extend-review` (helper `extend-review`).
`task show` reports the baseline, effective limit and retained amendments.
Both packet validation and artifact capture use that effective limit. Round
numbers, existing results and completion safeguards remain unchanged.

## Recorded writing before initial review

To record the initial writer, first freeze its selected input context and seal a
packet with `purpose: "writer_context"`, `round: 0`. It has the same complete
requirements/coverage contract, but its instructions serve the writer rather than
claiming neutral independent review (`neutral_initial` may be false). Prepare
a writer assignment naming that context packet, the registered writer and exact
editable scope. Persist launch intent before the host writes, then observe and
reconcile completion as below. Active/unknown/prepared assignments block capture.
For example, a writer assignment input is:

```json
{"id":"write-1","packet":"WRITER_CONTEXT","agent":"writer","role":"writer","editable_scope":["src/file.rs"],"output_destination":"private-writer-output"}
```

Use the same `assignment prepare` and `assignment observe` commands below with
this input and the current returned revision.

Once the writer is terminal and its launch state is reconciled, freeze its output
and seal a **new** `purpose: "review"`, `round: 0` packet. Every required initial
reviewer consumes this same output identity. The writer's input packet does not
consume an initial review, and cannot be assigned to a reviewer.

For review-driven repair, first finish every required reviewer on the existing
review packet. Seal a `writer_context` packet against the current artifact with
`round` equal to the next permitted review round, record the writer assignment,
then freeze the repaired output and seal the next review packet. Preparing repair
writing, sealing a writer context or freezing an output cannot bypass the fixed
reviewer set, unfinished prior reviews or follow-up cap. An old writer context
cannot be reused to reset rounds. A writer cannot be assigned a review packet.

## Assignments and observations

`assignment.json` has exactly:

```json
{"id":"review-1","packet":"PACKET","agent":"reviewer","role":"reviewer","editable_scope":[],"output_destination":"private-result-1"}
```

```sh
"$CLI" assignment prepare --record "$RECORD" --input "$INPUT/assignment.json" \
  --actor owner --key prepare-1 --expect 3 --json
```

A reviewer has no editable source scope. A writer assignment must name the
registered writer and exact scope; only one writer can remain nonterminal.
There is one logical assignment slot per agent/packet. An explicit interrupted
backend handoff may create one linked replacement execution; it never adds a
review slot.
The requested model/effort is stored separately from later interface-accepted
and observed values, which remain null/unknown until reported.

Before dispatch, record `receipt.json` with `state: "launching"` and
`invocation: null`. Only after that mutation commits may the host launch:

```json
{
  "schema_version":1,"assignment":"review-1","state":"launching",
  "invocation":null,"process_start":null,
  "interface_model":null,"interface_effort":null,
  "observed_model":null,"observed_effort":null,
  "boundary_observations":"Freshness, automatic memory/hooks and restrictions are not yet observed",
  "exit_code":null,"reason":"Persist intent before authorized host dispatch",
  "reconciled":false,"absence_established":false
}
```

```sh
"$CLI" assignment observe --record "$RECORD" --input "$INPUT/receipt.json" \
  --actor owner --key intent-1 --expect 4 --json
```

Attach the host's session/invocation identity promptly with a new receipt and
operation key. States are `launching`, `running`, `completed`, `interrupted`,
`blocked` and `unknown`, in addition to the initial `prepared`. An explicit
handoff marks the original assignment `superseded`; it cannot receive further
observations or valid results, even with reconciliation flags. `running` and
`completed` require an invocation identity; PID alone is insufficient.
`process_start` is optional supplementary evidence. Any uncertain, interrupted,
blocked or terminal state needs an explicit `reconciled: true` receipt to change.
Invocation identity changes require recorded reconciled absence; that declaration
does not technically establish absence. This CLI never initiates a redispatch.

The skill helper's `observe` sets `reconciled` and `absence_established` only
from explicit `--reconciled` and `--absence-established` flags, both false by
default. Either flag needs an explicit `--reason`, absence needs reconciliation,
and `--process-start` fills the optional field. Contradictory flags fail before
any record mutation. A retry of the same assignment attaches the new invocation
with both flags. That happens only after the host establishes the earlier
invocation's absence and durably saves its own uniquely labelled pending retry
attempt before relaunch. The CLI records neither the second launch intent nor
absence. Without such host bookkeeping or supervision, retry stays blocked. See
the backend procedure's retry section.

For `route --review-required`, an interrupted Grok Build reviewer may attach a
fresh session with both flags. Its session ID must be unused anywhere in the
task. The original reviewer slot, frozen packet, and deadline still apply.
The skill's [Grok Build startup check](../skills/agents-collab/references/review-protocol.md#fresh-grok-build-cli-review)
checks the first event for a running reviewer so the host can interrupt a bad
startup while the worker is still running.

The first launch UTC time and absolute advisory deadline persist through every
observation, interruption and recovery; they never reset. A launch intent's
committed response records both values as `launch_at` and `deadline`. An
original's deadline is the launch time plus its role bound from the creation
profile; a replacement records its own actual launch time while keeping the
deadline inherited through its committed handoff. Checks and mutations replay
these responses and refuse a record whose cached launch time or deadline
differs. A handoff preserves the original assignment. Its replacement inherits
the original's committed deadline, and the handoff result reports
`"deadline_basis": "committed-launch"`.

Older binaries committed a launch without either value, so the cached
deadline of such a launch has no committed evidence. Replay reads the two
values as a pair, and only a response that omits both has that older shape.
A response with one of them, or with a value that is not an unsigned integer,
is refused. A later cached value after a genuine older launch
stays readable and cannot be detected. Handoffs that an older binary already
committed keep their recorded deadlines. A first handoff after such a launch
is conservative: the replacement inherits the earlier of the cached deadline
and the handoff time, so an altered cache grants no time beyond the handoff.
The result reports `"deadline_basis": "capped-at-handoff"` and the
`handoff_at` time, and replay requires that deadline to be no later than that
time. The original keeps its unverified cached deadline. Neither path
supervises time or checks clocks. A follow-up is a new assignment within the
existing cap. Required timing blocks launch because this
record-only CLI cannot validate a supervisor. `runtime-attestation` likewise
blocks launch, rather than accepting an imported model assertion as proof.
Advisory targets are not enforced deadlines; the skill's
[assignment timing](../skills/agents-collab/references/configuration.md#assignment-timing)
defines overrun, retry and fix-assignment handling. External supervision, monotonic
time, clock-discontinuity detection and cancellation are not implemented.

## Results and findings

A review input has exactly these fields:

```json
{
  "schema_version":2,"assignment":"review-1","artifact":"ARTIFACT","packet":"PACKET",
  "verdict":"pass",
  "verification":[{"category":"unknown","description":"No external test evidence available","object":"ARTIFACT"}],
  "limits":"Describe checks not run and unavailable evidence",
  "findings":[],
  "fresh_session":"Observed fresh session or explicit uncertainty",
  "automatic_context":"Memory, instructions, hooks, plugins and tool observations",
  "tool_boundary":"Actual restrictions; fresh context alone is not isolation",
  "prior_refs":[]
}
```

`schema_version` 2 selects [finding identity](#finding-identity). The earlier
`schema_version` 1 shape, the same fields without `prior_refs`, is still
validated, imported and replayed.

`limits`, `fresh_session`, `automatic_context` and `tool_boundary` are nonempty
strings, not arrays. For a quota-continuation review, `fresh_session` must equal
the completed invocation string exactly; put explanatory boundary text in
`limits` or `tool_boundary`. For ordinary reviews it remains a free-text session
observation. The installed [backend review contract](../skills/agents-collab/references/backend.md#review-contract)
describes the complete shape. This binary never inserts a schema, and neither
the binary nor the helper changes sealed packets or packet instructions. For an
ordinary `codex-native` reviewer, the skill helper's read-only `native-dispatch`
places the role-specific final-output contract, with the exact recorded
assignment, packet and artifact identities, in the constructed dispatch message
after its identity header; writer messages get a work-report contract instead.
For every other transport, include the contract in the review instructions
before sealing. The reviewer's terminal final message is the complete JSON
object; a constructed message, written file or preview is not evidence that the
host delivered the contract or that the reviewer returned it.

```sh
"$CLI" review import --record "$RECORD" --input "$INPUT/review.json" \
  --actor owner --key import-1 --expect 6 --json
```

The assignment must first have a `completed` invocation observation; exit zero
alone is insufficient. Artifact and packet identities must match the current
sealed copy. Only one valid result per assignment is accepted. Verdicts are
`pass`, `changes_required`, or `blocked`. A blocked verdict is retained as
incomplete, sets the assignment blocked and does not consume a valid result;
reconcile that existing assignment after restored access. Invalid and malformed
original bytes remain immutable and appear in `invalid_results`; no wrapper
extraction, content repair or model retry is implemented.

An [experimental chunked Antigravity assignment](../skills/agents-collab/references/review-protocol.md#experimental-chunked-antigravity-review)
uses `review import-chunked`. Its `--input` file contains a JSON object with
exactly `result`, `input`, and `events`, naming the absolute paths to the
registered terminal review JSON, sent NDJSON, and received NDJSON inside the
private task `host/` directory. The Python adapter builds this request for the
host. The CLI re-derives the turn plan from frozen objects and requires the
matching acknowledgements, exact final response, position witnesses, and every
turn in the final local generation record before committing the review.

A finding has `id`, `location` (source or requirement), `scenario`,
`evidence` (reasoning), `uncertainty`, `material` (boolean) and `recommendation`.
All textual fields are required and nonempty. Source review and artifact
provenance is retained. A pass cannot include a
material finding. Import all required initial results before starting repairs.

### Finding identity

`backend capabilities --json` reports `"finding_identity": 1`. In both review
schemas, use 1–40 ASCII characters for each finding `id`. Start with a letter
or digit, then use letters, digits, `_` or `-`. For example, `finding-1` is
valid and `finding.1` is not.

Under `schema_version` 2, a finding `id` must be unique only within its
review. The engine derives each finding's key from the immutable assignment
ID and that local ID as `ASSIGNMENT/LOCAL`. Each part is percent-encoded:
letters, digits, `-`, `.`, `_` and `~` stay literal and every other byte becomes
uppercase `%XX`. Two reviewers and a follow-up that each report `F1` therefore
record `review-1/F1`, `review-2/F1` and `review-1-r2/F1`. `task show` lists every
recorded key in `finding_keys` with its assignment, local ID, review, artifact,
`material` flag and decision.

For a focused follow-up, include the exact prior key **and** the original
finding's location, failure scenario, evidence and requested correction in the
common frozen packet. A fresh reviewer cannot look up a key in private history.
Check the packet before dispatch and the returned references before resolving
the finding. A structurally valid `pass` alone does not show the reviewer
assessed that finding. [Two-file example](tickets/transport-05-grok-build-review.md#december-15-two-file-recheck)

`prior_refs` is a required array, possibly empty, of keys of findings recorded
by accepted earlier reviews of this task. It is separate from `findings`, which
holds only what this review reports as new. A `null` value is rejected under
either schema version. Import rejects a result, retains its
original bytes and leaves accepted state unchanged when:

- two findings in the result share an ID;
- a `prior_refs` entry is repeated, is not a canonical key, names the result's
  own assignment, or names no recorded finding of this task;
- a finding `id` contains `/`, which would present a reference as a new finding
  under an earlier assignment.

A rejected result does not consume the assignment's one valid result. The
assignment, its deadline and the round limits are unchanged, and an accepted
review cannot be replaced.

A `schema_version` 1 result keeps the earlier rule: no `prior_refs`, and finding
IDs unique across the whole task. A reused ID is rejected with an upgrade
instruction. Both contracts can appear in one record. Every review import
result, in each import command and each disposition including a rejection,
reports `"finding_identity": 1`, so replay can tell which engine judged a
retained result.

`disposition.json` records one finding decision:

```json
{"finding":"review-1/F1","decision":"addressed","reason":"Explain the fix","evidence":["OBJECT"],"authority":"owner","criterion_compatible":true}
```

```sh
"$CLI" finding resolve --record "$RECORD" --input "$INPUT/disposition.json" \
  --actor owner --key resolve-1 --expect 7 --json
```

A `finding` value containing `/` is a key and selects exactly one finding; the
result returns the key that was recorded. A bare ID is the earlier lookup and is
accepted only while one recorded finding has that ID. Otherwise the command
fails without a change and lists the keys to choose from. Blockers name
findings by key once a record uses finding identity.

Decisions are `addressed`, `rejected`, `deferred`, `unresolved`. The actor must
match a declared decision authority and reference frozen evidence. This is
attribution, not authentication. Addressed material findings require a new
artifact and required follow-up reviews; rejected findings require evidence;
deferred findings require declared authority and must remain compatible with
acceptance. No declaration can silently change criteria. Every earlier decision
input remains in the append-only operation evidence.

### Import a FreeHand review with its event stream

Use the skill's `freehand-dispatch` helper to render a recorded reviewer
assignment, then launch it with host containment. Save the returned terminal
summary at the registered result path and retain the original stdout NDJSON.
The skill's `import-review --freehand-events STREAM` selects the engine's
`review import-freehand` evidence path. The engine checks the completed
invocation, fresh session, selected model and exact terminal bytes. It rejects
observed tool events and requires a reported tool count of zero. Retain the original stream and
observe the actual exit code. Records created for a FreeHand reviewer use
format 8 and require a backend that supports that format. See the [experimental FreeHand procedure](../skills/agents-collab/references/review-protocol.md#fresh-freehand-cli-review).

FreeHand reviewer templates use two optional shorthand references. A
backend advertising `freehand_artifact_reference` accepts
`reviewed-artifact` in `verification[].object` and resolves it to the exact
top-level artifact hash. A backend advertising `freehand_packet_reference`
accepts `packet-` followed by the first 16 hex characters of the registered
packet SHA-256 in the top-level `packet` field. Live import and retained
replay compare that reference with the packet of the registered output
owner and store the full packet identity in the accepted review. The
helper enables each reference explicitly in the committed import request
when used. The exact assignment and artifact checks still apply, and the
original verdict and stdout bytes stay unchanged. Other verification
values still require a registered object hash. A packet-reference import
requires proof that its citations were registered by that revision.
Compatibility with earlier backends uses the full hashes for capabilities
they lack.

Every committed `review import-freehand` result names its transport evidence
in `freehand_evidence_object`, whether the review was accepted, incomplete or
rejected. That evidence fixes one terminal stream for its assignment and
invocation. A later import for the same assignment and invocation must supply
the same stream; a repeat of that stream is recorded, and a reconciled retry
in a new session supplies its own. The engine finds earlier evidence through
those committed results. It does not rely on the stored object kind, because
an object keeps the kind recorded when its bytes were first registered.
`task check` and every mutation, in every record format, require each named
evidence object to be registered and to contain the exact bytes the engine
encodes from the committed evidence. The evidence of an accepted or
incomplete review must name that review's assignment. Two committed
imports that retain different streams for one assignment and invocation
are refused.

### Run and complete a supervised Antigravity writer

The source backend advertises `agy_writer: 4` and `agy_writer_recovery: 1`.
The one-file procedure below needs at least contract 2 (record format 15).
Two existing files need contract 3 or later. New two-file records use format
18 and the [continuation procedure](../skills/agents-collab/references/backend.md#continue-an-interrupted-two-file-agy-write)
requires the separate recovery capability. Contract 4 also admits one new
file with `--agy-create-with-scratch` (format 17) and exactly the
`sandbox-boundary` check. Neither mode enables automatic writer selection.

For a single existing file, select an
`antigravity-cli-writer` agent explicitly with `gemini-4-neon` and
`medium` effort. Start with one existing editable UTF-8 file, at least
one independent reviewer, the `sandbox-boundary` check, and a complete
frozen inventory. The bundled guest supervisor runs this single
acceptance check. The
`antigravity-cli` transport remains available for review assignments.

Seal the writer context and call `backend.py assignment --role writer`
with the selected writer. The adapter commits `writer launch-agy` first.
Its result contains the frozen assignment, packet, artifact, source bytes,
launch nonce, exact ACP prompt and a binding SHA-256. The format 15 record
keeps the launch and its response together.

The [macOS guest supervisor](../skills/agents-collab/scripts/agy_writer_macos/)
uses the pinned Antigravity CLI 1.5.30 in a disposable signed-in guest.
Its inference process receives one loopback MCP server. A separate
sandboxed tool performs the one approved edit, and a separate sandboxed
process runs the acceptance check. Stage the binding and the binaries
compiled from `bridge.swift`, `tool.swift` and `check-quota.swift` on a
read-only guest share. `run.sh` takes that package, an empty result
directory, the exact client path, and a guest-private working directory.
Store the binding as compact key-sorted UTF-8 JSON in `binding.json`,
and the launch binding digest in `binding.sha256`. For one existing file,
stage the original bytes in `before.txt`. For two existing files, use
`before-1.txt` and `before-2.txt` instead, in binding order. Name the
compiled binaries `agy-writer-bridge`, `agy-writer-tool` and `check-quota`.

The guest publishes `pending.txt` after the ACP and MCP proposal digests
agree. Record the running ACP session and child PID with `observe`.
For each proposed file, concatenate the `TOOL_PROPOSAL_HEX` fragments,
decode the hex to bytes, then decode the complete bytes as UTF-8. A pair
uses `TOOL_PROPOSAL_FILE` indices 1 and 2 in binding order; a single file
has no index. Verify the exact bytes before showing the owner the full
proposal, including which paths would change.

For one file, the proposal digest is the SHA-256 of its proposed bytes.
For a pair, hash each proposed file separately. Concatenate those two
lowercase hexadecimal digests in binding order, each followed by an LF
(including the last), and take the SHA-256 of that ASCII sequence. Check
it against both `ACP_PROPOSAL_SHA256` and `TOOL_APPROVAL_AFTER_SHA256`.
Only after explicit approval of this exact proposal, stage one line in
`approve.txt` with the nonce, the word `approve`, the proposal digest and
the launch binding SHA-256, separated by single spaces and ending in LF.
Publish the whole grant atomically. Keep the owner's decision reference
alongside the grant. Never reuse a grant for a new request.

On cancellation, the supervisor stops the file tool and withdraws the
pending request before waiting for the bridge to exit. On normal
completion, cleanup withdraws the request after the bridge exits.
The inference process can read the published settings. The sandbox
blocks file links and access to the private restoration snapshot.
The supervisor exports the direction-tagged transcript, which
reserializes the ACP JSON. It also exports the tool completion,
observed child exit and stdout EOF, edited bytes, and the sandbox test
process's exit status and results to its private result directory.

Use `make-receipt.py` to assemble the private input and import it with
`backend.py command --entity writer --action complete-agy`. An
ordinary completed observation is refused. `task check` replays the
committed launch and checks the same approval, ACP trace, child exit and
test evidence. Replay checks the approval digest against the edited
bytes. The host checks the displayed proposal before approval.
The review and completion artifacts must match the
frozen inventory with exactly the approved file bytes substituted.
Keep the approved edit unstaged while freezing the review artifact.
Independent review and normal task completion remain required.
[Authenticated trial](tickets/transport-04-antigravity-writer.md#december-14-authenticated-writer-backend-import)

### Run and complete an authenticated Grok writer proposal

The preview.17 CLI advertises `grok_writer: 2`. Configure a separate
writer agent with `transport: grok-build-writer`, `model: grok-4.7` and
`reasoning: medium`. Select it explicitly in a task with an independent
reviewer, named host checks, and up to eight exact UTF-8 files of at most
4 KiB each. The preview.17 adapter accepts Grok Build 1.0.106 and 1.0.116 on
macOS arm64. The older preview.15 package accepts only 1.0.106. The host must
keep the same version throughout an assignment, including recovery. The
adapter checks the allowlist at each launch but does not bind a version to
the record. Replay cannot establish version continuity.
Do not preapprove edits on the ACP turn:
1.0.116 can otherwise omit the required per-edit permission callback.
[Version checks and limits](tickets/transport-06-grok-build-writer.md#december-20-grok-build-10116)
The existing `grok-build-cli` transport takes reviewer assignments.
See the [tested sandbox configuration and limits](tickets/transport-06-grok-build-writer.md#december-14-macos-sandbox-qualification)
for the proposal process, ACP file tools and separately launched host checks.

Start with a disposable checkout and freeze a writer context containing
every editable file. Register the writer assignment and its private
output path using the normal `assignment` command. Run the registered
assignment with the helper.

```sh
$B grok-writer-run --record "$RECORD" --assignment "$ASSIGNMENT"
```

The helper records a fresh inference invocation. A tool-disabled
subprocess uses the existing sign-in through a private, temporary
read-only link and returns a JSON proposal from the frozen brief and
scoped text. The helper removes the link when that subprocess exits.

**Proposal timeout (preview.17).** `--timeout-seconds` accepts 1 to
600 whole seconds and defaults to 120. The helper caps the provider wait
at the time left on the original assignment. Respect any shorter limit in
the frozen task. This is not supervision of the whole assignment.

**One approved proposal retry (CLI 0.1.12, `grok_proposal_retry: 1`).**
The routine review opt-in route requires one stable writer session and
cannot retry. Preview.16 has no proposal retry. Check capabilities, not the
version string. Once a retry is recorded, keep using a compatible CLI:
older binaries cannot replay its additional receipt field.

If the first proposal timed out, inspect `show`, `check`, private launch
receipts and the original process state. Require an active format 13
writer, the same frozen brief and client, confirmed process absence,
empty retained stdout and stderr, no published result and no file turn.
A generic interruption from an older helper is not proof of a timeout.
If you cannot independently confirm it or access was limited, stop.

Only a declared decision authority with explicit owner approval may use
this command. Set `STOP` to the **raw receipt hash** of the current
interrupted observation, not the session ID. The flag confirms both
the timeout and absence of the previous process. Never automate it.

```sh
$B grok-writer-run --record "$RECORD" --assignment "$ASSIGNMENT" --approve-retry "$STOP"
```

This reserves one fresh provider session before inference. It keeps the
original assignment, packet, artifact, launch time and deadline. The host
stores new receipts in `retry/` under the first attempt. Use the **new**
session ID for completion. A second interruption is not retryable. A retry
never approves edits, resumes an ACP turn or removes the review requirement.

Before running the ACP writer, save authorized digests in a private
host JSON object with `packet`, `artifact` and `approved_files`. The
packet and artifact identify the frozen writer context. Map each
changed relative path to the SHA-256 of its full approved UTF-8
contents. The qualified ACP edit replaces existing nonempty text
with nonempty text.

```sh
$B grok-writer-acp --record "$RECORD" --assignment "$ASSIGNMENT" --approvals "$APPROVALS"
```

The ACP writer uses a fresh home and a loopback relay that delivers
only the host-approved file-tool sequence. The host serves reads, grants
one-time permissions, buffers exact writes, and verifies readback.
The writer uses an ephemeral relay token and a sandbox with network
access limited to that relay. Its working directory is empty. The host
retains the terminal responses and ordered ACP transcript in private
attempt storage.

**Interrupted file turn (source CLI, `grok_writer_recovery: 1`).** If the
host reaps a killed ACP child (exit `-9`) between complete exchanges,
the helper can record an interruption instead of a result. It requires
at least one confirmed write, a remaining edit, no unconfirmed writes
and no terminal response. The command exits unsuccessfully. Inspect
`check` and `show` for the committed `interrupted` observation with
Grok evidence. Only then, as the same approval authority, use the
original approval file and assignment:

```sh
$B grok-writer-acp --record "$RECORD" --assignment "$ASSIGNMENT" --approvals "$APPROVALS" --resume
```

This reserves one continuation under the original inference invocation,
packet and advisory deadline. It rechecks the retained transcript and
proposal, restores the confirmed bytes in memory and discards all unused
grants. A fresh ACP session can read and edit only the remainder, with
new one-time approvals. No second inference runs. Completion replays
both transcripts and requires checks over the combined replacements.
If the prefix is ambiguous, the receipt is missing, or the continuation
itself stops, preserve the record and reconcile manually. Do not restart
inference, repeat the command or treat partial work as complete. A host
wait receipt is not independent proof of process absence.

Apply only the accepted replacements in the disposable checkout.
Run the named checks against those bytes and add `checks` to the
host evidence JSON. Each required check name maps to an object with
the same `approved_files` map, its integer `exit_code` and nonempty
text `output`. Record completion with the inference session ID from
`grok-writer-run`. The separate ACP session comes from its retained
receipt.

```sh
$B observe --record "$RECORD" --assignment "$ASSIGNMENT" \
  --state completed --invocation "$SESSION" --exit-code 0 \
  --interface-model grok-4.7 --interface-effort medium \
  --boundary-observations "$BOUNDARY" --grok-writer-evidence "$HOST_EVIDENCE"
```

The engine retains the original proposal and ACP callback evidence. It
checks both sessions, the frozen packet and artifact, the single-use
approval and readback for each replacement, and the named check
receipts. Freeze the approved checkout for independent review and
complete the task through the usual review gate. Format 13 requires
the ACP witness and fences older engines. Previously completed
format 12 proposal records remain verifiable.
[Grok headless reference](https://docs.grok.com/build/cli/headless-scripting) ·
[ACP file system methods](https://agentclientprotocol.com/protocol/v1/file-system)

### Complete a FreeHand writer with its event stream

The skill's `observe --state completed --freehand-events STREAM` routes to
`writer complete-freehand` when the assigned transport is `freehand-cli`.
The engine requires the exact registered terminal summary and a completed
receipt with exit code 0. It binds the summary's three identity lines to the
sealed writer context and retains the original event stream and report with
the completion. `task check` and final acceptance match retained events to
committed operations in the same SQLite snapshot, including the request
fingerprint for each preparation and the witness from each successful
completion. They reconcile each completion with its assignment, the frozen
routing and recipe preflight history, the sealed packet, and the original
receipt, report and stream.
A stored object keeps the kind recorded when its bytes were first registered.
A receipt, operation input, review original, writer report, stream or sealed
writer packet keeps an earlier kind when another operation stored the same
bytes first, for example as frozen source or as a rejected import. Replay
reads such an object through its committed reference: the request fingerprint
of its event, a hash in a committed result, or the completion witness. It
still requires registration, the storage hash and the parsed contents that
the reference implies. The completion witness keeps its own kind, which is
how replay and a later completion find every witness. `writer
complete-freehand` refuses, before committing, a witness whose bytes are
already registered under another kind.
The same retained history checks the writer selection before dispatch and
rejects recipe fallback after launch intent or reviewer preparation. Records
before format 9 apply the same cutoff: a retained `task advance-writer` must
follow an active status, with only prepared or superseded writers and no
launch intent, receipt, handoff or reviewer preparation before it.
A writer launch intent, a new writer preparation or a continuation is
refused while another writer is prepared, launching, running or unknown. A
reconciled observation that returns an interrupted, blocked or completed
writer to running or unknown is refused while another writer is launching,
running or unknown. A replacement that is only prepared may wait while the
original writer resumes, and it cannot launch until that writer stops. Live
observations and retained replay share this check. Reconciliation to a
terminal state stays available. Records before format 9 replay the same
writer occupancy from their retained preparation, observation, handoff,
reconciliation and recipe-advance inputs. An overlap recorded by an older
binary is refused even when both writers have stopped by check time. Before
any check or mutation of such a record is accepted, cached assignment IDs must
be unique across roles, and the replayed writer IDs, states and launch intents
must match the cached writer assignments that live operations consult. Each
cached writer observation must also be the retained receipt for its
observation, in history order, with the same raw ID and normalized contents,
because live observations take the previous invocation from them. Replay
applies the live observation rules to retained writer receipts, including
reconciled absence before an invocation can change. A mismatch is
refused before anything commits.
Dispatch rendering requires the checked revision, task status and record
hash to match its input snapshot. Grok attempt preparation rechecks the
same three values under its attempt lock.
A FreeHand writer session belongs to one assignment within the record.
Use `backend capabilities --json` to check for
`freehand_writer`. See the [writer procedure](../skills/agents-collab/references/review-protocol.md#freehand-cli-writer)
for host isolation and independent patch checks.

Every supported record format has a committed status check. In the same SQLite
transaction, `task check` and every mutation after `task create` match each
retained event to the request fingerprint of its committed operation and
replay the status from the committed responses. Only `task create`,
`task activate`, `task block`, `task cancel`, `task complete` and a
`task advance-writer` that exhausts its recipe may change the status.
`task reconcile` is the only operation allowed after a terminal status and
keeps that status. The engine refuses a record whose cached status differs
from its final committed response or whose history contains another status
change. Each `task advance-writer` response must report the candidate,
selection and status derived from the creation-anchored task and profile,
its exact retained request and the prior skips. Exhaustion is derived from
those inputs. Every mutation applies the same transition
check to its pending operation and exact response before committing it, so
the engine refuses a transition that `task check` would later reject.
This CLI includes a record hash in both `task show` and `task check` for every
supported format. `task check` also reports `"committed_status": "verified"`.
It adds that field only after the committed history and assignment lifecycle
checks pass. For records in every format, those checks require the cached task and
profile to equal the committed creation. They also require each cached execution
selection to equal the one derived from that creation: the declared agent, or
the frozen writer recipe with the candidate in effect after earlier preflight
advances and handoffs. For records before format 9, they also bind every cached
assignment specification (ID, role, packet, logical agent, editable scope and
output destination) to its retained preparation. Writer and reviewer states,
launch intents and observations must match the retained receipts, replayed in
order with the live transition rules. A valid blocked review import changes its
reviewer only through its committed import result. A quota replacement keeps
the original slot, packet and scope with its new ID and output destination.
Its cached continuation request must equal the retained handoff, and its
execution selection must match the one the handoff derives. In every format, a
retained handoff must name an authority from the creation list, and that
authority must be the committed actor. The replacement's inherited deadline and
preserved snapshot must match the committed handoff result. Its original
selection must match the replayed original assignment. A writer replacement
references a preserved snapshot; a reviewer replacement has none.

Live handoff and both replay paths share one rule for the original. It must
be a launched writer or reviewer requested through Claude CLI. Its latest
receipt must be a reconciled interruption with established absence that names
the handoff's `previous_invocation`. A retained handoff must also continue the
latest sealed packet on the artifact current at its revision. It cannot replace
a review that was accepted by then, and an original with a committed launch
deadline must pass on exactly that deadline. A writer replacement's preserved
snapshot is read as a typed manifest. Its working, index, HEAD and base
objects, and its status and index listings, must be registered under any kind
and pass storage verification.

In every format, replay also derives the fields that live handoff,
preparation, review import and dispatch read from the cache. The current
artifact and frozen artifacts come from committed freeze results, and each
cached manifest must equal its stored object. Packets, in seal order, come
from committed seal results whose sealed body carries exactly the retained
request. Accepted reviews come from committed imports of every variant and
their retained originals. Each must have been eligible at its revision: a
completed reviewer on that packet, whose artifact was current, with no earlier
accepted review. The retained original of an accepted import must also carry
a verdict other than `blocked`, because live import records a blocked verdict
as incomplete in every import variant. A retained incomplete import must
satisfy the same eligibility at its revision and carry a `blocked` verdict
before replay moves its reviewer to blocked. Replay therefore refuses an
incomplete import that follows an accepted review of its assignment, names an
artifact that was no longer current, or names a packet that was not sealed.
Live validation and both replay paths call one eligibility check. They also
share the verdict rule: the retained original of an accepted `pass` review
carries no material finding, while `changes_required` may. In a record before
format 9, a finding in a retained original counts as material unless it
records `"material": false`. Records before format 9 compare
reviews on assignment, artifact, packet and verdict, so historical review
shapes stay readable. Launch times and deadlines come from committed launch
intents when those recorded both. Checks and mutations refuse a mismatch with
committed history. A
blocked or rejected import adds no review, so reconciliation stays available.
After an accepted review, replay refuses any retained observation of that
assignment, including a reconciled one, as live `assignment observe` does.
Clock accuracy, worker liveness and review claims require independent evidence.

CLI-backed dispatch requires an updated backend for every supported format.
Every dispatch renderer, Grok Build attempt preparation (including a retry) and
replacement output check requires that field. It also requires an exact
lowercase 64-hex `record_sha256` that matches the selected snapshot, with the
same revision and status. An older binary is refused even when both of its
reads agree, because its integrity result can come from a cached active status
that a committed block contradicts. Records in every older supported format
remain readable, checkable and dispatchable with the updated CLI. Offline
`task show` can display a damaged record for diagnosis, and `task check`
reports integrity independently of dispatch. Manual mode remains available.

On records before format 9, a rejected review may cite an object in the
final registry whose registration at the import revision cannot be
established from committed history. If every other validation rule
passes, replay preserves the rejection without confirming that live
validation refused it. When this occurs, `task check` lists the retained
review original IDs in `unconfirmed_legacy_rejections` and explains the
limit in `evidence_limit`. A failed validation rule still confirms a
rejection. An earlier accepted or incomplete `review import`,
`review import-freehand` or `review import-chunked` in the same record ran the
cached registry check on every object its retained original cites. A chunked
import ran it before registering anything. Plain and FreeHand imports ran it
after registering only their own original and transport objects.
Registrations only add objects, so replay treats those objects as registered
for later rejections. This applies only when the exact retained original
parses as the current review specification and passes the live review
structure, including a known category and nonempty description for every
verification entry. An older review shape that the current specification
cannot read, or one that fails that structure, keeps its disposition but
proves nothing. Live validation also refused a review that repeats a finding
ID of an earlier accepted review, before either disposition. Replay applies
the same check to a qualifying original, using the findings recorded before
its import, and refuses the import before it proves a citation or changes
replay state. An incomplete review adds no finding IDs. Under
[finding identity](#finding-identity), replay applies the per-review rule
instead: it checks every prior reference against the keys recorded before
that import, requires the cached findings of each such review to equal its
retained original, requires the record's identity format, and refuses an
accepted or incomplete `schema_version` 2 original whose committed import
result lacks the `finding_identity` agreement. A `schema_version` 2 original
that an earlier engine rejected stays as that engine recorded it, but only
before the first accepted `schema_version` 2 review: that review fences the
record, so every later import result must carry the agreement. In every
record format, the cached findings must be the findings of the accepted
originals in import order, with the same review and ID at each position. Live
validation of a new review reads the replayed findings. Replay also applies
each retained disposition to the finding it selected at its revision. A result
that names a key must agree with its request. A result without one, from an
earlier engine, selects the first finding with that bare ID and is valid only
before the fence. Each cached decision must equal the latest retained decision
for that finding, so a decision cannot move or be copied to another finding.
Replay records these
objects only after that import's transport, eligibility and disposition
checks pass. A failed import proves nothing. A rejection that fails no other
rule and cites only such objects is refused as inconsistent with live
validation. A qualifying original that cites an object missing from the
final registry is refused. Every accepted or incomplete chunked original in
such a record must also cite only objects that are still in the final
registry, even when an unrelated structure rule keeps it from qualifying.
That check reads the entries chunked replay verified and refuses a missing
object without treating any object as registered. A retained
chunked original, in any format, must give every verification entry,
including each position witness, a known category and nonempty description.
Later imports never change how an earlier rejection is classified. Format 9
uses the same provable registration rule for new imports and replay, and that
rule ignores these legacy citations.

### Check a single-turn Antigravity stream

CLI v0.1.8 adds `review agy-single-turn`, an offline check that a
host runs after an ordinary one-turn `agy` process has exited. Released CLI
v0.1.7 and earlier lack it. A build that has it lists
`"agy_single_turn_check": true` in `backend capabilities --json`. It is not a
record operation and accepts only `--input FILE` and `--json`:

```json
{"events":"/absolute/private/host/agy-stdout.ndjson","model":"MODEL","effort":"high","exit_code":0,"invocation":null}
```

`events` is the absolute path of the captured stdout stream, with no symlink
components and at most 8 MiB. `model` and `effort` are the requested values.
`effort` may be `null` or omitted. `exit_code` is the observed process exit.
`invocation` is optional. When supplied, it is the conversation UUID the host
expects. Unknown fields are rejected.

The command uses the stream checks from `review import-chunked` for the
nested Antigravity CLI 1.5.24 and 1.5.25 format. A live one-turn check passed
on 1.5.25. The command requires exit code 0 and an initialization event with
strict permission mode, a matching model, and a CLI conversation UUID. The initialization may report the base model
or the effort-qualified slug. Every event must use the same conversation. A
`user_input` step must precede one `SUCCESS` result with `num_turns: 1` and a
response that is not blank. No event may follow that result. A wrong model or mode,
inconsistent conversation, missing or duplicate result, unsuccessful terminal or
nonzero exit fails with exit 1. Error messages do not quote event contents.

The success data contains `mode: "agy-single-turn-v1"`, the validated
`invocation`, `initialized_model`, `events_sha256`, `response_sha256`,
`response_bytes`, `writes: false`, and `response`. Decoding `response` from
the JSON output gives the exact UTF-8 bytes, including outer whitespace. Save
those bytes at the registered destination. The command launches no provider
and writes nothing. It does not attest runtime effort, filesystem isolation,
authenticated delivery or the review's validity. Import is unchanged. The
skill adapter's `import-review` still checks the position witnesses of an
ordinary Antigravity result, and chunked assignments still require
`review import-chunked`.

## Lifecycle, completion and recovery

```sh
"$CLI" task show --record "$RECORD" --json
"$CLI" task check --record "$RECORD" --json
"$CLI" task activate --record "$RECORD" --input "$INPUT/reason.json" \
  --actor owner --key activate-1 --expect 8 --json
"$CLI" task block --record "$RECORD" --input "$INPUT/reason.json" \
  --actor owner --key block-1 --expect 9 --json
"$CLI" task reconcile --record "$RECORD" --input "$INPUT/reason.json" \
  --actor owner --key reconcile-1 --expect 10 --json
"$CLI" task cancel --record "$RECORD" --input "$INPUT/reason.json" \
  --actor owner --key cancel-1 --expect 11 --json
```

`reason.json` is `{ "reason": "Concrete actor-attributed reason" }`. These
commands illustrate separate transitions, not a script to run in sequence.
States are `prepared`, `active`, `blocked`, `completed`, `cancelled`.
Activation permits prepared/blocked tasks. Completed/cancelled tasks cannot
reopen or mutate except reconciliation. Cancellation does not claim worker
termination. `check` verifies committed object integrity and reports structural
completion blockers; it does not itself complete a task or validate liveness.
Frozen-record inspection, selected export and packet access
remain available when the original live checkout is removed or unavailable.
Their `live_source` observation reports that condition explicitly. Unbound
reconciliation also remains available. A commit-bound task requires source
verification before reconciliation or activation. Capture and new completion
still require the canonical live source, and `check` reports its
unavailability as a completion blocker. Stored original path overlap checks and
any currently resolvable source alias remain enforced.

`reconcile` turns unattached launch intents into `unknown`, preserves other
observations and moves incomplete staging files into quarantine. It never
relaunches, deletes objects, resets deadlines or declares a worker stopped.

Real access, subscription, quota or permission interruption leaves affected work
blocked and unfinished. Preserve failed receipts. If the Codex lead is
unavailable, checkpoint and stop. For a Claude collaborator, the skill presents
Wait for Claude / Continue with an available configured Codex model. The explicit
`assignment handoff` contract and Python helper `handoff --input FILE` are
specified end to end in [quota-aware continuation](../skills/agents-collab/references/backend.md#quota-aware-continuation).
The host must retain the actual owner decision and establish original absence.
The engine requires an interrupted unfinished slot, reconciled absence receipts
and nonempty `decision_evidence` references to registered objects. It does not
verify those objects' type, decision content or human authority; an unrelated
artifact hash satisfies the reference check without proving consent. It can
then record continuation on the exact packet. The operation
preserves observations, results, current partial writer source, deadlines and
review caps; it records a distinct requested model and execution identity.
After a launch by an older binary, the inherited deadline is capped at the
handoff time, as described under [assignments and observations](#assignments-and-observations).
Waiting is not completion. No automatic substitution, alternate account, paid
path or retry exists. Unknown provider usage remains unknown; the record imposes no experiment
call, token, context or quota budgets.

A completion input has the current artifact and exact evidence coverage:

```json
{"artifact":"ARTIFACT","criteria":{"C1":["OBJECT"]},"checks":{"offline-tests":["OBJECT"]},"approvals":{"owner":["OBJECT"]},"reason":"Explain why the approved criteria are met"}
```

```sh
"$CLI" task complete --record "$RECORD" --input "$INPUT/completion.json" \
  --actor owner --key complete-1 --expect 12 --json
"$CLI" task export --record "$RECORD" --input "$INPUT/export.json" --json
```

Completion requires active state, required current-identity reviewer passes,
resolved compatible material findings (a disposition never overrides a current
`changes_required` verdict; only a changed artifact and passing follow-up can), no prepared/launching/running/unknown or
blocked/interrupted assignment, all declared criterion/check/approval references and unchanged
live source identity. Imported evidence may be false; structure cannot establish
real authorization or truthful test outcomes. Evidence bytes should contain the
actual check/approval, not merely a coordinator's assertion.

`export.json` is, for example, `{ "fields": ["state", "revision", "reviews"] }`.
Allowed explicit fields are `spec`, `state`, `revision`, `artifacts`,
`current_artifact`, `packets`, `assignments`, `reviews`, `findings`,
`invalid_results`, `events`, `completion`, `review_extensions`,
`commit_acceptances`, `current_commit_acceptance`. Profiles and raw object directories
are not exported automatically. **Selection is not sanitization:** these records
can contain private paths, model preferences and text. Inspect/redact them before
sharing; the binary cannot determine the intended audience.

## Explicit acceptance of a reviewed commit

A normal Git commit changes HEAD and status even when it commits exactly the
reviewed staged work. Ordinary `check` and `complete` keep their strict frozen
identity checks. The low-level `task accept-commit` operation explicitly binds
the current approved artifact to one exact current descendant commit:

```json
{"artifact":"ARTIFACT","commit":"FULL_CURRENT_HEAD_HASH","authority":"owner","decision_evidence":["OBJECT"],"reason":"Explain the authorized acceptance of the reviewed staged tree"}
```

```sh
"$CLI" task accept-commit --record "$RECORD" --input "$INPUT/accept-commit.json" \
  --actor owner --key accept-commit-1 --expect 12 --json
```

Use the actual revision from the preceding response. The actor must match a
registered decision authority, the reason must be nonempty, and decision evidence
must reference retained objects. These checks establish a declared decision and
attribution, not human authentication or the truth of those evidence bytes. The
host must establish the real authorization and coordinate a quiescent source.

Acceptance requires active or blocked state, all required current-artifact
reviews passing, no unfinished/blocked/interrupted assignment, and resolved
compatible material findings. It does not activate or complete the task. A
blocked task may then be explicitly activated and completed using the original
artifact and existing completion evidence. A disposition cannot override a
current `changes_required` verdict.

Verification requires all of the following on repeated scans:

- The supplied full hash is current HEAD and a strict descendant of frozen HEAD.
- The **complete** current index matches the frozen index, and the entire HEAD
  tree matches that index, including omitted paths.
- Every tracked index path has its committed bytes, type and Git mode in the
  worktree; direct reads detect changes hidden by assume-unchanged or skip-worktree
  flags. Status must also contain no tracked or nonignored untracked changes.
- Every selected working entry still has its reviewed bytes, length, type and
  exact filesystem mode, and is represented by the frozen staged version.
  Selected ignored or unstaged-only evidence cannot be accepted merely because
  other files were committed. Deleted selected entries must remain deleted.

Submodules, unmerged indexes, unsafe paths, case-aliased index paths and
distinct paths resolving to the same filesystem object (including hardlinks)
are refused. Filters or checkout transformations whose working bytes differ from
Git blobs are conservatively refused. This performs no Git writes. The repeated
scans detect observed drift but do not establish an atomic snapshot against an
external editor; coordinated quiescence remains necessary.

The operation appends a content-addressed binding and audit event. Original
artifacts, packets, assignments, reviews, findings, profile, caps and earlier
objects/events remain unchanged. No replacement snapshot or review reset is
needed. `check`, `activate`, `reconcile` and `complete` subsequently verify the
bound post-commit identity and reject later drift (including a later commit with
identical contents). `check` reports drift as a completion blocker. Frozen
inspection and export remain available without the source. A genuinely new
artifact invalidates the active binding and requires its own reviews; historical
bindings remain retained and cannot authorize the new artifact.

Only one active binding is allowed. Identical operation-key retries return the
original receipt under the existing revision/idempotency contract, even after
later source changes; they do not revalidate the source. Use `check` for a fresh
verification. A different request using the same key fails.

## Storage and failure limits

Each task has `state.sqlite3`, `objects/`, `staging/` and `quarantine/`.
Format 1 records include stable identifiers, actor/provenance and UTC times under
a versioned enclosing task state. The first explicit `assignment handoff`
transaction upgrades both SQL marker and enclosing state to format 2; ordinary
records stay format 1. The first explicit `task extend-review` upgrades SQL and
enclosing state to format 3, retaining append-only review allowances separately
from the frozen profile. The first explicit `task accept-commit` upgrades SQL
and enclosing state transactionally to format 4, retaining its post-commit
binding separately from original artifacts. Later handoffs and review amendments
preserve the highest format. An explicit opt-in review task uses format 6.
Sealing an explicit chunked Antigravity packet or recording automatic chunking
at launch upgrades the record to format 7. An existing prototype record upgrades
on its next successful mutation with this engine. Tasks with a FreeHand
reviewer use format 8. Tasks with a chosen or eligible FreeHand writer use
format 9. Accepting the first review under
[finding identity](#finding-identity) moves a format 9 record to format 11 and
earlier formats to format 10; each keeps the replay rules of the format it
came from. Engines without finding identity refuse both, so none can resolve
a reused local ID to the wrong finding. This engine reads formats 1–4 and
6–18. Recording a Grok proposal retry keeps format 13 but adds a receipt
field. Older engines that do not recognize that field refuse the record.
Other formats require an explicit supported migration. Preserve the
original record. Upgrades preserve the saved profile and highest record
format. JSON response envelopes remain schema 1. SQLite stores
the complete typed state in one row with revision and operation-key
constraints. The application verifies the references.

Runtime checks currently allow only local APFS on macOS. Network storage, other
filesystems and other platforms are refused. The configured root must exist;
missing volumes never cause a fallback. Full record paths are resolved and
checked against the source repository and any containing Git repository;
traversal, symlink ancestry and overlapping source/storage targets fail before
record creation. New private directories use 0700 and objects/database use 0600.
This is OS access control, not isolation against the same user or root.

Short SQLite immediate transactions serialize callers, with a five-second busy
wait and revision conflicts requiring inspection. `DELETE` journal mode with
`synchronous=FULL` is used. Exclusive staging writes are flushed, published with
an atomic same-filesystem hard link without replacement, and directory-synced
before database references commit. A crash may leave orphan objects or staging;
committed records must not refer to unpublished bytes. Missing/corrupted objects
block reads/mutations and completion; reconciliation does not fabricate repair.
Keep originals for manual recovery, including uncertain operation responses.

Tests abruptly exit subprocesses after write, flush, publication, before commit
and after commit; retry after a committed-but-unacknowledged operation returns
its cached response. They also inject an ENOSPC error, conflicting concurrent
mutations/imports and external capture drift. Test-only environment hooks are
`AGENTS_COLLAB_FAULT=crash:object-written|crash:object-synced|crash:object-published|crash:before-commit|crash:after-commit`,
`AGENTS_COLLAB_FAULT=no-space`, the same boundary names without `crash:` for
ordinary error injection, and `AGENTS_COLLAB_CAPTURE_PAUSE=test` for a short
capture-race handshake. Leave these unset in normal use. Abrupt process tests
are not power-loss testing or a universal hardware/filesystem durability claim.

No exactly-once external launch guarantee exists without host cooperation. The
optional skill adapter and offline installer integrate local records with the
host-led procedure. They add no model dispatcher, deadline supervisor, filesystem
sandbox, source restore, implicit routing, daemon or MCP server.
