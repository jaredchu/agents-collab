# Installation and usage guide

Start with interactive Freehand for an explicit review of an existing change.
Other leads are best effort. The [earlier preview.13 beta](#explicit-review-beta) is a
separate Codex CLI qualification on macOS arm64.
See the [README](../README.md#what-it-is-not) for the current limits.

## 1. Install the package folder

### Freehand setup

Choose the [preview.19 ZIP](#from-the-release-zip) or the tagged checkout
below. Install the skill only once. For a checkout, set `source_root` to the
absolute path of the `v0.2.0-preview.19` checkout and run this from a trusted target project.
Use Python 3.9+ and [Freehand CLI](https://github.com/microsoft/FreeHand).
For an upgrade, stop active workers. Verify the new package first, then move
the existing skill folder to a backup outside skill discovery directories.
Use the ZIP itself with the ZIP command or the source root with the checkout
command. Both refuse to overwrite an existing destination.

From a checkout:

```sh
python3 - "$source_root" <<'PYTHON'
from pathlib import Path
import shutil, sys
source = Path(sys.argv[1]) / "skills" / "agents-collab"
if not source.is_absolute() or not (source / "SKILL.md").is_file():
    raise SystemExit("Set source_root to the Agents Collab source checkout")
shutil.copytree(source, ".agents/skills/agents-collab", ignore=shutil.ignore_patterns("__pycache__", "*.pyc"))
PYTHON
```

After either installation, run `freehand` and trust only the intended project. Check `freehand skills`
from its root. Start a fresh session after installation. For project-local
setup, run the [profile wizard](#2-create-or-keep-a-profile) and status check
from the project root using these paths instead of the user paths below:

```sh
python3 .agents/skills/agents-collab/scripts/setup_profile.py
python3 -B .agents/skills/agents-collab/scripts/backend.py status
```

Keep the current lead (`host` / `current` / `inherit`). If a profile already
exists, keep it and check its routing before dispatch. Match the selected mode:

- **Manual:** choose one `claude-cli` reviewer with existing authorized access.
- **CLI:** for a separate [Freehand reviewer](#add-an-experimental-freehand-reviewer),
  use a compatible backend built from the same source. Check
  `agents-collab backend capabilities --json` for `finding_identity: 1` and `freehand-cli` before dispatch. A release
  version string alone is not sufficient. Never switch modes to bypass a failure.

Do not select `codex-native` without native delegation tools. If a required
reviewer is unavailable, keep its slot pending. The lead cannot review its own
work independently. Ask explicitly, for example:

```text
Read the agents-collab skill and request an independent review of docs/proposal.md using my profile. Report findings without editing the project.
```

Check the returned artifact, findings and receipt. Resume from existing records
without repeating a completed review. An interrupted review is not a pass.
This setup is for interactive review, not unattended jobs or automatic activation.
See [Freehand lead checks](project-context.md#freehand-lead-checks) for tested limits.

### One command for Codex

This is the older preview.13 workflow, not the Freehand installation.

Installation needs Node.js 22.20+ (including `npx`) and Git. The profile setup
wizard and validator also require Python 3.9+. Install with:

```sh
npx skills add jaredchu/agents-collab@v0.2.0-preview.13 --skill agents-collab --global --agent codex
```

This uses [Vercel’s Skills CLI](https://github.com/vercel-labs/skills) to install
the tagged release to `~/.agents/skills/agents-collab`, available across your
projects. Running it again can replace existing skill files. See the
[tagged preview.13 guide](https://github.com/jaredchu/agents-collab/blob/v0.2.0-preview.13/docs/guide.md#manual-installation)
for that release’s guarded copy. The command does not create or overwrite
`~/.config/agents-collab/profile.json` or configure model access.

For this older installation, follow the user-level instructions under
[profile setup](#2-create-or-keep-a-profile). Do not pair its skill with a
preview.14, preview.15, preview.16, preview.17, preview.18 or preview.19 backend.

### Optional executable backend

The manual workflow needs no executable backend. To enable local snapshots,
sealed packets and structural lifecycle records, use the separately packaged
[preview.19 Rust backend and installer](cli.md#optional-backend-installation)
with the matching skill. Its setting
is `~/.config/agents-collab/backend.json`; installation and enablement preserve
the collaboration profile. This does not add automatic model dispatch or make
unprompted skill selection reliable.

### Manual installation

The ZIP and checkout routes below need Python 3.9+ and no Node.js.

Install only the skill package. In a repository checkout it is
`skills/agents-collab/`; the downloadable ZIP extracts to `agents-collab/`.
The website, tests and notes are not part of the skill.

The package is licensed under the MIT License and includes its own `LICENSE`
file; keep it with the installed folder when you copy or redistribute it. The
source repository is https://github.com/jaredchu/agents-collab
(license: https://github.com/jaredchu/agents-collab/blob/main/LICENSE).

### From the release ZIP

Save the [preview.19 skill ZIP](https://github.com/jaredchu/agents-collab/releases/download/v0.2.0-preview.19/agents-collab-skill.zip).
Check its entry in the [release SHA256SUMS](https://github.com/jaredchu/agents-collab/releases/download/v0.2.0-preview.19/SHA256SUMS).
From your trusted project root, run the following command. Adjust the first
line to match the download location. It checks the ZIP digest before copying
and refuses an existing destination, including a symlink.

```sh
python3 - "$HOME/Downloads/agents-collab-skill.zip" <<'PYTHON'
import hashlib, io, shutil, sys, tempfile, zipfile
from pathlib import Path

archive = Path(sys.argv[1]).read_bytes()
expected = "a1730948d128ac9fc060459b475d4c2a7f2a0baae1247ba8a4acc7c41bd91b7d"
if hashlib.sha256(archive).hexdigest() != expected:
    raise SystemExit("Not the preview.19 skill ZIP; nothing copied")
dest = Path(".agents/skills/agents-collab")
if dest.exists() or dest.is_symlink():
    raise SystemExit("Existing skill left unchanged")
with tempfile.TemporaryDirectory() as tmp:
    with zipfile.ZipFile(io.BytesIO(archive)) as bundle:
        bundle.extractall(tmp)
    shutil.copytree(Path(tmp) / "agents-collab", dest)
PYTHON
```

Return to [Freehand setup](#freehand-setup) for discovery, setup and backend
selection. A profile and an existing provider login are separate from the skill.

### From a repository checkout

Use the [Freehand project copy](#freehand-setup) with the `v0.2.0-preview.19`
checkout instead of the ZIP.

### Copy to the user skills directory

For the earlier Codex beta only, see the [tagged manual installation guide](https://github.com/jaredchu/agents-collab/blob/v0.2.0-preview.13/docs/guide.md#manual-installation).
Do not use the user-level example paths for the project-local Freehand install.

## 2. Create or keep a profile

The profile holds personal choices: models, transports, reasoning requests,
routing, review recipes, time targets and a private records root. It lives
outside every project:

```text
~/.config/agents-collab/profile.json
```

### Interactive setup (recommended)

From the trusted Freehand project root, run:

```sh
python3 .agents/skills/agents-collab/scripts/setup_profile.py
```

For a user-level installation, run `python3 ~/.agents/skills/agents-collab/scripts/setup_profile.py`.
Use `.agents/skills/` instead of `~/.agents/skills/` in the helper commands
below when using the project-local copy. The wizard:

- keeps the lead as your current session (`host`, `current`, `inherit`); it
  cannot switch the lead's model or reasoning;
- asks whether the current lead or a delegated writer handles substantial work,
  and for a delegate its exact model ID and transport (`codex-native` or
  `claude-cli`);
- asks how many independent reviewers to configure (zero or more), with the same
  details for each and the additional `antigravity-cli` and `grok-build-cli`
  transports. Both require CLI records. A separate [Freehand reviewer](#add-an-experimental-freehand-reviewer)
  also requires CLI records and is configured by hand, not in the wizard;
- offers `interface-default`, `inherit`, `auto`, common named levels, and custom
  lowercase levels for each delegate. The wizard checks the profile structure.
  Model and interface support are checked before dispatch;
- with reviewers, asks whether consequential work requests one reviewer from the
  pool by default. With several reviewers, it offers `all-reviewers` as the
  name for a recipe that lists them all;
- asks for a profile label and a private records root (default
  `~/.local/state/agents-collab`).

It uses advisory example time targets, `supported-control` and
`existing-authorized-access`; edit the file afterwards to change those. It
validates the result with the bundled validator, shows a preview and the target
path, and writes only after you confirm, with mode 0600. It asks for no
credentials and calls no model or service.

Options: `--dry-run` previews without writing; `--output PATH` writes another
file; `--replace` allows replacing an existing profile after confirmation.
Without `--replace` an existing profile is left unchanged, and a symlink or
nonregular file at the target is never followed or replaced. A generated profile
is structurally valid, but it does not prove model access, supported effort,
permissions or that records resolve outside your projects.

### Manual templates

To write the profile by hand instead, start from a template. Two exist:

- **Solo** (`examples/profile.example.json`, inside the installed package): the
  lead works alone, with no delegated agents and no default review. It is
  included in both the ZIP and the checkout, so no extra download is needed, and
  it passes validation as shipped.
- **Writer plus review** (`writer-review.profile.example.json`): a delegated
  writer plus one reviewer for consequential work. It is **not** in the package.
  Its model fields are `<writer-model-id>` and `<reviewer-model-id>`. Those
  angle-bracket placeholders deliberately **fail** validation until you replace
  them with exact model identifiers that you actually have access to.

### Choose one template

Run **one** of these selection lines, in the shell where you will run the copy
block below.

Solo template, for either package source (any working directory; uses the
installed copy from step 1, so adjust the path if you installed elsewhere):

```sh
collab_profile_example="$HOME/.agents/skills/agents-collab/examples/profile.example.json"
```

Writer-plus-review template, ZIP route: save
https://agents-collab.com/downloads/writer-review.profile.example.json (its
SHA-256 entry is in the same `SHA256SUMS` file), then run this from the folder
where you saved it:

```sh
collab_profile_example="writer-review.profile.example.json"
```

Writer-plus-review template, checkout route: run this from the checkout root,
where the file is
[`docs/examples/writer-review.profile.example.json`](examples/writer-review.profile.example.json):

```sh
collab_profile_example="docs/examples/writer-review.profile.example.json"
```

### Copy the template only if no profile exists

**Preserve an existing profile.** Continue in the **same shell and working
directory** so `collab_profile_example` remains set and resolves:

```sh
mkdir -p ~/.config/agents-collab
if [ ! -f "$collab_profile_example" ]; then
  echo "Choose a profile template first; nothing was copied" >&2
elif [ -e ~/.config/agents-collab/profile.json ] || [ -L ~/.config/agents-collab/profile.json ]; then
  echo "profile exists; leaving it unchanged" >&2
else
  cp "$collab_profile_example" ~/.config/agents-collab/profile.json
  chmod 600 ~/.config/agents-collab/profile.json
fi
```

Then edit `~/.config/agents-collab/profile.json`. With the writer-plus-review
template, replace both placeholders before validating. Its full contents are:

```json
{
  "version": 1,
  "name": "writer-plus-review-example",
  "agents": {
    "lead": {"model": "current", "transport": "host", "reasoning": "inherit"},
    "writer": {"model": "<writer-model-id>", "transport": "claude-cli", "reasoning": "interface-default"},
    "reviewer": {"model": "<reviewer-model-id>", "transport": "codex-native", "reasoning": "interface-default"}
  },
  "routing": {"small_writer": "current-session", "substantial_writer": "writer"},
  "review": {
    "on_consequential_work": "single",
    "candidates": ["reviewer"],
    "prefer_different_model": true,
    "recipes": {},
    "max_followup_rounds": 1
  },
  "effort_check": "supported-control",
  "access": "existing-authorized-access",
  "bounds": {"enforcement": "advisory", "writer_minutes": 30, "reviewer_minutes": 10, "review_output_words": 800},
  "records_root": "~/.local/state/agents-collab"
}
```

Notes on the fields that cause the most confusion:

- `"model": "current"` with `"transport": "host"` means the lead session you are
  already in. The skill cannot switch the lead's model or reasoning level.
- For a delegate, `inherit` copies the lead session's captured effort,
  `interface-default` keeps the delegate interface's setting, and `auto` picks
  Medium or High by scope. You can also name a supported lowercase level.
  [Profile reasoning rules](../skills/agents-collab/references/configuration.md#lead-effort-inheritance)
- `bounds.enforcement: "advisory"` labels time targets as advisory. `"required"`
  means each assignment needs a real supervisor, such as a subprocess timeout;
  a prompt is not enforcement.
- `records_root` must be outside your projects. Before creating records, the lead
  must resolve the final task directory and confirm it does not overlap the
  project. The validator cannot check that.

The full contract is in
[`references/configuration.md`](../skills/agents-collab/references/configuration.md).
Use the [model reference](model-reference.md) to compare published capabilities
and decide which eligible models to evaluate for each role.

### Use a named review recipe

For manual setup, configure the reviewer agents first, then list their names
under an alias in `review.recipes`, for example
`{"all-reviewers": ["reviewer1", "reviewer2"]}`. A recipe is used when you
name it or when an applicable policy calls for it. Use the alias saved in your
profile. If you kept or created `all-reviewers`, ask:

```text
Use $agents-collab with my "all-reviewers" recipe to review docs/proposal.md. Report findings without editing project files.
```

### Add an Antigravity reviewer

With an authenticated Antigravity CLI, check `agy models` for accessible model
slugs. In an existing profile, add an `agents` entry and an explicit
`review.recipes` entry that references your existing independent reviewer.
For example, an account with Gemini 4 Hydrogen (High) can add these entries:

```json
{
  "agents": {
    "hydrogen": {
      "model": "gemini-4-hydrogen-high",
      "transport": "antigravity-cli",
      "reasoning": "interface-default"
    }
  },
  "review": {
    "recipes": {
      "two-reviewers": ["astra", "hydrogen"]
    }
  }
}
```

Merge these entries into your existing fields and use the reviewer name
already in your profile. For example, ask “Use Agents Collab and the
`two-reviewers` recipe to review this change.”

Antigravity review requires the [optional backend](cli.md#optional-backend-installation)
to be enabled. Pair preview.19 with CLI `0.1.12`. Check `agents-collab backend
capabilities --json` for `finding_identity: 1` and `antigravity-cli`. Chunked
review needs `agy_chunk_import`; automatic selection also needs `agy_auto_chunks`.
Put a trusted, supported `agy` on `PATH` before assignment. `start`
runs this probe before it creates any task state and refuses a build that does
not advertise the transport. Manual mode blocks this transport: `backend.py
status` lists it under `blocked_transports`.

The backend renders the review message from the sealed packet and frozen
files. It builds launch arguments from the recorded assignment and resolved
effort. `import-review` accepts only a result that echoes every position
witness. The reviewer gets a
strict per-run tool policy with denials and runs from an empty private
workspace. The effort is bound too. If the model slug ends in an effort level,
such as `-high`, the assignment's resolved effort must match it. With
`inherit`, that is the lead effort the host supplies. The backend refuses a
mismatch before it records launch intent. `interface-default` passes no
`--effort` flag. See the
[Antigravity review procedure](../skills/agents-collab/references/review-protocol.md#fresh-antigravity-cli-review).

### Add a Grok Build reviewer

Use a compatible backend that advertises `grok-build-cli`. Check the exact
model with `grok models` under the isolated review configuration and use an
existing OAuth sign-in. The synthetic pilot used this profile entry.

```json
"grok-reviewer": {
  "model": "grok-4.7",
  "transport": "grok-build-cli",
  "reasoning": "medium"
}
```

Select the reviewer explicitly for a bounded packet. The
[Grok Build review procedure](../skills/agents-collab/references/review-protocol.md#fresh-grok-build-cli-review)
covers the sandbox check, prompt file and terminal-stream import.

### Add an experimental Grok Build writer

Use the preview.19 skill with the verified macOS arm64 CLI `0.1.12`.
Check `agents-collab backend capabilities --json`
for `grok_writer: 2` and, before resuming an interrupted file turn,
`grok_writer_recovery: 1`. Proposal retry is different: it requires
`grok_proposal_retry: 1` and explicit owner approval. Only a declared
decision authority may initiate it after confirming the first process is
gone and checking the other [retry prerequisites](cli.md#run-and-complete-an-authenticated-grok-writer-proposal).
Older CLIs cannot replay a record containing a retry. Add a separate entry
under `agents` in the private profile:

```json
"grok-writer": {
  "model": "grok-4.7",
  "transport": "grok-build-writer",
  "reasoning": "medium"
}
```

Select `grok-writer` explicitly as the writer for a supervised task. Keep it
out of reviewer slots and writer recipes. Use Grok Build 1.0.106 or 1.0.116
and keep that same version through recovery. A proposal is not approval.
The host checks each replacement before a one-time grant, verifies readback,
runs separate acceptance checks and requests independent review. Follow the
[writer procedure](cli.md#run-and-complete-an-authenticated-grok-writer-proposal).

### Add an experimental FreeHand reviewer

Use a compatible skill and backend pair. For [Freehand as lead](#freehand-setup),
use the [preview.19 pair](cli.md#optional-backend-installation) with
`finding_identity: 1`. The earlier preview.13 backend predates that change.
Confirm that `backend capabilities --json` lists `freehand-cli` and advertises
`freehand_artifact_reference` and `freehand_packet_reference` for short
review references. The skill expects a separately installed FreeHand CLI
0.1.5. Add an agent entry to a private profile and choose a model available
through the authorized FreeHand connection.

```json
{
  "model": "<exact-model-id>",
  "transport": "freehand-cli",
  "reasoning": "auto"
}
```

Select the agent explicitly as a reviewer. Prepare a fresh, host-contained
FreeHand process and use the existing sign-in. The
[FreeHand review procedure](../skills/agents-collab/references/review-protocol.md#fresh-freehand-cli-review)
covers dispatch, evidence capture and import.

### Add an experimental FreeHand writer

Live delegated editing is on hold pending tool and isolation checks. A
capability is not evidence of isolation. For offline fixtures, use the
matching preview.19 pair and confirm `freehand_writer: true`
in `backend capabilities --json`. Define an agent using the
[`freehand-cli` profile entry above](#add-an-experimental-freehand-reviewer).
Select the agent explicitly with `start --writer AGENT` or put it in an
opt-in `routing.writer_recipes` list and select that recipe at task start.
A recipe can advance to FreeHand before launch. Quota continuation after
launch still uses the recorded Claude-to-Codex route.

Start in a disposable checkout with a small editable scope and independent
acceptance checks. Use a fresh host-contained FreeHand process that grants
write access to the assigned files and isolates its tools from credentials.
Follow the [FreeHand writer procedure](../skills/agents-collab/references/review-protocol.md#freehand-cli-writer)
for dispatch, verified completion and the review handoff.

### Migrate an existing Cursor profile

The `cursor-cli` transport is retired. Select an available reviewer explicitly.
Remove or replace **every** `cursor-cli` entry in `agents`, including unused
ones. Update reviewer candidates and recipes, then [validate the profile](#3-validate-the-structure).
For Grok Build, follow [the Grok reviewer setup](#add-a-grok-build-reviewer).
No profile is rewritten automatically. Historical records retain their original
transport and remain readable.

## 3. Validate the structure

Profile validation requires Python 3.9+, with either installation method.

Run the validator from the trusted project root. For a user-level installation,
replace `.agents/skills/` with `~/.agents/skills/`.

```sh
python3 .agents/skills/agents-collab/scripts/validate_profile.py ~/.config/agents-collab/profile.json
```

An unedited solo template exits 0. An unedited writer-plus-review template exits
1 and names the two placeholder model fields; it exits 0 once you replace them
with exact model identifiers and the rest of the structure is valid. The setup
wizard already runs these checks before saving; rerun the validator after any
hand edit.

| Exit | Meaning |
| --- | --- |
| 0 | The file matches the v1 structure |
| 1 | Invalid content: malformed JSON, invalid UTF-8, too large, or structural issues listed by field |
| 2 | Unreadable or nonregular input, or a usage error |

A pass is **structural only**. It does not check that a model identifier exists,
that you can access it, that a reasoning level is supported, permissions, or
where records resolve. Diagnostics name fields without echoing their values.

## 4. Invoke it

### Explicit review in Freehand

In a fresh Freehand session, substitute your change for the example path:

```text
Read the agents-collab skill and request an independent review of docs/proposal.md using my profile. Report findings without editing the project.
```

Check the frozen change, findings and receipt. Interrupted work stays
incomplete. Reconcile the original invocation before considering a retry.

For a review-only request, return the findings and stop. A valid review
with `changes_required` is a delivered review, not an approved artifact.
With CLI records, keep the record open. If the owner authorizes a repair,
use the same record and remaining follow-up allowance. Do not change files
just to unlock completion. See the [recorded Freehand example](../skills/agents-collab/references/backend.md#initial-cycle)
for `claude-dispatch --packet-only` in preview.19. Check the actual startup
inventory and event stream; disabling tools is not filesystem isolation.
No record CLI upgrade is needed from 0.1.12.

### Explicit-review beta

The following instructions apply to the earlier preview.13 Codex workflow.

Use Codex CLI on macOS arm64 with manual records and one configured
`claude-cli` reviewer. Use the existing Claude CLI login and select a model
and effort setting available on that login. The backend status check reports
`mode: manual` when the selected backend settings are absent. See
[backend setup and status](cli.md#optional-backend-installation).

Invoke the skill explicitly and name the change you want reviewed.

```text
Use $agents-collab to get an independent review of docs/proposal.md using my profile's default reviewer selection. Report findings without editing project files.
```

Codex freezes the existing change, sends the packet to a fresh reviewer, and
retains findings and the terminal receipt against that artifact. An interrupted
review stays incomplete during reconciliation of the original invocation. In
qualification, a fixture adapter interrupted the real Claude CLI and supplied
process evidence for the reconciliation.
[Qualification evidence](project-context.md#preview9-explicit-review-beta-qualification)

### Experimental workflows

```text
Use $agents-collab to implement the export change, with independent review before I merge.
```

```text
Use $agents-collab with profile ~/.config/agents-collab/team-review.json for this refactor.
```

Automatic selection depends on the skill's description and on how your host
chooses skills for a task. It is not an always-on hook, and the pilots did not
establish reliable unprompted routing. Small solo work should normally stay with
the lead and create no records.

## Optional commit attribution

Enable commit attribution through a Git preference in one repository or
across your repositories. The same helper prepares missing credit for
collaborative and standalone commits. See the
[commit attribution policy and setup](../skills/agents-collab/references/commit-attribution.md).

## 5. Native settings stay separate

Your host's own configuration sets the lead model, reasoning level and subagent
defaults. The profile tells the skill what to **request and check** for delegated
work; it does not edit host settings or change the running lead. Using the skill
should never require changing global configuration or bypassing permissions.

## 6. What to expect in a run

1. The lead reads project instructions and the profile, then validates it.
2. It classifies the task. Small work stays solo unless review is required.
3. For delegated work, it confirms model, access and controls before launch, and
   records requested settings separately from what the interface accepted.
4. Reviewers get a neutral packet and the same frozen artifact.
   Frozen review inputs let reviewers assess the same version.
   The host separately establishes tool restrictions and
   filesystem access boundaries.
5. The writer handles findings. Rounds stop at the configured cap; unresolved
   material issues are reported, not waived.
6. Private records go under `records_root`; the project receives durable outcomes.

If a required model, effort or access path is unavailable, the lead reports it
instead of silently substituting another model or paid access. A quota-unavailable
lead checkpoints and stops. For an interrupted Claude collaborator, keep
the slot pending. Only a host with native delegation can offer continuation
with an available configured Codex model;
only an explicit evidenced choice and confirmed original absence permit the
[recorded continuation](../skills/agents-collab/references/backend.md#quota-aware-continuation).
Waiting retains an unfinished stage; defaults and frozen experiment conditions
never switch silently.

## Uninstall

Remove `~/.agents/skills/agents-collab` (or wherever you installed it). Your
profile and private records are separate; delete them only if you no longer want
them.
