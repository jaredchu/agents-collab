#!/usr/bin/env python3
"""Optional local record backend; host retains all model dispatch and decisions.

Absent backend.json means manual mode. No automatic installation, dispatch,
retry or fallback. Outputs and operation traces stay in the task's private host/
folder alongside the CLI's collaboration/ record. Python 3.9+, standard library.
"""
from __future__ import annotations

import argparse
import json
import os
import re
import selectors
import shutil
import signal
import stat
import subprocess
import sys
import time
import uuid
import secrets
from pathlib import Path
from urllib.parse import quote

# A script invocation may be a read-only probe or renderer.
if __name__ == "__main__":
    sys.dont_write_bytecode = True

import install_backend as safe
import agy_chunks
import grok_acp
import grok_writer
import validate_profile as validator

DEFAULT_PROFILE = Path.home() / ".config/agents-collab/profile.json"
MAX_INPUT = 8 * 1024 * 1024


def encoded(value):
    return (json.dumps(value, ensure_ascii=False, indent=2) + "\n").encode("utf-8")


def nonempty(value):
    if not value or not value.strip():
        raise ValueError("nonempty text is required")
    return value


def component(value):
    if not re.fullmatch(r"[A-Za-z0-9][A-Za-z0-9_-]{0,39}", value):
        raise ValueError("project/task/requirement names must use letters, digits, '_' or '-'")
    return value


def project_component(value):
    if (len(value) > 40 or not all(
            re.fullmatch(r"[A-Za-z0-9][A-Za-z0-9_-]*", part)
            for part in value.split("."))):
        raise ValueError("project names must be 1-40 characters: dot-separated segments starting with a letter or digit and containing letters, digits, '_' or '-'")
    return value


def relative(value):
    if (not value or value.startswith("/") or "\\" in value
            or any(ord(c) < 32 or ord(c) == 127 for c in value)
            or any(p in {"", ".", "..", ".git"} for p in value.split("/"))):
        raise ValueError("expected exact normalized relative source path")
    return value


def git(repo, *args):
    result = subprocess.run(["git", "-C", str(repo), *args], capture_output=True,
                            env={**os.environ, "GIT_OPTIONAL_LOCKS": "0"})
    if result.returncode:
        raise ValueError("Git inspection failed")
    return result.stdout


def repository(path):
    if not Path(path).is_absolute():
        raise ValueError("repository must be canonical absolute Git root")
    path = safe.safe_path(path)
    if not path.is_dir() or path.resolve() != path:
        raise ValueError("repository must be canonical absolute Git root")
    if git(path, "rev-parse", "--show-toplevel").decode().strip() != str(path):
        raise ValueError("repository must be Git root")
    git(path, "rev-parse", "--verify", "HEAD")
    return path


def overlap(left, right):
    return left == right or left in right.parents or right in left.parents


def require_outside_git(path):
    """Accept ordinary Git absence only, including for a prospective directory."""
    if os.environ.get("GIT_DIR") or os.environ.get("GIT_WORK_TREE"):
        raise ValueError("explicit GIT_DIR or GIT_WORK_TREE prevents private storage validation")
    ancestor = path
    while True:
        try:
            ancestor.stat()
        except FileNotFoundError:
            ancestor = ancestor.parent
        else:
            break
    for directory in (ancestor, *ancestor.parents):
        try:
            (directory / ".git").lstat()
        except FileNotFoundError:
            continue
        raise ValueError("private task storage must be outside every Git repository")

    # Probe the actual path with no inherited Git discovery ceiling. Git also
    # detects bare repositories.
    env = {key: value for key, value in os.environ.items() if not key.startswith("GIT_")}
    env.update(LC_ALL="C", GIT_OPTIONAL_LOCKS="0", GIT_DISCOVERY_ACROSS_FILESYSTEM="1")
    probe = subprocess.run(["git", "-C", str(ancestor), "rev-parse", "--git-dir"],
                           capture_output=True, env=env, timeout=10)
    if probe.returncode == 0:
        raise ValueError("private task storage must be outside every Git repository")
    if (probe.returncode != 128 or probe.stdout or probe.stderr.strip() !=
            b"fatal: not a git repository (or any of the parent directories): .git"):
        raise ValueError(f"could not establish private task storage is outside Git: {path}")


def storage_paths(profile, project, task, repo):
    # The configured root may intentionally be a symlink to an existing volume.
    # Resolve it once; every task/host child still rejects symlink ancestry.
    base = Path(profile["records_root"]).expanduser().resolve(strict=True)
    safe.safe_path(base)
    if not base.is_dir() or base == Path.home().resolve():
        raise ValueError("configured records root must already exist and be dedicated")
    task_root = safe.safe_path(base / project_component(project) / component(task))
    if overlap(task_root, repo):
        raise ValueError("private task storage overlaps the source repository")
    record = safe.safe_path(task_root / "collaboration")
    host = safe.safe_path(task_root / "host")
    require_outside_git(record)
    require_outside_git(host)
    return record, host


def load_profile(path):
    return load_profile_document(path)[0]


def load_profile_document(path):
    text = validator.read_profile_text(str(path))
    issues = validator.check_text(text)
    if issues:
        raise ValueError("invalid saved profile: " + "; ".join(str(issue) for issue in issues))
    return validator.parse_text(text), safe.digest(text.encode("utf-8"))


def selected_config(config):
    path = safe.safe_path(config)
    if not path.exists():
        return None
    try:
        data = safe.read_config(path)
    except ValueError:
        supplied = safe.strict_json(safe.read_regular(path, 16384))
        if isinstance(supplied, dict) and "agents" in supplied:
            raise ValueError(
                "collaboration profile supplied as --config; pass it with --profile FILE. "
                "--config selects only backend.json; omit --config to use the default "
                "backend selector. Nothing was selected or changed; no manual fallback"
            ) from None
        raise
    binary = safe.safe_path(data["binary"])
    if not binary.is_file() or not os.access(binary, os.X_OK):
        raise ValueError("configured CLI binary is unavailable; no manual fallback")
    data["binary"] = binary
    return data


def selected_backend(config):
    data = selected_config(config)
    return data["binary"] if data is not None else None


def decode_response(result):
    try:
        response = safe.strict_json(result.stdout)
    except (ValueError, UnicodeError):
        raise ValueError("CLI returned non-JSON output; inspect retained operation traces") from None
    if result.returncode != 0 or not response.get("ok"):
        message = response.get("error", {}).get("message", "CLI operation rejected")
        raise ValueError(message + "; no retry was attempted")
    return response["data"]


class Backend:
    def __init__(self, args):
        self.args = args
        config = selected_config(args.config)
        if config is None:
            raise ValueError("manual mode: explicitly install/enable the optional CLI before backend commands")
        self.binary = config["binary"]
        self.record = None
        self.host = None
        self.workflow = None
        self.steps = []

    def decoded(self, result):
        """Decode one record CLI response, naming the upgrade an older CLI needs for this record.

        A CLI without finding identity refuses a record in format 10 or 11 when it opens it. A
        format 9 record that retains a blocked review under the contract still opens, so task
        show can succeed, and the refusal comes from the replay that task check and every
        mutation run first. Both reads, and nothing else, get the upgrade instruction.
        """
        try:
            return decode_response(result)
        except ValueError as exc:
            if (any(marker in str(exc) for marker in OLDER_CLI_IDENTITY_REFUSALS)
                    and not finding_identity_agreed(read_capabilities(self.binary))):
                raise ValueError(f"{exc}. {FINDING_IDENTITY_RECORD_UPGRADE}") from None
            raise

    def call(self, entity, action, record=None):
        target = record or self.record
        result = subprocess.run([str(self.binary), entity, action, "--record", str(target), "--json"],
                                capture_output=True)
        return self.decoded(result)

    def bind(self, record):
        self.record = safe.safe_path(record)
        state = self.call("task", "show")["record"]
        spec = state["spec"]
        # Inspection may work without the live checkout; overlap uses original path.
        repo = safe.safe_path(spec["repository"])
        expected, self.host = storage_paths(state["profile"], spec["project"], spec["task"], repo)
        if self.record != expected:
            raise ValueError("record does not match saved profile task layout")
        return state

    def begin(self, command):
        safe.private_dir(self.host)
        self.workflow = self.host / ("workflow-" + uuid.uuid4().hex + ".json")
        self.workflow_data = {"command": command, "status": "incomplete", "steps": self.steps,
                              "note": "A multi-operation helper is not atomic. Inspect show/check and the last committed step before continuing; never rerun the whole helper blindly."}
        self.save_workflow()

    def save_workflow(self):
        safe.atomic_write(self.workflow, encoded(self.workflow_data), replace=self.workflow.exists())

    def finish(self):
        self.workflow_data["status"] = "finished"
        self.save_workflow()

    def output_path(self, value, *, registered=False):
        path = safe.safe_path(value)
        if self.host not in path.parents:
            raise ValueError("output must be inside this task's private host directory")
        if any(part.casefold() == ".git" for part in path.relative_to(self.host).parts):
            raise ValueError("output path may not use a .git component")
        if registered and str(path) != value:
            raise ValueError("registered output destination must be a canonical absolute path")
        if path.exists():
            if registered:
                raise ValueError("registered output destination already exists; reconcile worker state before dispatch")
            raise ValueError("output already exists; choose a new private output path")
        require_outside_git(path.parent)
        return path

    def mutation(self, entity, action, value=None, raw=None, create=False, *, expected_revision=None):
        if raw is None:
            raw = encoded(value)
        # Use the checked revision when the decision depends on a specific snapshot.
        operation = uuid.uuid4().hex
        folder = safe.private_dir(self.host / ("operation-" + operation))
        input_path = folder / "input.json"
        safe.atomic_write(input_path, raw)
        revision = expected_revision
        if revision is None:
            revision = 0 if create else self.call("task", "show")["revision"]
        argv = [str(self.binary), entity, action, "--record", str(self.record),
                "--input", str(input_path), "--actor", self.args.actor, "--key", operation,
                "--expect", str(revision), "--json"]
        if create:
            argv += ["--profile", str(safe.safe_path(self.args.profile))]
        safe.atomic_write(folder / "request.json", encoded({"argv": argv, "input_sha256": safe.digest(raw)}))
        self.steps.append({"operation": operation, "command": f"{entity} {action}",
                           "trace": str(folder), "status": "incomplete"})
        self.save_workflow()
        # Store stdout/stderr even on a rejected operation or interrupted helper.
        out_fd = os.open(folder / "stdout", os.O_WRONLY | os.O_CREAT | os.O_EXCL, 0o600)
        err_fd = os.open(folder / "stderr", os.O_WRONLY | os.O_CREAT | os.O_EXCL, 0o600)
        with os.fdopen(out_fd, "wb") as out, os.fdopen(err_fd, "wb") as err:
            result = subprocess.run(argv, stdout=out, stderr=err)
        self.steps[-1]["exit_code"] = result.returncode
        self.save_workflow()
        stdout = safe.read_regular(folder / "stdout", 64 * 1024 * 1024)
        response = self.decoded(subprocess.CompletedProcess(argv, result.returncode, stdout))
        self.steps[-1]["status"] = "committed"
        self.save_workflow()
        return response

    def frozen(self, object_id):
        if not re.fullmatch(r"[0-9a-f]{64}", object_id):
            raise ValueError("invalid immutable object identity")
        raw = safe.read_regular(self.record / "objects" / object_id, 64 * 1024 * 1024)
        if safe.digest(raw) != object_id:
            raise ValueError("immutable object hash mismatch")
        return raw


def read_capabilities(binary):
    """Return only a recognized read-only capability response."""
    try:
        probe = subprocess.run([str(binary), "backend", "capabilities", "--json"],
                               capture_output=True, timeout=15)
        data = decode_response(probe)
        if (type(data.get("capabilities")) is int and data["capabilities"] == 1
                and data.get("writes") is False
                and isinstance(data.get("transports"), list)
                and all(isinstance(name, str) for name in data["transports"])):
            return data
    except (ValueError, OSError, AttributeError, KeyError, TypeError, subprocess.SubprocessError):
        pass
    return {}


def require_freehand_writer(binary, data=None):
    data = read_capabilities(binary) if data is None else data
    if data.get("freehand_writer") is not True:
        raise ValueError("configured backend does not report FreeHand writer support. Build and enable a CLI "
                         "with the freehand_writer capability before routing, dispatching or completing a "
                         "freehand-cli writer")


def require_agy_writer(binary, version=2):
    capability = read_capabilities(binary).get("agy_writer")
    if type(capability) is not int or capability not in (2, 3, 4) or capability < version:
        raise ValueError(f"configured CLI lacks Agy writer contract version {version}")


def agy_writer_version(scope, create_with_scratch=False):
    if create_with_scratch:
        return 4
    return 3 if len(scope) == 2 else 2


def reserve_agy_writer(backend, observed, spec):
    require_agy_writer(backend.binary,
                       agy_writer_version(spec["editable_scope"], spec.get("agy_create_with_scratch", False)))
    observed["agy_launch_nonce"] = secrets.token_hex(32)
    return backend.mutation("writer", "launch-agy", observed)


def require_grok_writer(binary, version=2):
    capabilities = read_capabilities(binary)
    value = capabilities.get("grok_writer")
    if type(value) is not int or value not in (1, 2) or value < version:
        raise ValueError(f"configured CLI lacks Grok writer contract version {version}")
    return capabilities


def require_transports(binary, required, *, writer_recipes=False, freehand_writer=False):
    """Establish required capabilities before creating task records or host traces."""
    data = read_capabilities(binary)
    missing = sorted(set(required) - set(data.get("transports", [])))
    if missing:
        raise ValueError(
            "configured backend does not report support for " + ", ".join(missing) +
            " required by this profile (capability probe missing, unsuitable or old binary). "
            "Rebuild the optional CLI from current source, reinstall and re-enable it, then retry. "
            "Nothing was created")
    if writer_recipes and data.get("writer_recipes") is not True:
        raise ValueError("configured backend does not report writer recipe support. "
                         "Build and enable a compatible CLI before using this profile. Nothing was created")
    if freehand_writer:
        require_freehand_writer(binary, data)


# Finding identity contract this skill renders and imports: review schema_version 2 with
# reviewer-local finding IDs and prior_refs. The record CLI advertises the same number as
# finding_identity in backend capabilities, and both must agree before dispatch or import.
FINDING_IDENTITY = 1
FINDING_IDENTITY_SCHEMA = 2
FINDING_IDENTITY_UPGRADE = (
    "This skill renders and imports finding identity 1 (review schema_version 2: finding IDs local to each "
    "review, earlier findings cited in prior_refs). The configured record CLI does not advertise "
    "finding_identity 1. Install the record CLI built from this skill's source or its paired release, run "
    "check, then retry. Nothing was dispatched, imported or changed. Existing records stay readable "
    "through the updated CLI.")
FINDING_IDENTITY_SKILL_UPGRADE = (
    "The configured record CLI advertises a newer finding identity than this skill renders (1). Update the "
    "agents-collab skill to the release paired with that CLI, then retry. Nothing was dispatched, imported "
    "or changed.")
FINDING_IDENTITY_RECORD_UPGRADE = (
    "The configured record CLI does not advertise finding_identity 1. If this record holds reviews "
    "under finding identity (record format 10 or 11, or a retained blocked review that declares the "
    "contract), it needs a CLI that does. Install the record CLI built from this "
    "skill's source or its paired release, run check, then retry. The record was not changed.")
# The exact refusals of a CLI without finding identity for such a record: its record format check,
# and its review specification reading the prior_refs field during replay. Other errors keep the
# CLI's own message.
OLDER_CLI_IDENTITY_REFUSALS = ("unsupported schema; explicit migration required", "unknown field `prior_refs`")


def finding_identity_agreed(data):
    version = data.get("finding_identity")
    return type(version) is int and version == FINDING_IDENTITY


def require_finding_identity(binary, data=None):
    """Refuse the finding identity contract unless the skill and the record CLI agree on its version."""
    data = read_capabilities(binary) if data is None else data
    if finding_identity_agreed(data):
        return
    version = data.get("finding_identity")
    if type(version) is int and version > FINDING_IDENTITY:
        raise ValueError(FINDING_IDENTITY_SKILL_UPGRADE)
    raise ValueError(FINDING_IDENTITY_UPGRADE)


def finding_key(assignment, local):
    """Qualified finding key as the record CLI derives it: ASSIGNMENT/LOCAL-ID, each part percent-encoded."""
    return quote(assignment, safe="") + "/" + quote(local, safe="")


def prior_finding_keys(state, packet_id):
    """Keys of findings from accepted reviews of earlier packets, in record order.

    Reviews of the same packet are left out: an initial reviewer never receives another initial
    result, and the list stays fixed while that packet's reviews are in flight.
    """
    reviews = {row["id"]: row["spec"] for row in state.get("reviews", [])}
    keys = []
    for finding in state.get("findings", []):
        review = reviews.get(finding.get("review"))
        if review is not None and review.get("packet") != packet_id:
            keys.append(finding_key(review["assignment"], finding["spec"]["id"]))
    return keys


def review_identity(backend, state, spec, *, chunked=False):
    """Finding identity options for one reviewer contract, once the skill and the CLI agree.

    A writer has no review contract. A chunked Antigravity review keeps its fixed legacy
    template, which retained chunk evidence binds, so it needs no agreement.
    """
    if spec["role"] != "reviewer" or chunked:
        return {}
    require_finding_identity(backend.binary)
    return {"finding_identity": True, "prior_keys": prior_finding_keys(state, spec["packet"])}


def check_import_identity(backend, raw):
    """Require the agreed finding identity before importing a review that declares it."""
    try:
        review = json.loads(raw)
    except (ValueError, UnicodeError, RecursionError):
        return
    if isinstance(review, dict) and (review.get("schema_version") == FINDING_IDENTITY_SCHEMA
                                     or "prior_refs" in review):
        require_finding_identity(backend.binary)


def writer_plan(profile, args):
    name = args.writer_recipe
    members = profile["routing"].get("writer_recipes", {}).get(name)
    if members is None:
        raise ValueError("unknown writer recipe")
    effort = args.writer_effort
    if effort is not None and (not validator.LEVEL_RE.fullmatch(effort) or
                               effort in {"auto", "inherit", "interface-default", "default", "current"}):
        raise ValueError("writer recipe effort must be a concrete level such as high")
    unavailable = []
    for index, value in enumerate(args.writer_unavailable):
        agent, sep, reason = value.partition("=")
        if not sep or index >= len(members) or members[index] != agent:
            raise ValueError("--writer-unavailable must name the leading recipe candidates in order as AGENT=REASON")
        unavailable.append({"agent": agent, "reason": nonempty(reason)})
    if len(unavailable) == len(members):
        raise ValueError("writer recipe exhausted; no task was created")
    candidates = []
    for agent in members:
        selection = dict(profile["agents"][agent])
        if effort is not None:
            selection["reasoning"] = effort
        candidates.append({"agent": agent, **selection})
    return {"writer": members[len(unavailable)], "candidates": candidates,
            "run": {"name": name, "effort": effort, "unavailable": unavailable},
            "writes": False, "limits": "Ordered plan only. Host verifies access, effort and authorization before dispatch."}


def start(backend, args):
    profile, profile_hash = load_profile_document(args.profile)  # validate before writes
    recipe_name = getattr(args, "writer_recipe", None)
    recipe = writer_plan(profile, args) if recipe_name else None
    if recipe is None and (getattr(args, "writer_effort", None) is not None or getattr(args, "writer_unavailable", [])):
        raise ValueError("--writer-effort and --writer-unavailable require --writer-recipe")
    writer = recipe["writer"] if recipe else args.writer
    repo = repository(args.repository)
    requirements = []
    for kind, values in (("requirement", args.requirement), ("criterion", args.criterion)):
        for value in values:
            name, sep, text = value.partition("=")
            if not sep:
                raise ValueError("requirement/criterion must be ID=TEXT")
            requirements.append({"id": component(name), "kind": kind, "text": nonempty(text),
                                 "source": "explicit host task input"})
    if len({r["id"] for r in requirements}) != len(requirements):
        raise ValueError("duplicate requirement/criterion ID")
    if writer != "current-session" and writer not in profile["agents"]:
        raise ValueError("writer must resolve from the saved profile or be current-session")
    writer_transport = profile["agents"].get(writer, {}).get("transport")
    agy_create = getattr(args, "agy_create_with_scratch", False)
    if agy_create and (writer_transport != validator.AGY_WRITER or len(args.scope) != 1):
        raise ValueError("--agy-create-with-scratch requires an explicit Agy writer and one scoped file")
    if writer_transport in validator.REVIEW_ONLY_TRANSPORTS:
        raise ValueError(f"{writer_transport} is available only for reviewers")
    if writer_transport == validator.GROK_WRITER:
        require_grok_writer(backend.binary)
    if writer_transport == validator.AGY_WRITER:
        require_agy_writer(backend.binary, agy_writer_version(args.scope, agy_create))
    if (len(set(args.reviewer)) != len(args.reviewer)
            or any(name not in profile["agents"] or name == writer
                   or profile["agents"][name]["transport"] in ("host", validator.GROK_WRITER, validator.AGY_WRITER)
                   for name in args.reviewer)):
        raise ValueError("reviewer must be a distinct saved non-host agent")
    if profile["review"]["on_consequential_work"] == "single" and not args.reviewer:
        raise ValueError("saved profile requires an independent reviewer")
    spec = {"schema_version": 1, "project": project_component(args.project), "task": component(args.task),
            "repository": str(repo), "requirements": requirements,
            "authority_boundaries": [nonempty(x) for x in args.boundary], "writer": writer,
            "editable_scope": [relative(x) for x in args.scope], "reviewers": args.reviewer,
            "required_checks": args.check, "required_approvals": args.approval, "decision_authorities": [args.actor]}
    if args.command == "route":
        spec["review_required"] = True
    if agy_create:
        spec["agy_create_with_scratch"] = True
    if recipe:
        spec["writer_recipe"] = {**recipe["run"], "profile_hash": profile_hash}
    if not spec["authority_boundaries"] or not requirements:
        raise ValueError("at least one explicit boundary and requirement/criterion are required")
    external_reviewers = {agent["transport"] for agent in profile["agents"].values()
                          if agent["transport"] in validator.CLI_ONLY_TRANSPORTS}
    writer_recipes = "writer_recipes" in profile["routing"]
    # Writers that could still become active: the registered writer or the remaining recipe candidates.
    # Recipe fallback skips a fixed independent reviewer, so it is never a candidate here.
    candidates = ([row for row in recipe["candidates"][len(recipe["run"]["unavailable"]):]
                   if row["agent"] not in args.reviewer] if recipe
                  else [{"transport": writer_transport}])
    freehand_writer = any(row["transport"] == validator.FREEHAND_TRANSPORT for row in candidates)
    if (freehand_writer and recipe and recipe["run"]["effort"] is not None
            and recipe["run"]["effort"] not in validator.FREEHAND_EFFORTS):
        raise ValueError("writer recipe effort must be one of " + ", ".join(validator.FREEHAND_EFFORTS) +
                         " when a freehand-cli writer can be selected; nothing was created")
    routing = profile["routing"]
    saved_writers = {routing["small_writer"], routing["substantial_writer"]}
    for members in routing.get("writer_recipes", {}).values():
        saved_writers.update(members)
    profile_requires_freehand_writer = freehand_writer or any(
        profile["agents"].get(name, {}).get("transport") == validator.FREEHAND_TRANSPORT
        for name in saved_writers)
    if external_reviewers or writer_recipes or profile_requires_freehand_writer:
        require_transports(backend.binary, external_reviewers, writer_recipes=writer_recipes,
                           freehand_writer=profile_requires_freehand_writer)
    backend.record, backend.host = storage_paths(profile, args.project, args.task, repo)
    if backend.record.exists():
        raise ValueError("task record already exists; inspect it rather than restarting")
    backend.begin("start")
    created = backend.mutation("task", "create", spec, create=True)
    activated = backend.mutation("task", "activate", {"reason": "Host explicitly started the bounded task"})
    result = {"record": str(backend.record), "host": str(backend.host), "created": created, "activated": activated}
    if recipe:
        result.update(writer=writer, writer_recipe=spec["writer_recipe"])
    return result


def storage(args):
    """Preview the same profile-derived layout as start, without creating it."""
    profile = load_profile(args.profile)
    repo = repository(args.repository)
    record, host = storage_paths(profile, args.project, args.task, repo)
    return {"mode": "cli", "config": str(safe.safe_path(args.config)),
            "profile": str(Path(args.profile).expanduser().resolve(strict=True)),
            "records_root": str(Path(profile["records_root"]).expanduser().resolve(strict=True)),
            "record": str(record), "host": str(host), "writes": False,
            "limits": "Path preview only: compare both paths with host-authorized writable roots. "
                      "This does not check write access, authorize writes, reserve a task or create state; start revalidates."}


def in_scope(scope, path):
    """Engine scope shape: an exact path, or a directory entry covering descendants."""
    return any(path == entry or path.startswith(entry + "/") for entry in scope)


def git_names(repo, *args):
    # -z output is unquoted; a non-UTF-8 name raises UnicodeError and fails closed.
    return {name for name in git(repo, *args).decode("utf-8").split("\0") if name}


DIFF_NAMES = ("--name-only", "--no-renames", "--no-ext-diff", "--ignore-submodules=none", "-z")


def review_coverage(repo, scope):
    """Task-scoped Git changes a review artifact must contain.

    Baseline: the HEAD commit, the same base the artifact freeze records. Changed
    paths are the union of unstaged and staged tracked differences from HEAD
    (deletions included, renames split into both paths) and untracked files not
    ignored by Git. Existing exact scope entries that Git ignores are required too,
    matching the engine's partial-work rule. Ignored descendants of directory
    scopes are reported, never discovered or attributed. A directory-shaped Git
    entry (trailing slash, such as an untracked nested repository) that contains a
    scope entry is required as well, so the explicit directory refusal applies and
    no unrelated declaration can cover scoped work beneath it. The entry keeps its
    exact Git spelling and is not traversed; ordinary ancestor names stay unscoped.
    Read-only.
    """
    head = git(repo, "rev-parse", "--verify", "HEAD^{commit}").decode().strip()
    unstaged = git_names(repo, "diff", *DIFF_NAMES, head, "--")
    staged = git_names(repo, "diff", "--cached", *DIFF_NAMES, head, "--")
    untracked = git_names(repo, "ls-files", "--others", "--exclude-standard", "-z")
    known = (git_names(repo, "ls-files", "--cached", "-z") | untracked |
             git_names(repo, "ls-tree", "-r", "--name-only", "-z", head))
    ignored = {name.rstrip("/") for name in git_names(
        repo, "ls-files", "--others", "--ignored", "--exclude-standard", "--directory", "-z")}
    changed = unstaged | staged | untracked
    required = {path for path in changed if in_scope(scope, path)}
    # Only trailing-slash entries participate in this containment rule.
    required |= {path for path in changed
                 if path.endswith("/") and any(entry.startswith(path) for entry in scope)}
    for entry in scope:
        target = repo / entry
        if (entry not in known and os.path.lexists(target)
                and (os.path.islink(target) or not os.path.isdir(target))):
            required.add(entry)
    ignored_in_scope = {name for name in ignored
                        if in_scope(scope, name) or any(entry.startswith(name + "/") for entry in scope)}
    return {"head": head, "changed": changed, "required": required,
            "unscoped": changed - required, "ignored_in_scope": ignored_in_scope}


def listed(paths, limit=20):
    paths = sorted(paths)
    text = json.dumps(paths[:limit], ensure_ascii=False)
    return text + (f" (+{len(paths) - limit} more)" if len(paths) > limit else "")


def readable_sources(repo, paths):
    # Bounded wrapper support: no binary, symlink or deleted source presentation.
    for path in paths:
        raw = safe.read_regular(repo / path, MAX_INPUT)
        if b"\0" in raw:
            raise ValueError("binary selected source unsupported by readable context helper")
        raw.decode("utf-8")


def review_preflight(args, state):
    """Read-only review coverage guard, run before any workflow, record or output write.

    Writer context is deliberately unaffected. Every changed path inside the
    frozen editable scope must be selected; deletions and unsupported inputs fail;
    changed paths outside scope must be selected or explicitly declared unrelated
    (recorded per path in frozen omissions). No override admits a scoped omission.
    """
    if args.purpose != "review":
        if getattr(args, "unrelated_changes", None) is not None:
            raise ValueError("--unrelated-changes applies only to review context; writer context is unchanged")
        return None
    if state["spec"].get("review_required"):
        writers = [entry for entry in state["assignments"] if entry["spec"]["role"] == "writer"]
        if len(writers) != 1 or writers[0]["state"] != "completed":
            raise ValueError("opt-in review requires one completed writer before freezing review source")
        if args.round != 0 or any(packet["spec"]["purpose"] == "review" for packet in state["packets"]):
            raise ValueError("opt-in route permits one review round on one final artifact")
    paths = [relative(value) for value in args.paths]
    if len(paths) != len(set(paths)):
        raise ValueError("duplicate selected source path")
    repo = repository(state["spec"]["repository"])
    scope = list(state["spec"].get("editable_scope") or [])
    coverage = review_coverage(repo, scope)
    # Git can report an untracked nested repository as one trailing-slash name.
    # It is not a selectable regular file; do not traverse or normalize it away.
    directories = {path for path in coverage["required"] if path.endswith("/")}
    if directories:
        raise ValueError("review coverage guard refused before freeze: unsupported directory-shaped task change(s) " +
                         listed(directories) + "; Git may report an untracked nested repository this way. "
                         "The readable review helper cannot present these entries; use another authorized review path. "
                         "Nothing was frozen, sealed or written")
    selected = set(paths)
    problems = []
    absent = sorted(p for p in coverage["required"] | selected if not os.path.lexists(repo / p))
    if absent:
        problems.append("deleted or absent task/selected path(s) " + listed(absent) +
                        " cannot be presented by the readable review helper; use another authorized review path")
    missing = coverage["required"] - selected
    if missing:
        problems.append("review selection omits task-scoped change(s) since HEAD " + coverage["head"] + ": " +
                        listed(missing) + "; select every changed path inside the editable scope")
    unrelated = coverage["unscoped"] - selected
    declaration = getattr(args, "unrelated_changes", None)
    if unrelated and not (declaration and declaration.strip()):
        problems.append("changed path(s) outside the editable scope " + listed(unrelated) +
                        " are neither selected nor declared with --unrelated-changes REASON; a task change "
                        "outside scope is a scope violation to report, not something to declare unrelated")
    if problems:
        raise ValueError("review coverage guard refused before freeze: " + "; ".join(problems) +
                         ". Nothing was frozen, sealed or written")
    readable_sources(repo, paths)
    return {"repo": repo, "paths": paths, "scope": scope, "coverage": coverage, "unrelated": unrelated}


def verify_frozen_review(backend, plan, artifact):
    """After freeze and before seal: same Git state, and frozen bytes equal live selected bytes."""
    again = review_coverage(plan["repo"], plan["scope"])
    before = plan["coverage"]
    if any(again[key] != before[key] for key in ("head", "changed", "required")):
        raise ValueError("source changed during review freeze; artifact retained as evidence, no packet sealed. "
                         "Re-establish writer quiescence and inspect show before continuing")
    manifest = safe.strict_json(backend.frozen(artifact))
    entries = {}
    for entry in manifest["entries"]:
        if entry["path"] in entries:
            raise ValueError("duplicate frozen artifact entry; no packet sealed")
        entries[entry["path"]] = entry
    for path in plan["paths"]:
        entry = entries.get(path)
        if (entry is None or entry.get("kind") != "file" or
                entry.get("object") != safe.digest(safe.read_regular(plan["repo"] / path, MAX_INPUT))):
            raise ValueError("frozen artifact does not match selected live source " + json.dumps(path) +
                             "; artifact retained as evidence, no packet sealed")
    if not before["required"] <= set(entries):
        raise ValueError("frozen artifact omits task-scoped change; no packet sealed")


def context(backend, args, state, plan=None):
    chunked = getattr(args, "agy_chunks", False)
    if chunked and args.purpose != "review":
        raise ValueError("--agy-chunks requires a review packet")
    if chunked and read_capabilities(backend.binary).get("agy_chunk_import") is not True:
        raise ValueError("--agy-chunks requires a record CLI with verified chunked import support")
    if plan is None:
        plan = review_preflight(args, state)
    output = backend.output_path(args.output)
    instructions = safe.read_regular(args.instructions, MAX_INPUT).decode("utf-8")
    paths = [relative(value) for value in args.paths]
    if len(paths) != len(set(paths)):
        raise ValueError("duplicate selected source path")
    repo = repository(state["spec"]["repository"])
    inventory = set(git(repo, "ls-files", "--cached", "--others", "--exclude-standard", "-z").decode().rstrip("\0").split("\0"))
    inventory |= set(git(repo, "ls-tree", "-r", "--name-only", "-z", "HEAD").decode().rstrip("\0").split("\0"))
    inventory.discard("")
    omitted = inventory - set(paths)
    unrelated = (plan["unrelated"] & omitted) if plan else set()
    if omitted - unrelated and not args.omit_other_paths:
        raise ValueError("unselected inventory needs explicit --omit-other-paths REASON")
    readable_sources(repo, paths)
    omissions = {}
    for p in sorted(omitted):
        omissions[p] = ("Declared unrelated change outside editable scope: " + nonempty(args.unrelated_changes)
                        if p in unrelated else nonempty(args.omit_other_paths))
    selection = {"paths": paths, "omissions": omissions,
                 "acknowledged_sensitive": [], "quiescence": nonempty(args.quiescence),
                 "atomic_required": False, "base": "HEAD"}
    artifact = backend.mutation("artifact", "freeze", selection)["result"]["artifact"]
    if plan:
        verify_frozen_review(backend, plan, artifact)
    packet = {"purpose": args.purpose, "artifact": artifact, "round": args.round,
              "instructions": nonempty(instructions),
              "access_policy": (agy_chunks.ACCESS_POLICY if chunked else
                                "Host controls dispatch and tool restrictions; frozen source is supplied below; report actual limits"),
              "coverage": {r["id"]: [artifact] for r in state["spec"]["requirements"]},
              "evidence": [{"category": "source_claim", "description": "Exact selected frozen source", "object": artifact}],
              "neutral_initial": args.purpose == "review"}
    packet_id = backend.mutation("packet", "seal", packet)["result"]["packet"]
    body = render_context(backend, packet_id, artifact)
    require_outside_git(output.parent)
    safe.atomic_write(output, body)
    value = {"artifact": artifact, "packet": packet_id, "output": str(output),
             "limits": "Exact frozen UTF-8 regular files; host must assess neutral instructions and actual isolation"}
    if plan:
        coverage = plan["coverage"]
        value["coverage"] = {
            "baseline": "HEAD " + coverage["head"],
            "editable_scope": plan["scope"],
            "task_changes_selected": sorted(coverage["required"]),
            "declared_unrelated_changes": sorted(plan["unrelated"]),
            "ignored_in_scope_not_inspected": sorted(coverage["ignored_in_scope"]),
            "limits": ("Staged, unstaged and untracked non-ignored changes from HEAD inside the frozen editable "
                       "scope are all selected. No changes means no task change set was found, not that review is "
                       "unnecessary. Ignored descendants and paths outside scope are not attributed to this task; "
                       "declared unrelated paths are the lead's explicit assertion, not proof. Only changes Git "
                       "reports are seen: assume-unchanged or skip-worktree index flags and Git-normalized "
                       "differences can hide tracked changes, and task work already committed before this "
                       "HEAD baseline is not discovered.")}
    return value


REVIEW_FIELDS = ("schema_version", "assignment", "artifact", "packet", "verdict", "verification", "limits",
                 "findings", "fresh_session", "automatic_context", "tool_boundary")


def review_output_template(assignment, packet, artifact):
    """Backend review schema with the exact registered identities filled in."""
    return {"schema_version": 1, "assignment": assignment, "artifact": artifact, "packet": packet,
            "verdict": "REPLACE: pass, changes_required or blocked",
            "verification": [{"category": "reviewer_opinion", "description": "REPLACE: what you inspected",
                              "object": artifact}],
            "limits": "REPLACE: summary, checks not run and limits of supplied evidence",
            "findings": [],
            "fresh_session": "REPLACE: observed session boundary or uncertainty",
            "automatic_context": "REPLACE: observed instructions, memory, hooks and plugins",
            "tool_boundary": "REPLACE: actual available tools and source-write restriction"}


FREEHAND_ARTIFACT_REFERENCE = "reviewed-artifact"
REVIEWER_CONTRACT = "agents-collab-reviewer-final-json-v1"
WRITER_CONTRACT = "agents-collab-writer-report-v1"


def freehand_packet_reference(packet):
    return "packet-" + packet[:16]


def freehand_finding_namespace(assignment):
    """Finding ID prefix for one FreeHand reviewer; IDs stay within the 40-character limit."""
    return assignment if len(assignment) <= 34 else "fh-" + safe.digest(assignment.encode("utf-8"))[:12]


def freehand_finding_contract(assignment, *, finding_identity=False):
    namespace = freehand_finding_namespace(assignment)
    identifier = "F1" if finding_identity else namespace + "-F1"
    rule = ("Number finding ids within this review as F1, F2, ... with no assignment prefix. "
            if finding_identity else
            f"Namespace every finding id as {namespace}-F<number> ({namespace}-F1, {namespace}-F2, ...) so it "
            "cannot collide with another reviewer's findings. ")
    example = {"id": identifier, "location": "REPLACE: file path and line, or requirement ID",
               "scenario": "REPLACE: concrete input or condition that fails",
               "evidence": "REPLACE: reasoning from the frozen source",
               "uncertainty": "REPLACE: what remains unverified", "material": True,
               "recommendation": "REPLACE: smallest change that resolves it"}
    return (
        "\nFreeHand finding format. Each findings entry is one JSON object shaped like this example:\n"
        + json.dumps(example, ensure_ascii=False, indent=2) + "\n"
        "material is mandatory in every finding and must be the JSON boolean true or false: never a string, "
        "null or omitted. Use true only when the finding must be resolved before the work is accepted. "
        + rule + "Use an empty findings array when there are none.")


def finding_identity_contract(assignment, prior_keys):
    """Identity rule for a reviewer: local IDs for new findings, qualified keys for earlier ones."""
    available = ("Earlier findings you may cite: " + ", ".join(prior_keys) + ". " if prior_keys else
                 "This review has no earlier finding to cite, so prior_refs stays an empty array. ")
    return (
        "Finding identity 1. List in findings only what this review reports as new. Number them F1, F2, ... "
        "(letters, digits, '_' or '-'; no assignment prefix); an id is unique within this review only. The "
        f"host derives each full key as ASSIGNMENT/ID, here {finding_key(assignment, 'F1')}. To refer to a "
        "finding from an earlier accepted review, put its full key in prior_refs, an array of strings; "
        "never repeat it in findings and never use a full key as an id. "
        + available + "\n")


def freehand_writer_contract(assignment, packet, artifact, scope):
    """Terminal format the engine checks for a FreeHand writer, plus its scope and check duties."""
    return (
        "\nFreeHand writer terminal format. Your final message is plain terminal text: no JSON, Markdown fence "
        "or other text before it. Begin it with exactly these three separate lines, copied byte for byte:\n"
        f"Assignment: {assignment}\nPacket-SHA256: {packet}\nArtifact-SHA256: {artifact}\n"
        "Then write the nonempty writer report described above. Modify only these assigned editable paths: "
        + ", ".join(scope) + ". Leave every other file unchanged. Run the checks stated in the host "
        "instructions and frozen context and report each result; report a check you could not run as blocked "
        "or skipped, never as passing.")


def output_contract(role, assignment, packet, artifact, transport=None, *, artifact_reference=False,
                    packet_reference=False, finding_identity=False, prior_keys=()):
    """Role-specific final-output instructions placed after the identity header.

    finding_identity selects review schema_version 2 once the skill and the record CLI agree
    (see review_identity); without it the legacy schema_version 1 contract is rendered.
    """
    if role == "writer":
        return WRITER_CONTRACT, None, (
            f"Final output contract {WRITER_CONTRACT} (writer).\n"
            "Use the frozen context below within the host's instructions and the assignment's editable scope. "
            "Do not return reviewer JSON. In your final message list every changed, new and deleted file, "
            "including docs and tests; checks run with results; and checks blocked or skipped with reasons. "
            "A blocked check is never reported as passing.")
    template = review_output_template(assignment, packet, artifact)
    identity = ""
    if finding_identity:
        template["schema_version"] = FINDING_IDENTITY_SCHEMA
        template["prior_refs"] = []
        identity = finding_identity_contract(assignment, prior_keys)
    packet_instruction = ""
    if packet_reference:
        template["packet"] = freehand_packet_reference(packet)
        packet_instruction = "Use the short packet reference from the JSON template in the top-level packet field. "
    citation = "is the artifact hash shown unless the host supplied another registered evidence hash."
    if artifact_reference:
        template["verification"][0]["object"] = FREEHAND_ARTIFACT_REFERENCE
        citation = (
            f'must be the literal string "{FREEHAND_ARTIFACT_REFERENCE}" for the reviewed artifact. '
            "Use it in every verification entry that cites this artifact. Only use a different value when "
            "the host explicitly supplied another registered evidence hash. Keep the exact hash in the "
            "top-level artifact field."
        )
    return REVIEWER_CONTRACT, template, (
        f"Final output contract {REVIEWER_CONTRACT} (reviewer). This contract governs your final message and "
        "supersedes any conflicting output-format request in the frozen context below.\n"
        "Your final message must be exactly one JSON object with exactly these fields and nothing else: no "
        "prose, heading, Markdown fence or text before or after it. Keep schema_version, assignment, artifact "
        "and packet exactly as shown; replace every REPLACE value. " + packet_instruction +
        "Put any summary in limits, verification "
        "descriptions and findings. verdict is pass, changes_required or blocked. verification is a nonempty "
        "array of objects with exactly the string fields category, description and object; category is "
        "source_claim, verified_observation, interpretation, reviewer_opinion, unknown or unavailable; object "
        + citation + " Each finding "
        "has nonempty string fields id, location, scenario, evidence, uncertainty and recommendation plus "
        "boolean material; a pass has no material findings. limits, fresh_session, automatic_context and "
        "tool_boundary are nonempty strings.\n"
        + identity +
        "The host retains your final message for the output destination. If you also write that file, it "
        "must contain this same JSON object; a written file, preview, progress note or wait summary never "
        "replaces the final message.\n"
        + json.dumps(template, ensure_ascii=False, indent=2)
        + (freehand_finding_contract(assignment, finding_identity=finding_identity)
           if transport == validator.FREEHAND_TRANSPORT else ""))


def context_sections(backend, packet_id, artifact):
    """Rendered context as (prefix, content, suffix) sections: the sealed packet, then each source file."""
    sealed = safe.strict_json(backend.frozen(packet_id))
    manifest = safe.strict_json(backend.frozen(artifact))
    sections = [(b"# Frozen collaboration context\n\n", encoded(sealed), b"")]
    for entry in manifest["entries"]:
        if entry["kind"] != "file" or not entry["object"]:
            raise ValueError("frozen nonregular/deleted source cannot be rendered; inspect retained artifact")
        raw = backend.frozen(entry["object"])
        if b"\0" in raw:
            raise ValueError("frozen binary source cannot be rendered; inspect retained artifact")
        raw.decode("utf-8")
        header = f'\n--- Frozen source {json.dumps(entry["path"])}; SHA-256 {entry["object"]}; {len(raw)} bytes ---\n'
        sections.append((header.encode(), raw, b"\n"))
    return sections


def render_context(backend, packet_id, artifact):
    return b"".join(prefix + content + suffix
                    for prefix, content, suffix in context_sections(backend, packet_id, artifact))


def native_task_name(assignment, packet, artifact):
    """Observable identity carrier, not plaintext or dispatch authorization."""
    if (not isinstance(assignment, str) or not 0 < len(assignment) <= 512 or
            not all(isinstance(x, str) and len(x) == 64 and all(c in "0123456789abcdef" for c in x) for x in (packet, artifact))):
        raise ValueError("invalid native binding identity")
    raw = json.dumps(["agents-collab-native-task-v1", assignment, packet, artifact], ensure_ascii=True, separators=(",", ":")).encode()
    return safe.digest(raw)


def launching_assignment(state, assignment_id, label):
    if state["state"] != "active":
        raise ValueError(f"{label} requires an active task")
    matches = [a for a in state["assignments"] if a["spec"]["id"] == assignment_id]
    if len(matches) != 1:
        raise ValueError(f"{label} requires one registered assignment")
    assignment = matches[0]
    if assignment["state"] != "launching" or any(
            observation.get("receipt", {}).get("invocation") for observation in assignment.get("observations", [])):
        raise ValueError(f"{label} requires recorded launching intent without an invocation; inspect actual worker state, never redispatch blindly")
    return assignment


def dispatch_packet(state, assignment):
    packet_id = assignment["spec"]["packet"]
    packets = [p for p in state["packets"] if p["id"] == packet_id]
    if len(packets) != 1:
        raise ValueError("assignment packet is not uniquely registered")
    packet = packets[0]["spec"]
    artifact_id = packet["artifact"]
    if artifact_id != state["current_artifact"]:
        raise ValueError("assignment artifact is stale; inspect current task, do not launch")
    if packet["purpose"] != {"writer": "writer_context", "reviewer": "review"}.get(assignment["spec"]["role"]):
        raise ValueError("packet purpose disagrees with assignment role")
    return packet_id, packet


LEAD_EFFORT_POLICY = "lead-effort-v1"
LEAD_EFFORT_PREFIX = "Host supplied the lead's effort for this assignment: "


def resolve_assignment_effort(backend, state, requested, role, packet_id, *,
                              lead_effort=None, new_intent=False):
    delegates = requested.get("transport") in {"codex-native", "claude-cli", validator.AGY_TRANSPORT,
                                                validator.GROK_TRANSPORT, validator.FREEHAND_TRANSPORT}
    if requested.get("reasoning") == validator.INHERIT and delegates:
        if lead_effort is None:
            if new_intent:
                raise ValueError("inherit requires the active lead's concrete effort in --lead-effort")
            # Existing launch intents may predate lead inheritance.
            return None
        if (not validator.LEVEL_RE.fullmatch(lead_effort) or
                lead_effort in {"auto", validator.INHERIT, validator.INTERFACE_DEFAULT,
                                *validator.AMBIGUOUS_LEVELS}):
            raise ValueError("--lead-effort must name the lead's concrete effort level")
        return {"requested": validator.INHERIT, "resolved": lead_effort,
                "policy": LEAD_EFFORT_POLICY, "basis": "lead effort supplied by the host at launch intent"}
    if lead_effort is not None:
        raise ValueError("--lead-effort applies only to delegates configured with inherit")
    if requested.get("reasoning") != "auto":
        return None
    if not delegates or role not in {"writer", "reviewer"}:
        raise ValueError("auto reasoning is only available for delegated writers and reviewers")
    purpose = "writer_context" if role == "writer" else "review"
    packets = [p["spec"] for p in state["packets"] if p["id"] == packet_id]
    if len(packets) != 1 or packets[0]["purpose"] != purpose:
        raise ValueError(f"auto reasoning for {role} requires a registered sealed {purpose} packet")
    entries = safe.strict_json(backend.frozen(packets[0]["artifact"]))["entries"]
    bounded = (len(entries) == 1 and entries[0]["kind"] == "file"
               and state["spec"]["editable_scope"] == [entries[0]["path"]])
    return {"requested": "auto", "resolved": "medium" if bounded else "high",
            "policy": "bounded-writer-v1" if role == "writer" else "bounded-review-v1",
            "basis": "one exact scoped file and one matching frozen file" if bounded
            else "scope or frozen source does not match one exact file"}


def assignment_effort(backend, state, assignment, *, lead_effort=None, new_intent=False):
    for observation in assignment["observations"]:
        launch = observation.get("receipt", {})
        reason = launch.get("reason") or ""
        if launch.get("state") == "launching" and reason.startswith(LEAD_EFFORT_PREFIX):
            saved = reason.removeprefix(LEAD_EFFORT_PREFIX).split("\n", 1)[0]
            if lead_effort is not None and lead_effort != saved:
                raise ValueError("--lead-effort must match the effort recorded for this assignment")
            lead_effort = saved
            break
    spec = assignment["spec"]
    return resolve_assignment_effort(backend, state, assignment.get("requested") or {},
                                     spec["role"], spec["packet"], lead_effort=lead_effort,
                                     new_intent=new_intent)


FREEHAND_WRITER_DISPATCH_FORMAT = 9
# Format 11 is format 9 with the finding identity fence; its writer replay is the same.
FREEHAND_WRITER_DISPATCH_FORMATS = (FREEHAND_WRITER_DISPATCH_FORMAT, 11)
FREEHAND_DIGEST_DIGITS = frozenset("0123456789abcdef")
# Field and value that the current record CLI adds to task check only after its
# committed history and assignment lifecycle checks pass. Older binaries omit it.
COMMITTED_STATUS_SIGNAL = ("committed_status", "verified")
DISPATCH_UPGRADE_MESSAGE = (
    "Dispatch requires a record CLI whose task check verifies committed task status and reports the record "
    "digest. This CLI binary does not provide that proof. Install the record CLI built from this skill's "
    "source, run check, then dispatch again. Records in older formats stay readable and dispatchable "
    "through the updated CLI.")


def valid_record_digest(value):
    return isinstance(value, str) and len(value) == 64 and set(value) <= FREEHAND_DIGEST_DIGITS


def require_freehand_writer_record(state, digest):
    """Refuse a FreeHand writer prompt unless the snapshot is fenced and digest-bound."""
    # Require the writer-specific format even when an older record has a digest.
    version = state.get("schema_version")
    if (type(version) is not int or version not in FREEHAND_WRITER_DISPATCH_FORMATS or
            not isinstance(digest, str) or len(digest) != 64 or
            not set(digest) <= FREEHAND_DIGEST_DIGITS or digest != state.get("record_sha256")):
        raise ValueError("FreeHand writer dispatch requires a format 9 record with a matching record digest; "
                         "reload and run check before dispatch")


def same_record_snapshot(observed, state):
    """Bind a later read to the revision, task status and digest that selected the assignment."""
    # verify_dispatch_snapshot first requires the current CLI's committed
    # status signal and a valid digest, so this equality binds the exact body.
    revision = state.get("revision")
    status = observed.get("state")
    return (type(revision) is int and type(observed.get("revision")) is int and
            observed["revision"] == revision and isinstance(status, str) and bool(status) and
            status == state.get("state") and observed.get("record_sha256") == state.get("record_sha256"))


def verify_dispatch_snapshot(backend, state, *, freehand_writer=False):
    """Require the current CLI's committed status check of the exact snapshot before any dispatch."""
    checked = backend.call("task", "check")
    if checked.get("integrity") != "verified":
        raise ValueError("record integrity is not verified")
    # The CLI binary decides this, not the record format. An older binary can
    # report verified integrity from a cached active status that its committed
    # history blocks, even when both of its reads agree.
    field, value = COMMITTED_STATUS_SIGNAL
    if checked.get(field) != value or not valid_record_digest(checked.get("record_sha256")):
        raise ValueError(DISPATCH_UPGRADE_MESSAGE)
    if not same_record_snapshot(checked, state):
        raise ValueError("record changed during dispatch rendering; reload and reconcile the assignment before dispatch")
    if freehand_writer:
        require_freehand_writer_record(state, checked.get("record_sha256"))


def check_replacement_output(backend, args, state):
    """Revalidate the immutable destination of a pending quota replacement."""
    assignment = launching_assignment(state, args.assignment, "replacement output check")
    if not assignment.get("continuation"):
        raise ValueError("replacement output check requires a recorded quota replacement")
    packet_id, packet = dispatch_packet(state, assignment)
    verify_dispatch_snapshot(backend, state)
    destination = backend.output_path(assignment["spec"]["output_destination"], registered=True)
    # The lead writes a reviewer replacement's complete contract by hand, so the skill and the
    # record CLI must agree on finding identity before this check passes. No renderer writes a
    # continuation message, so the keys that review may cite are reported here.
    identity = review_identity(backend, state, assignment["spec"], chunked=is_chunked_agy(state, assignment))
    result = {"assignment": args.assignment, "packet": packet_id, "artifact": packet["artifact"],
            "output_destination": str(destination), "writes": False, "dispatch": "none",
            "limits": "Point-in-time storage check only. Host owns launch, worker reconciliation and receipt checks."}
    if identity:
        result.update(finding_identity=FINDING_IDENTITY, prior_finding_keys=identity["prior_keys"])
    effort = assignment_effort(backend, state, assignment)
    if effort is not None:
        result["effort_resolution"] = effort
    return result


AGY_LEVELS = {"low", "medium", "high", "xhigh", "max"}
AGY_PACKET_SETTINGS = {
    "toolPermission": "strict",
    "useG1Credits": False,
    "permissions": {
        # command(*) covers shell execution inside and outside the sandbox.
        "deny": ["read_file(*)", "write_file(*)", "command(*)",
                 "mcp(*)", "read_url(*)", "execute_url(*)"]
    },
}
AGY_END_LABEL = "Agents-Collab-End-Marker: "
AGY_MARKER_RE = re.compile(r"agy-end-[0-9a-f]{32}")
AGY_CHECKPOINT_LABEL = "Agents-Collab-Checkpoint "
AGY_DISPATCH_TITLE = "Agents Collab Antigravity CLI dispatch v1"
# Leave room below the verified 172,309-byte Antigravity 1.5.21 control.
AGY_MAX_MESSAGE_BYTES = 170_000
# Maximum frozen bytes between consecutive witnesses inside one section, whatever the line lengths.
AGY_CHECKPOINT_SPAN = 32 * 1024
# A verification description that claims to carry a witness. Only these entries are checked.
AGY_WITNESS_ENTRY_RE = re.compile(r"\s*(?:checkpoint\b|end[\s-]*marker\b)|.*(?:agy|grok)-(?:cp|end)-", re.I | re.S)


def agy_end_marker(assignment, packet_id, artifact_id, body, prefix="agy"):
    """Deterministic tail marker derived from the identities and full frozen context bytes."""
    raw = json.dumps([f"agents-collab-{prefix}-end-v1", assignment, packet_id, artifact_id, safe.digest(body)],
                     ensure_ascii=True, separators=(",", ":")).encode()
    return prefix + "-end-" + safe.digest(raw)[:32]


def agy_checkpoint(assignment, packet_id, artifact_id, body, number, prefix="agy"):
    """Deterministic position checkpoint value for one numbered position."""
    raw = json.dumps([f"agents-collab-{prefix}-checkpoint-v1", assignment, packet_id, artifact_id,
                      safe.digest(body), number], ensure_ascii=True, separators=(",", ":")).encode()
    return prefix + "-cp-" + safe.digest(raw)[:32]


def agy_cut_points(content):
    """Interior checkpoint offsets in one section's UTF-8 bytes, independent of line length.

    Consecutive cuts, and the last cut and the section end, are at most AGY_CHECKPOINT_SPAN
    bytes apart. A cut follows the last line break in the second half of its window; when that
    half has none (a long single line), it falls on the character boundary at or before the limit.
    """
    cuts, start = [], 0
    while len(content) - start > AGY_CHECKPOINT_SPAN:
        limit = start + AGY_CHECKPOINT_SPAN
        newline = content.rfind(b"\n", start + AGY_CHECKPOINT_SPAN // 2, limit)
        cut = newline + 1 if newline >= 0 else limit
        while (content[cut] & 0xC0) == 0x80:  # never split a multibyte UTF-8 character
            cut -= 1
        cuts.append(cut)
        start = cut
    return cuts


def agy_witnessed_context(backend, assignment, packet_id, artifact_id, marker_prefix="agy"):
    """Frozen context with numbered checkpoint lines placed beside the content they witness.

    A checkpoint follows every section except the last (the sealed packet, then each source
    file), and agy_cut_points adds interior checkpoints at most AGY_CHECKPOINT_SPAN bytes apart,
    splitting a long line when needed. The end marker, appended by the renderer, closes the
    last section. Every checkpoint is inserted as exactly "\\n" + its line + "\\n", so removing
    those inserted bytes restores render_context exactly, mid-line or not.
    Returns (text, expected verification descriptions in order, end marker).
    """
    sections = context_sections(backend, packet_id, artifact_id)
    body = b"".join(prefix + content + suffix for prefix, content, suffix in sections)
    out, echoes = [], []

    def checkpoint():
        number = len(echoes) + 1
        value = agy_checkpoint(assignment, packet_id, artifact_id, body, number, marker_prefix)
        echoes.append(f"Checkpoint {number}: {value}")
        return f"\n{AGY_CHECKPOINT_LABEL}{number}: {value}\n".encode()

    for index, (prefix, content, suffix) in enumerate(sections):
        out.append(prefix)
        start = 0
        for cut in agy_cut_points(content):
            out += [content[start:cut], checkpoint()]
            start = cut
        out += [content[start:], suffix]
        if index < len(sections) - 1:
            out.append(checkpoint())
    end = agy_end_marker(assignment, packet_id, artifact_id, body, marker_prefix)
    return b"".join(out).decode("utf-8"), echoes + ["End marker: " + end], end


def agy_witness_instructions(count, provider="Antigravity"):
    return (
        f"{provider} position check. The host placed position witnesses in the frozen context below so a "
        "truncated message can be detected:\n"
        f"- {count} checkpoint lines, numbered 1 to {count}, each on its own line in the form "
        f"\"{AGY_CHECKPOINT_LABEL}<number>: <value>\".\n"
        f"- One final line after all frozen source in the form \"{AGY_END_LABEL}<value>\".\n"
        "Each checkpoint line was inserted with one added line break before it and its own line break "
        "after it, sometimes inside a long line. The lines and their two added breaks are not part of "
        "the frozen source; removing them rejoins any split line and restores its exact bytes. "
        "For each one you can see, add one verification entry with category verified_observation, the "
        "artifact hash as object and description exactly \"Checkpoint <number>: <value>\" or "
        "\"End marker: <value>\", copying the value from that line. List each once, and start no other "
        "verification description with \"Checkpoint\" or \"End marker\". Never guess a value. If any "
        "checkpoint or the end-marker line is missing, the message was truncated: return verdict blocked "
        "and name the missing positions in limits. A witness shows only that its position was visible, "
        "not that every span between witnesses was read or understood.")


def packet_witness_refusal(backend, state, raw):
    """Reason to refuse a packet-only witness result before import."""
    try:
        review = safe.strict_json(raw)
    except (ValueError, UnicodeError):
        try:
            review = json.loads(raw)  # identification only; strict JSON is still required below
        except (ValueError, UnicodeError):
            return None  # unidentifiable; the engine records it as invalid as before
        strict = False
    else:
        strict = True
    if not isinstance(review, dict):
        return None
    matches = [a for a in state["assignments"] if a["spec"]["id"] == review.get("assignment")]
    if len(matches) != 1:
        return None
    transport = (matches[0].get("requested") or {}).get("transport")
    if transport not in (validator.AGY_TRANSPORT, validator.GROK_TRANSPORT):
        return None
    language, prefix = ("Antigravity", "agy") if transport == validator.AGY_TRANSPORT else ("Grok Build", "grok")
    if not strict:
        return f"{language} result is not strict JSON"
    packet_id = matches[0]["spec"]["packet"]
    packets = [p for p in state["packets"] if p["id"] == packet_id]
    if len(packets) != 1:
        return f"{language} assignment packet is not uniquely registered"
    artifact_id = packets[0]["spec"]["artifact"]
    _, expected, _ = agy_witnessed_context(backend, review["assignment"], packet_id, artifact_id, prefix)
    verification = review.get("verification")
    if not isinstance(verification, list):
        return f"{language} result has no verification array carrying its position witnesses"
    # Only designated verification entries carry witnesses; text quoted elsewhere is not checked.
    designated = [entry for entry in verification if isinstance(entry, dict)
                  and isinstance(entry.get("description"), str)
                  and AGY_WITNESS_ENTRY_RE.match(entry["description"])]
    descriptions = [entry["description"] for entry in designated]
    wrong = [text for text in descriptions if text not in expected]
    if wrong:
        return (f"{language} result carries a wrong or malformed position witness entry: " +
                listed(wrong, 3) + "; each must be exactly \"Checkpoint N: VALUE\" or \"End marker: VALUE\"")
    if any(entry.get("category") != "verified_observation" or entry.get("object") != artifact_id
           for entry in designated):
        return f"{language} position witness entries must use category verified_observation and the artifact hash"
    repeated = sorted({text.split(":", 1)[0] for text in descriptions if descriptions.count(text) > 1})
    if repeated:
        return f"{language} result repeats position witness " + ", ".join(repeated)
    missing = [text.split(":", 1)[0] for text in expected if text not in descriptions]
    if missing:
        return (f"{language} result lacks position witness " + ", ".join(missing) +
                "; the reviewer may have seen a truncated packet")
    return None


def agy_launch_arguments(requested, effort):
    model = requested["model"]
    level = effort["resolved"] if effort else requested["reasoning"]
    # No --mode: agy 1.5.20 ignores --mode plan with --disable-slash-commands.
    # The per-run strict policy and denials below are the packet-only controls.
    argv = ["agy", "--input-format", "stream-json", "--output-format", "stream-json",
            "--disable-slash-commands", "--model", model,
            "--settings", json.dumps(AGY_PACKET_SETTINGS, separators=(",", ":"))]
    if level == validator.INTERFACE_DEFAULT:
        return argv
    if level not in AGY_LEVELS:
        raise ValueError("agy requires a resolved effort of low, medium, high, xhigh or max")
    suffix = model.rsplit("-", 1)[-1]
    if suffix in AGY_LEVELS and suffix != level:
        raise ValueError("agy model slug effort conflicts with the assignment's resolved effort")
    return argv + ["--effort", level]


def agy_reviewer_argv(argv):
    """Keep macOS packet reviewers from reading user customization roots."""
    sandbox = Path("/usr/bin/sandbox-exec")
    if sys.platform != "darwin" or not sandbox.is_file():
        return argv
    # Slash expansion affects the prompt, not startup discovery. Keep access to
    # the client's OAuth store and deny both the named paths and symlink targets.
    home_directory = Path.home()
    roots = [home_directory / name for name in (
        ".agents", ".agent", "_agents", "_agent", ".claude", ".claude.json",
        ".gemini/skills", ".gemini/settings.json", ".gemini/config/skills",
        ".gemini/config/plugins", ".gemini/config/mcp_config.json",
        ".gemini/antigravity/skills", ".gemini/antigravity/mcp_config.json",
        ".gemini/antigravity-cli/skills", ".gemini/antigravity-cli/plugins",
        ".gemini/antigravity-cli/mcp_config.json",
    )]
    paths = sorted({str(path) for root in roots for path in (root, root.resolve())})
    rules = " ".join(f"(subpath {json.dumps(path, ensure_ascii=False)})" for path in paths)
    policy = f"(version 1) (allow default) (deny file-read* {rules})"
    return [str(sandbox), "-p", policy, *argv]


def claude_reviewer_argv(requested, effort, *, packet_only=False):
    """Render clean startup controls without changing the writer entry point."""
    argv = ["claude", "-p", "--verbose", "--output-format", "stream-json",
            "--safe-mode", "--disable-slash-commands", "--strict-mcp-config",
            "--model", requested["model"]]
    level = effort["resolved"] if effort else requested["reasoning"]
    if level != validator.INTERFACE_DEFAULT:
        argv.extend(["--effort", level])
    if packet_only:
        argv.extend(["--tools", "", "--permission-mode", "dontAsk", "--no-session-persistence"])
    # This variadic option must be last when the host supplies the prompt on stdin.
    return argv + ["--mcp-config", '{"mcpServers":{}}']


VERSION_PROBE_TIMEOUT = 5
VERSION_PROBE_LIMIT = 1024


def version_output(argv, *, cwd=None, env=None):
    """Read a small version banner, killing and reaping a failed probe."""
    deadline = time.monotonic() + VERSION_PROBE_TIMEOUT
    proc = subprocess.Popen(argv, cwd=cwd, env=env, stdin=subprocess.DEVNULL,
                            stdout=subprocess.PIPE, stderr=subprocess.DEVNULL,
                            start_new_session=True)
    output = bytearray()
    try:
        with selectors.DefaultSelector() as reader:
            reader.register(proc.stdout, selectors.EVENT_READ)
            while True:
                remaining = deadline - time.monotonic()
                if remaining <= 0 or not reader.select(remaining):
                    raise subprocess.TimeoutExpired(argv, VERSION_PROBE_TIMEOUT)
                chunk = os.read(proc.stdout.fileno(), VERSION_PROBE_LIMIT + 1 - len(output))
                if not chunk:
                    break
                output.extend(chunk)
                if len(output) > VERSION_PROBE_LIMIT:
                    raise subprocess.SubprocessError("version probe output limit exceeded")
        if proc.wait(timeout=max(0, deadline - time.monotonic())) != 0:
            raise subprocess.SubprocessError("version probe returned a nonzero exit")
        return bytes(output)
    finally:
        proc.stdout.close()
        if proc.returncode is None:
            # The group leader is still unreaped, so its ID cannot be reused.
            try:
                os.killpg(proc.pid, signal.SIGKILL)
            except ProcessLookupError:
                pass
            except PermissionError:
                # Darwin may return EPERM for a sole zombie. As in the scheduled
                # worker, fail closed if any group member might still be live.
                if sys.platform != "darwin":
                    raise
                rows = subprocess.check_output(["/bin/ps", "-A", "-o", "pid=,pgid=,stat="],
                                               timeout=1, env={"LC_ALL": "C"}).splitlines()
                target = str(proc.pid).encode()
                members = [(pid, status[:1]) for pid, group, status in
                           (row.split() for row in rows) if group == target]
                if members != [(target, b"Z")]:
                    raise
            proc.wait()


def grok_version_token(banner):
    """Recognize the managed and standalone Grok Build version banners."""
    try:
        text = banner.decode("utf-8").strip()
    except UnicodeDecodeError:
        return None
    match = re.fullmatch(
        r"grok ([0-9]{1,6}(?:\.[0-9]{1,6}){2}) \([0-9a-fA-F]{7,64}\)"
        r"(?: \[(?:stable|beta|nightly|canary)\])?",
        text,
    )
    return match[1] if match else None


def grok_startup_env():
    env = {key: value for key, value in os.environ.items()
           if key == "GROK_HOME" or not key.startswith(("GROK_", "XAI_"))}
    env.update(GROK_DISABLE_AUTOUPDATER="1", GROK_TELEMETRY_ENABLED="0",
               GROK_TELEMETRY_TRACE_UPLOAD="0", GROK_WORKFLOWS="0")
    return env


def grok_launch_arguments(requested, effort, *, environment=None):
    level = effort["resolved"] if effort else requested["reasoning"]
    if level == validator.INHERIT:
        raise ValueError("Grok Build requires a concrete lead effort recorded at launch intent")
    candidate = shutil.which("grok")
    if candidate is None:
        raise ValueError("Grok Build executable 'grok' was not found on PATH")
    try:
        path = Path(candidate).resolve(strict=True)
        banner = version_output([str(path), "--no-auto-update", "--version"], cwd="/",
                                env=grok_startup_env() if environment is None else environment)
    except (OSError, RuntimeError, subprocess.SubprocessError):
        raise ValueError("Grok Build executable identity could not be verified") from None
    if grok_version_token(banner) is None:
        raise ValueError("'grok --version' did not identify Grok Build")
    argv = [str(path), "--no-auto-update", "--verbatim", "--output-format", "streaming-messages-json",
            "--permission-mode", "dontAsk", "--sandbox", "strict", "--tools", "read_file",
            "--disallowed-tools", "read_file,search_tool,use_tool,Agent",
            "--deny", "**", "--no-memory", "--no-subagents", "--disable-web-search", "--no-plan",
            "--max-turns", "1", "--model", requested["model"]]
    return argv if level == validator.INTERFACE_DEFAULT else argv + ["--reasoning-effort", level]


GROK_DISPATCH_TITLE = "Agents Collab Grok Build CLI dispatch v1"
FREEHAND_DISPATCH_TITLE = "Agents Collab FreeHand CLI dispatch v1"
FREEHAND_VERSION = "0.1.5"


def freehand_launch_arguments(requested, effort):
    """Fresh headless FreeHand argv; the message goes on stdin. Nothing is resolved or run."""
    level = effort["resolved"] if effort else requested["reasoning"]
    if level == validator.INHERIT:
        raise ValueError("FreeHand requires a concrete lead effort recorded at launch intent")
    model = requested["model"]
    if model == "auto" or not validator.MODEL_RE.fullmatch(model):
        raise ValueError("FreeHand requires an exact model identifier, not auto")
    argv = ["freehand", "--model", model]
    if level != validator.INTERFACE_DEFAULT:
        if level not in validator.FREEHAND_EFFORTS:
            raise ValueError("FreeHand effort must resolve to one of " + ", ".join(validator.FREEHAND_EFFORTS) +
                             ", or interface-default to omit --effort")
        argv += ["--effort", level]
    return argv + ["--json", "-p", "-"]


def validate_grok_initialization(event, expected_model, invocation):
    if not isinstance(event, dict) or event.get("type") != "system" or event.get("subtype") != "init":
        raise ValueError("Grok Build first event must be a system initialization")
    if not invocation or event.get("session_id") != invocation:
        raise ValueError("Grok Build initialization does not match the recorded invocation")
    expected = {"model": expected_model, "permissionMode": "dontAsk", "apiKeySource": "oauth",
                "tools": [], "mcp_servers": [], "skills": []}
    mismatches = [name for name, value in expected.items() if event.get(name) != value]
    if mismatches:
        raise ValueError("Grok Build initialization did not confirm the model, OAuth, and empty tool context: "
                         + ", ".join(mismatches))


def grok_terminal_response(raw, expected_model, invocation):
    """Validate a fresh tool-free OAuth turn before accepting its exact terminal text."""
    events = [safe.strict_json(line) for line in raw.splitlines() if line.strip()]
    if len(events) < 2 or any(not isinstance(event, dict) for event in events):
        raise ValueError("invalid Grok Build reviewer stream")
    validate_grok_initialization(events[0], expected_model, invocation)
    if any(event.get("session_id") != invocation for event in events[1:]):
        raise ValueError("Grok Build reviewer stream does not match the recorded invocation")
    terminal = events[-1]
    for event in events[1:-1]:
        message = event.get("message")
        if event.get("type") != "assistant" or not isinstance(message, dict):
            raise ValueError("unexpected event in Grok Build reviewer stream")
        content = message.get("content")
        if (message.get("model") != expected_model or message.get("role") != "assistant"
                or event.get("parent_tool_use_id") is not None
                or not isinstance(content, list)
                or any(not isinstance(item, dict) or item.get("type") not in ("text", "thinking", "redacted_thinking")
                       for item in content)):
            raise ValueError("Grok Build reviewer stream exposed tools or changed model")
    result = terminal.get("result")
    usage = terminal.get("usage")
    server_tools = usage.get("server_tool_use") if isinstance(usage, dict) else None
    tool_use_observed = server_tools is not None and (
        not isinstance(server_tools, dict) or any(server_tools.values())
    )
    if (terminal.get("type") != "result" or terminal.get("subtype") != "success"
            or terminal.get("is_error") is not False or terminal.get("stop_reason") != "end_turn"
            or type(terminal.get("num_turns")) is not int or terminal["num_turns"] != 1
            or not isinstance(result, str) or not result.strip() or tool_use_observed):
        raise ValueError("Grok Build reviewer has no single clean terminal result")
    return result.encode("utf-8")


def registered_review_input(backend, state, input_path):
    """Identify the registered owner, including other names for the same file."""
    input_info = input_path.lstat()
    owners = []
    for assignment in state["assignments"]:
        destination = Path(assignment["spec"]["output_destination"])
        if destination != input_path:
            if backend.host not in destination.parents:
                continue
            try:
                destination_info = safe.safe_path(destination).lstat()
            except (OSError, ValueError):
                continue
            if not os.path.samestat(input_info, destination_info):
                continue
        owners.append(assignment)
    if len(owners) > 1:
        raise ValueError("review input matches more than one registered output destination")
    return owners[0] if owners else None


def check_review_import(backend, state, events_path, input_path, raw, *, agy_input=None, agy_events=None):
    owner = registered_review_input(backend, state, input_path)
    owner_transport = ((owner or {}).get("requested") or {}).get("transport")
    try:
        review = safe.strict_json(raw)
    except (ValueError, UnicodeError):
        if agy_input is not None or agy_events is not None or is_chunked_agy(state, owner):
            raise ValueError("Antigravity chunked terminal output must be strict review JSON") from None
        if events_path is not None or owner_transport == validator.GROK_TRANSPORT:
            raise ValueError("Grok Build terminal output must itself be strict review JSON") from None
        return
    ident = review.get("assignment") if isinstance(review, dict) else None
    if owner is not None and isinstance(ident, str) and ident != owner["spec"]["id"]:
        raise ValueError("review result assignment does not match the registered output destination")
    assignment = owner or next((a for a in state["assignments"] if a["spec"]["id"] == ident), None)
    requested = (assignment or {}).get("requested") or {}
    if is_chunked_agy(state, assignment):
        if events_path is not None:
            raise ValueError("--grok-events requires a Grok Build reviewer assignment")
        return agy_chunk_import_paths(backend, assignment, input_path, agy_input, agy_events)
    if agy_input is not None or agy_events is not None:
        raise ValueError("--agy-input and --agy-events require an experimental chunked Antigravity packet")
    if requested.get("transport") != validator.GROK_TRANSPORT:
        if events_path is not None:
            raise ValueError("--grok-events requires a Grok Build reviewer assignment")
        return
    if events_path is None:
        raise ValueError("Grok Build import requires the original --grok-events stream")
    stream_path = safe.safe_path(events_path)
    spec = assignment["spec"]
    if backend.host not in stream_path.parents or str(input_path) != spec["output_destination"]:
        raise ValueError("Grok Build import needs the registered result and private stream file")
    receipt = (assignment.get("observations") or [{}])[-1].get("receipt", {})
    if assignment["state"] != "completed" or receipt.get("exit_code") != 0:
        raise ValueError("completed Grok Build reviewer with exit zero required")
    invocation = receipt.get("invocation")
    check_grok_preparation(backend, state, assignment, invocation)
    stream = safe.read_regular(stream_path, MAX_INPUT)
    if grok_terminal_response(stream, requested["model"], invocation) != raw:
        raise ValueError("Grok Build imported bytes do not match the terminal result")
    if (backend.host / "grok-attempts") in stream_path.parents:
        # Keep the exact validated bytes outside any runtime that cleanup can remove.
        stream_path = backend.workflow.with_suffix(".grok-events.ndjson")
        safe.atomic_write(stream_path, stream)
    backend.workflow_data["grok_event_stream"] = {"path": str(stream_path), "sha256": safe.digest(stream)}


def freehand_import_paths(backend, state, input_path, raw, events_path, *, other_streams=False):
    """Route a FreeHand reviewer result to the engine's stream-checked import, or return None."""
    owner = registered_review_input(backend, state, input_path)
    assignment = owner
    review = None
    if assignment is None or events_path is not None:
        try:
            review = safe.strict_json(raw)
        except (ValueError, UnicodeError, RecursionError):
            pass
    if assignment is None:
        ident = review.get("assignment") if isinstance(review, dict) else None
        assignment = next((a for a in state["assignments"] if a["spec"]["id"] == ident), None)
    freehand = ((assignment or {}).get("requested") or {}).get("transport") == validator.FREEHAND_TRANSPORT
    if events_path is None:
        if freehand:
            raise ValueError("FreeHand import requires the registered output destination and the original "
                             "--freehand-events stream")
        return None
    if other_streams:
        raise ValueError("--freehand-events cannot be combined with Grok Build or Antigravity streams")
    if not freehand or owner is None:
        raise ValueError("--freehand-events requires the registered output destination of a FreeHand reviewer")
    spec = owner["spec"]
    stream_path = safe.safe_path(events_path)
    if (spec["role"] != "reviewer" or str(input_path) != spec["output_destination"]
            or backend.host not in input_path.parents or backend.host not in stream_path.parents):
        raise ValueError("FreeHand import requires the registered result and a private stream file in task host/")
    receipt = (owner.get("observations") or [{}])[-1].get("receipt", {})
    if owner["state"] != "completed" or receipt.get("exit_code") != 0 or not receipt.get("invocation"):
        raise ValueError("completed FreeHand reviewer with observed exit code 0 and session ID required")
    paths = {"result": str(input_path), "events": str(stream_path)}
    if isinstance(review, dict):
        entries = review.get("verification")
        artifact_reference = isinstance(entries, list) and any(
            isinstance(entry, dict) and entry.get("object") == FREEHAND_ARTIFACT_REFERENCE for entry in entries)
        packet_reference = review.get("packet") == freehand_packet_reference(spec["packet"])
        if artifact_reference or packet_reference:
            caps = read_capabilities(backend.binary)
            if artifact_reference and caps.get("freehand_artifact_reference") is True:
                paths["artifact_reference"] = True
            if packet_reference and caps.get("freehand_packet_reference") is True:
                paths["packet_reference"] = True
    return paths


def freehand_writer_completion(backend, args, assignment):
    """Route a FreeHand writer completion to the engine's atomic stream-checked command, or return None."""
    events = getattr(args, "freehand_events", None)
    spec = (assignment or {}).get("spec") or {}
    writer = (spec.get("role") == "writer"
              and ((assignment or {}).get("requested") or {}).get("transport") == validator.FREEHAND_TRANSPORT)
    if not writer:
        if events is not None:
            raise ValueError("--freehand-events requires a FreeHand writer assignment; import FreeHand reviews "
                             "with import-review --freehand-events")
        return None
    if args.state != "completed":
        if events is not None:
            raise ValueError("--freehand-events records only a FreeHand writer completion")
        return None
    if events is None:
        raise ValueError("FreeHand writer completion requires --freehand-events with the original stdout stream; "
                         "write the exact terminal summary to the registered output destination first")
    if args.exit_code != 0 or not args.invocation:
        raise ValueError("FreeHand writer completion requires --invocation SESSION and --exit-code 0")
    require_freehand_writer(backend.binary)
    result = Path(spec["output_destination"])
    stream = safe.safe_path(events)
    if backend.host not in result.parents or backend.host not in stream.parents:
        raise ValueError("FreeHand writer completion requires the registered result and a private stream "
                         "file in task host/")
    return {"result": str(result), "events": str(stream)}


def is_chunked_agy(state, assignment):
    if ((assignment or {}).get("requested") or {}).get("transport") != validator.AGY_TRANSPORT:
        return False
    if any(row["receipt"].get("agy_chunks") is True for row in assignment.get("observations", [])):
        return True
    packet_id = assignment["spec"]["packet"]
    return any(row["id"] == packet_id and row["spec"].get("access_policy") == agy_chunks.ACCESS_POLICY
               for row in state["packets"])


def agy_chunk_plan(backend, assignment, packet_id, artifact_id):
    assignment_id = assignment["spec"]["id"]
    identity = f"Assignment: {assignment_id}\nPacket-SHA256: {packet_id}\nArtifact-SHA256: {artifact_id}\n"
    body, echoes, marker = agy_witnessed_context(backend, assignment_id, packet_id, artifact_id)
    body += AGY_END_LABEL + marker + "\n"
    if any(body.count(echo.split(": ", 1)[1]) != 1 for echo in echoes):
        raise ValueError("position witness collides with frozen context; inspect the packet")
    template = Path(__file__).resolve().parent.parent / "assets/agy-chunk-final.txt"
    final = (template.read_text(encoding="utf-8").removesuffix("\n")
             .replace("@ASSIGNMENT@", assignment_id).replace("@PACKET@", packet_id)
             .replace("@ARTIFACT@", artifact_id).replace("@COUNT@", str(len(echoes) - 1)))
    return agy_chunks.turn_plan(body.encode("utf-8"), final, identity, AGY_MAX_MESSAGE_BYTES)


def agy_chunk_import_paths(backend, assignment, input_path, agy_input, agy_events):
    if agy_input is None or agy_events is None:
        raise ValueError("Antigravity chunked import requires both --agy-input and --agy-events")
    spec = assignment["spec"]
    input_stream, event_stream = safe.safe_path(agy_input), safe.safe_path(agy_events)
    if (str(input_path) != spec["output_destination"] or backend.host not in input_path.parents
            or not all(backend.host in path.parents for path in (input_stream, event_stream))):
        raise ValueError("Antigravity chunked import requires the registered result and private stream files")
    return {"result": str(input_path), "input": str(input_stream), "events": str(event_stream)}


class AgyMessageTooLarge(ValueError):
    """The complete ordinary Antigravity message exceeded its byte limit."""


def render_dispatch_message(backend, assignment, packet_id, artifact_id, transport,
                            title, transport_header, instructions):
    spec = assignment["spec"]
    assignment_id = spec["id"]
    identity = f"Assignment: {assignment_id}\nPacket-SHA256: {packet_id}\nArtifact-SHA256: {artifact_id}\n"
    if transport in (validator.AGY_TRANSPORT, validator.GROK_TRANSPORT):
        language, prefix = ("Grok Build", "grok") if transport == validator.GROK_TRANSPORT else ("Antigravity", "agy")
        body, echoes, marker = agy_witnessed_context(backend, assignment_id, packet_id, artifact_id, prefix)
        instructions += "\n\n" + agy_witness_instructions(len(echoes) - 1, language)
    else:
        body = render_context(backend, packet_id, artifact_id).decode("utf-8")
    message = (f"{title}\n{identity}{transport_header}Role: {spec['role']}\n"
               f"Output destination: {spec['output_destination']}\n\n"
               + instructions + "\n\n" + body)
    if transport in (validator.AGY_TRANSPORT, validator.GROK_TRANSPORT):
        message += AGY_END_LABEL + marker + "\n"
        if any(message.count(echo.split(": ", 1)[1]) != 1 for echo in echoes):
            raise ValueError("position witness collides with frozen context; inspect the packet")
    if transport == validator.AGY_TRANSPORT:
        size = len(message.encode("utf-8"))
        if size > AGY_MAX_MESSAGE_BYTES:
            raise AgyMessageTooLarge(f"Antigravity review message is {size} UTF-8 bytes; "
                                     f"the pre-dispatch limit is {AGY_MAX_MESSAGE_BYTES} bytes.")
    return message


def agy_chunk_client(capabilities):
    """Probe before launch intent and again at dispatch; PATH or the client can change."""
    if capabilities.get("agy_chunk_import") is not True:
        raise ValueError("Antigravity chunked dispatch requires a record CLI with verified chunked import support")
    executable = shutil.which("agy")
    if executable is None:
        raise ValueError("Antigravity chunked dispatch requires agy on PATH")
    path = str(Path(executable).resolve(strict=True))
    version = version_output([path, "--version"], cwd="/").strip()
    if version not in {supported.encode() for supported in agy_chunks.SUPPORTED_VERSIONS}:
        supported = " or ".join(agy_chunks.SUPPORTED_VERSIONS)
        raise ValueError(f"Antigravity chunked dispatch requires agy {supported}")
    return path, version.decode("ascii")


def check_agy_launch(backend, state, assignment, requested, effort):
    """Validate preflight and return whether the launch must record automatic chunking."""
    agy_launch_arguments(requested, effort)
    packet_id, packet = dispatch_packet(state, assignment)
    spec = assignment["spec"]
    artifact_id = packet["artifact"]
    if packet.get("access_policy") == agy_chunks.ACCESS_POLICY:
        agy_chunk_client(read_capabilities(backend.binary))
        agy_chunk_plan(backend, assignment, packet_id, artifact_id)
        return False
    _, _, instructions = output_contract(spec["role"], spec["id"], packet_id, artifact_id,
                                         **review_identity(backend, state, spec))
    try:
        render_dispatch_message(backend, assignment, packet_id, artifact_id, validator.AGY_TRANSPORT,
                                AGY_DISPATCH_TITLE, "", instructions)
    except AgyMessageTooLarge as exc:
        capabilities = read_capabilities(backend.binary)
        if capabilities.get("agy_auto_chunks") is not True:
            raise ValueError(f"{exc} Automatic chunking requires a record CLI with agy_auto_chunks support.") from None
        agy_chunk_client(capabilities)
        agy_chunk_plan(backend, assignment, packet_id, artifact_id)
        return True
    return False


def render_dispatch(backend, args, state, transport, *, prepared_assignment=None, grok_environment=None,
                    legacy_contract=False):
    """Render an ordinary dispatch from registered immutable objects without submitting a prompt.

    legacy_contract keeps the earlier review contract, only for the retry of a Grok Build attempt
    whose prior receipt froze it (see grok_legacy_contract).
    """
    native = transport == "codex-native"
    agy = transport == validator.AGY_TRANSPORT
    grok = transport == validator.GROK_TRANSPORT
    freehand = transport == validator.FREEHAND_TRANSPORT
    label = {validator.AGY_TRANSPORT: "Antigravity CLI dispatch",
             validator.GROK_TRANSPORT: "Grok Build CLI dispatch",
             validator.FREEHAND_TRANSPORT: "FreeHand CLI dispatch",
             "codex-native": "native dispatch", "claude-cli": "Claude CLI dispatch"}[transport]
    assignment = prepared_assignment if prepared_assignment is not None else launching_assignment(state, args.assignment, label)
    if assignment.get("continuation"):
        raise ValueError(f"{label} does not render quota continuations; use check-replacement-output and the documented handoff instructions")
    requested = assignment.get("requested") or {}
    if requested.get("transport") != transport:
        raise ValueError(f"{label} supports only a configured {transport} assignment")
    role = assignment["spec"]["role"]
    packet_only = getattr(args, "packet_only", False)
    if packet_only and (transport != "claude-cli" or role != "reviewer"):
        raise ValueError("--packet-only requires a Claude reviewer assignment")
    if (agy or grok) and role != "reviewer":
        raise ValueError(f"{label} renderer supports only reviewer assignments")
    freehand_writer_role = freehand and role == "writer"
    if freehand_writer_role:
        require_freehand_writer(backend.binary)
        require_freehand_writer_record(state, state.get("record_sha256"))
    packet_id, packet = dispatch_packet(state, assignment)
    artifact_id = packet["artifact"]
    verify_dispatch_snapshot(backend, state, freehand_writer=freehand_writer_role)
    sealed = safe.strict_json(backend.frozen(packet_id))
    if sealed["packet"] != packet:
        raise ValueError("registered packet differs from immutable packet object")
    review_caps = read_capabilities(backend.binary) if freehand and role == "reviewer" else {}
    # Reviewer contracts use finding identity once the skill and the record CLI agree; a missing
    # or different capability stops here with the upgrade instruction, before any rendering.
    identity = {} if legacy_contract else review_identity(
        backend, state, assignment["spec"], chunked=agy and is_chunked_agy(state, assignment))
    contract, template, instructions = output_contract(
        role, args.assignment, packet_id, artifact_id, transport=transport,
        artifact_reference=review_caps.get("freehand_artifact_reference") is True,
        packet_reference=review_caps.get("freehand_packet_reference") is True, **identity)
    if freehand and role == "writer":
        instructions += freehand_writer_contract(args.assignment, packet_id, artifact_id,
                                                 assignment["spec"]["editable_scope"])
    effort = assignment_effort(backend, state, assignment)
    if agy and is_chunked_agy(state, assignment):
        backend.output_path(assignment["spec"]["output_destination"], registered=True)
        argv = agy_launch_arguments(requested, effort)
        argv[0], version = agy_chunk_client(read_capabilities(backend.binary))
        return {"assignment": args.assignment, "packet": packet_id, "artifact": artifact_id, "role": role,
                "mode": "agy-chunks-v1", "agy_version": version, "argv": agy_reviewer_argv(argv),
                "turns": agy_chunk_plan(backend, assignment, packet_id, artifact_id),
                "final_output": {"contract": contract, "template": template}, "requested": requested,
                **({"effort_resolution": effort} if effort is not None else {}),
                "writes": False, "dispatch": "none",
                "limits": "Send each turn verbatim after the prior matching acknowledgement in one fresh session. "
                          "Retain stdin and stdout streams. Import requires the complete final local generation record."}
    if native:
        task_name = native_task_name(args.assignment, packet_id, artifact_id)
        title = "Agents Collab native dispatch v1"
        transport_header = f"Native-Task-Name: {task_name}\n"
        transport_fields = {"task_name": task_name}
        launch = ("Pass task_name exactly as the native task_name and message verbatim to the native tool "
                  "with the requested controls. Transport may expose opaque text; never infer its plaintext.")
    elif agy:
        title = AGY_DISPATCH_TITLE
        transport_header = ""
        transport_fields = {"argv": agy_reviewer_argv(agy_launch_arguments(requested, effort))}
        launch = ("Pass the exact message as the content of one agy stream-json user event on stdin, "
                  "close stdin, and retain the terminal result response from a fresh process. "
                  "import-review refuses a result unless its verification entries echo every position "
                  "checkpoint and the final end marker exactly once.")
    elif grok:
        title = GROK_DISPATCH_TITLE
        transport_header = ""
        transport_fields = {"argv": grok_launch_arguments(requested, effort, environment=grok_environment)}
        launch = ("The Grok message and argv are a read-only preview. Before every launch, use "
                  "grok-prepare --record RECORD --assignment ID to allocate the session and write its receipt. "
                  "Verify the sandbox and read-only OAuth access, then use the prepared argv, cwd, and environment "
                  "as described in the Grok review procedure.")
    elif freehand:
        title = FREEHAND_DISPATCH_TITLE
        transport_header = ""
        transport_fields = {"argv": freehand_launch_arguments(requested, effort), "stdin": "message",
                            "freehand_version": FREEHAND_VERSION}
        launch = ("The host supplies one fresh, isolated FreeHand " + FREEHAND_VERSION + " process with its "
                  "existing authentication; this helper launches nothing, manages no sandbox, changes no "
                  "provider setting and reads no credentials. Run argv, pass the exact message as UTF-8 on "
                  "stdin and close stdin. Never resume a session. Retain the complete stdout NDJSON inside "
                  "task host/ and write the terminal result summary byte for byte to the output destination. ")
        if role == "writer":
            launch += ("The host controls the writer's tools and isolated checkout. Wait for the process to exit "
                       "and capture its actual exit code. Only after an observed zero exit with a completed result, "
                       "record completion with observe --state completed --invocation SESSION --exit-code 0 "
                       "--freehand-events STREAM, using the session event id. For a nonzero exit, record an "
                       "interrupted observation with the actual code and preserve the stream. "
                       "The engine accepts only one unresumed session for the "
                       "exact model whose tool_start and tool_end events match the reported tool calls and "
                       "whose report begins with the exact identity lines. Verify source changes and checks "
                       "separately; the report and stream do not show them.")
        else:
            launch += ("Record the session event id as the invocation with the observed exit code, and import "
                       "the result with import-review --freehand-events STREAM. The importer accepts only one "
                       "unresumed session for the exact model with no tool activity.")
    else:
        title = "Agents Collab Claude CLI dispatch v1"
        transport_header = ""
        transport_fields = {}
        if role == "reviewer":
            transport_fields["argv"] = claude_reviewer_argv(requested, effort, packet_only=packet_only)
        launch = ("Pass message verbatim as UTF-8 on standard input to a fresh Claude CLI process "
                  "with the requested controls. Retain the CLI-reported terminal message exactly.")
        if packet_only:
            launch += (" Verify empty tools, skills and MCP servers at startup and no tool activity. "
                       "These launch options are not recorded policy or proof of isolation.")
    backend.output_path(assignment["spec"]["output_destination"], registered=True)
    message = render_dispatch_message(backend, assignment, packet_id, artifact_id, transport,
                                      title, transport_header, instructions)
    message_bytes = message.encode("utf-8")
    terminal = (" A reviewer's terminal final message must itself be the complete review JSON; import that retained message, "
                "and treat a result file, preview, wait summary or self-report as no terminal evidence."
                if role == "reviewer" else " Retain the writer's final report and observe actual completion before freezing a review packet.")
    return {"assignment": args.assignment, "packet": packet_id, "artifact": artifact_id, **transport_fields,
            "role": role, "final_output": {"contract": contract, "template": template},
            "requested": requested, **({"effort_resolution": effort} if effort is not None else {}),
            "message": message, "message_sha256": safe.digest(message_bytes),
            "writes": False, "dispatch": "none",
            "limits": "Read-only message construction, not permission, a lease, delivery evidence or a worker-liveness check. "
                      "The host must verify authorized launch state. " + launch + " "
                      "Do not replace the message with a file path or retry an uncertain invocation." + terminal}


def native_dispatch(backend, args, state):
    return render_dispatch(backend, args, state, "codex-native")


GROK_PRIVATE_CONFIG = b"""[features]
telemetry = false
[marketplace]
default_skills_installs_purged = true
official_marketplace_auto_installed = true
[[marketplace.sources]]
name = "xAI Official"
git = "https://github.com/xai-org/plugin-marketplace.git"
"""


def grok_attempt_assignment(state, assignment_id):
    matches = [a for a in state["assignments"] if a["spec"]["id"] == assignment_id]
    if (len(matches) != 1 or matches[0]["spec"]["role"] != "reviewer"
            or (matches[0].get("requested") or {}).get("transport") != validator.GROK_TRANSPORT):
        raise ValueError("Grok attempt requires one registered Grok Build reviewer")
    return matches[0]


def last_invocation(assignment):
    return next((observation["receipt"]["invocation"]
                 for observation in reversed(assignment.get("observations", []))
                 if observation.get("receipt", {}).get("invocation")), None)


def check_private_grok_directory(path):
    info = path.stat()
    if not stat.S_ISDIR(info.st_mode) or info.st_uid != os.geteuid() or info.st_mode & 0o077:
        raise ValueError("Grok attempt storage must be a private directory owned by the host user")


def grok_attempt_location(backend, assignment_id):
    return backend.host / "grok-attempts" / safe.digest(assignment_id.encode("utf-8"))


def grok_attempt_root(backend, assignment_id):
    root = safe.private_dir(grok_attempt_location(backend, assignment_id))
    check_private_grok_directory(root)
    return root


def open_attempt_lock(root):
    try:
        import fcntl
    except ImportError:
        raise ValueError("Grok attempt preparation requires POSIX file locks") from None
    fd = os.open(root / "lock", os.O_CREAT | os.O_RDWR | os.O_NOFOLLOW, 0o600)
    lock = os.fdopen(fd, "rb+")
    try:
        info = os.fstat(fd)
        if not stat.S_ISREG(info.st_mode) or info.st_uid != os.geteuid() or info.st_mode & 0o077:
            raise ValueError("Grok attempt lock must be a private file")
        fcntl.flock(fd, fcntl.LOCK_EX | fcntl.LOCK_NB)
    except BaseException:
        lock.close()
        raise
    return lock


def read_grok_attempt_receipt(attempt, assignment_id):
    receipt = safe.strict_json(safe.read_regular(attempt / "prepared.json", MAX_INPUT))
    if (not isinstance(receipt, dict) or receipt.get("session_id") != attempt.name
            or receipt.get("assignment") != assignment_id or receipt.get("attempt") != str(attempt)):
        raise ValueError("Grok preparation receipt does not match its session and assignment")
    return receipt


def grok_legacy_contract(receipt):
    """Whether a preparation receipt froze the earlier review contract (schema_version 1).

    A receipt records the finding identity version its prompt rendered. A receipt written before
    finding identity has no such field: its prompt is the earlier contract, which is reproduced
    exactly so the stored digest still verifies. Any other version is not one this skill renders.
    """
    if "finding_identity" not in receipt:
        return True
    version = receipt["finding_identity"]
    if type(version) is not int or version != FINDING_IDENTITY:
        raise ValueError("Grok preparation receipt records a finding identity this skill does not render")
    return False


def check_grok_preparation(backend, state, assignment, invocation):
    spec = assignment["spec"]
    error = "Grok Build requires a matching preparation receipt for the observed session"
    try:
        if not isinstance(invocation, str) or str(uuid.UUID(invocation)) != invocation:
            raise ValueError("invalid session UUID")
        attempt = grok_attempt_location(backend, spec["id"]) / invocation
        prepared = read_grok_attempt_receipt(attempt, spec["id"])
        legacy = grok_legacy_contract(prepared)
    except (OSError, ValueError):
        raise ValueError(error) from None

    packet_id, packet = dispatch_packet(state, assignment)
    artifact_id = packet["artifact"]
    # Rebuild the contract the receipt froze. The digest below still has to match it exactly.
    identity = {} if legacy else review_identity(backend, state, spec)
    _, _, instructions = output_contract(spec["role"], spec["id"], packet_id, artifact_id, **identity)
    message = render_dispatch_message(backend, assignment, packet_id, artifact_id,
                                      validator.GROK_TRANSPORT, GROK_DISPATCH_TITLE, "", instructions)
    expected = {
        "packet": packet_id,
        "artifact": artifact_id,
        "requested": assignment["requested"],
        "effort_resolution": assignment_effort(backend, state, assignment),
        "message_sha256": safe.digest(message.encode("utf-8")),
    }
    if any(prepared.get(key) != value for key, value in expected.items()):
        raise ValueError(error)


def grok_check_init(backend, args, state):
    assignment = grok_attempt_assignment(state, args.assignment)
    if state["state"] != "active" or assignment["state"] != "running":
        raise ValueError("Grok Build startup check requires an active, running reviewer")
    invocation = last_invocation(assignment)
    check_grok_preparation(backend, state, assignment, invocation)
    input_path = safe.safe_path(args.input)
    if backend.host not in input_path.parents or (backend.host / "grok-attempts") in input_path.parents:
        raise ValueError("Grok Build startup evidence must be inside task host/ and outside attempt storage")
    raw = safe.read_regular(input_path, MAX_INPUT)
    if not raw.endswith(b"\n") or len(raw.splitlines()) != 1:
        raise ValueError("expected one complete Grok Build NDJSON initialization event")
    validate_grok_initialization(safe.strict_json(raw), assignment["requested"]["model"], invocation)
    return {"valid_initialization": True, "assignment": args.assignment, "session_id": invocation,
            "event_sha256": safe.digest(raw), "writes": False}


def grok_prepare(backend, args, state):
    assignment = grok_attempt_assignment(state, args.assignment)
    if state["state"] != "active":
        raise ValueError("Grok attempt preparation requires an active task")
    previous = last_invocation(assignment)
    if args.retry_reason is None:
        launching_assignment(state, args.assignment, "Grok preparation")
        if args.absence_established:
            raise ValueError("--absence-established is reserved for a reconciled retry")
    elif assignment["state"] != "interrupted" or not previous or not args.absence_established:
        raise ValueError("Grok retry requires an interrupted invocation and confirmed absence")
    else:
        nonempty(args.retry_reason)
    dispatch_packet(state, assignment)
    # A retry records running and launches from this preparation, so prove the
    # committed status with the current CLI before creating any attempt state.
    verify_dispatch_snapshot(backend, state)
    root = grok_attempt_root(backend, args.assignment)
    with open_attempt_lock(root):
        # Re-read under the local lock before creating a single private attempt.
        current = backend.call("task", "show")["record"]
        if not same_record_snapshot(current, state):
            raise ValueError("assignment changed during Grok attempt preparation; inspect show/check")
        for attempt in root.iterdir():
            if attempt.name != "lock" and safe.safe_path(attempt / "runtime").exists():
                raise ValueError(f"Grok attempt {attempt.name} still has a runtime. "
                                 "Reconcile and clean it before preparation.")
        # A retry repeats the frozen request of its prior receipt, in the contract that receipt froze.
        prior, legacy = None, False
        if args.retry_reason is not None:
            try:
                if str(uuid.UUID(previous)) != previous:
                    raise ValueError("previous session ID is not a canonical UUID")
                prior = read_grok_attempt_receipt(root / previous, args.assignment)
                legacy = grok_legacy_contract(prior)
            except (OSError, ValueError):
                raise ValueError("Grok retry requires a matching prior preparation receipt. "
                                 "Reconcile the recorded session before retrying.") from None
        session = str(uuid.uuid4())
        attempt = root / session
        attempt.mkdir(mode=0o700)
        try:
            runtime = safe.private_dir(attempt / "runtime")
            workspace, user_home, grok_home, temp = (
                safe.private_dir(runtime / name) for name in ("workspace", "user-home", "grok-home", "tmp"))
            safe.atomic_write(grok_home / "config.toml", GROK_PRIVATE_CONFIG)
            environment = {
                "HOME": str(user_home), "GROK_HOME": str(grok_home), "TMPDIR": str(temp),
                "PATH": os.defpath, "LANG": "en_US.UTF-8",
                "GROK_DISABLE_AUTOUPDATER": "1", "GROK_TELEMETRY_ENABLED": "0",
                "GROK_TELEMETRY_TRACE_UPLOAD": "0", "GROK_WORKFLOWS": "0",
            }
            dispatch = render_dispatch(backend, args, current, validator.GROK_TRANSPORT,
                                       prepared_assignment=assignment, grok_environment=environment,
                                       legacy_contract=legacy)
            if prior is not None:
                for key in ("assignment", "packet", "artifact", "message_sha256", "requested", "effort_resolution"):
                    if prior.get(key) != dispatch.get(key):
                        raise ValueError("Grok retry differs from the earlier frozen request")
            prompt = workspace / "prompt.txt"
            safe.atomic_write(prompt, dispatch["message"].encode("utf-8"))
            receipt = {key: dispatch[key] for key in ("assignment", "packet", "artifact", "message_sha256", "requested")}
            if "effort_resolution" in dispatch:
                receipt["effort_resolution"] = dispatch["effort_resolution"]
            if not legacy:
                # The contract version this prompt froze; import and retry rebuild the same one.
                receipt["finding_identity"] = FINDING_IDENTITY
            receipt.update(
                session_id=session, previous_invocation=previous, retry_reason=args.retry_reason,
                argv=[*dispatch["argv"], "--session-id", session, "--prompt-file", str(prompt)],
                cwd=str(workspace), environment=environment, grok_home=str(grok_home),
                prompt_file=str(prompt), oauth_location=str(grok_home / "auth.json"), attempt=str(attempt))
            safe.atomic_write(attempt / "prepared.json", encoded(receipt))
        except BaseException:
            shutil.rmtree(attempt)
            raise
    return {**receipt, "writes": True, "dispatch": "none",
            "limits": "Host must verify the effective boundary and read-only OAuth access before launch. "
                      "Run grok-check-init on the first complete stdout event while the reviewer is running. "
                      "This command does not attach credentials, preflight extensions, launch, or attest worker state."}


def grok_cleanup(backend, args, state):
    assignment = grok_attempt_assignment(state, args.assignment)
    if not args.absence_established:
        raise ValueError("Grok cleanup requires the host to establish process absence")
    if str(uuid.UUID(args.session_id)) != args.session_id:
        raise ValueError("Grok attempt session ID must be a canonical UUID")
    root = grok_attempt_root(backend, args.assignment)
    with open_attempt_lock(root):
        current = backend.call("task", "show")["record"]
        if current["revision"] != state["revision"]:
            raise ValueError("assignment changed during Grok attempt cleanup; inspect show/check")
        if assignment["state"] in {"running", "unknown"}:
            raise ValueError("reconcile the Grok assignment before cleanup")
        attempt = safe.safe_path(root / args.session_id)
        check_private_grok_directory(attempt)
        receipt = {"session_id": args.session_id, "runtime_removed": True}
        try:
            read_grok_attempt_receipt(attempt, args.assignment)
        except FileNotFoundError:
            if any(observation["receipt"].get("invocation") == args.session_id
                   for observation in assignment["observations"]):
                raise ValueError("A recorded Grok session requires its preparation receipt for cleanup.") from None
            receipt["incomplete_preparation"] = True
        runtime = safe.safe_path(attempt / "runtime")
        if runtime.exists():
            if not shutil.rmtree.avoids_symlink_attacks:
                raise ValueError("safe recursive cleanup is unavailable on this host")
            # A provider refresh could replace the staged OAuth link by rename.
            auth = safe.safe_path(runtime / "grok-home") / "auth.json"
            try:
                auth_mode = auth.lstat().st_mode
            except FileNotFoundError:
                pass
            else:
                if not stat.S_ISLNK(auth_mode):
                    raise ValueError(f"Grok cleanup found an unexpected OAuth entry at {auth}. "
                                     "The private runtime was retained for reconciliation.")
            shutil.rmtree(runtime)
        cleanup = attempt / "cleaned.json"
        if not cleanup.exists():
            safe.atomic_write(cleanup, encoded({**receipt, "assignment": args.assignment}))
    return {**receipt, "receipt": str(cleanup), "dispatch": "none"}


LAUNCH_REASON = "Persist intent before authorized host dispatch"


def check_observation(args):
    """Reject contradictory observation flags before any record or trace is written."""
    reconciled = getattr(args, "reconciled", False)
    absent = getattr(args, "absence_established", False)
    if args.state == "launching":
        if args.invocation or reconciled or absent or args.exit_code is not None or getattr(args, "process_start", None):
            raise ValueError("launching records intent only: omit --invocation, --exit-code, --process-start, --reconciled and --absence-established")
        return
    if getattr(args, "lead_effort", None) is not None:
        raise ValueError("--lead-effort can be supplied only when recording launch intent")
    if getattr(args, "freehand_events", None) is not None and args.state != "completed":
        raise ValueError("--freehand-events records only a FreeHand writer completion")
    if absent and not reconciled:
        raise ValueError("--absence-established requires --reconciled")
    if (reconciled or absent) and not (args.reason and args.reason.strip()):
        raise ValueError("--reconciled/--absence-established require an explicit --reason stating the host evidence")


def receipt(args, state, launching=False, effort=None, *, agy_chunks=False):
    """Build a host receipt. Flags are host assertions; nothing here proves them."""
    if launching or args.state == "launching":
        reason = LAUNCH_REASON if launching or not args.reason else nonempty(args.reason)
        if effort and effort["policy"] == LEAD_EFFORT_POLICY:
            reason = LEAD_EFFORT_PREFIX + effort["resolved"] + "\n" + reason
        return {"schema_version": 1, "assignment": args.id if launching else args.assignment,
                "state": "launching", "invocation": None, "process_start": None,
                "interface_model": None, "interface_effort": None,
                "observed_model": None, "observed_effort": None,
                "boundary_observations": "Host dispatch has not occurred; restrictions remain unobserved" if launching else nonempty(args.boundary_observations),
                "exit_code": None, "reason": reason,
                "reconciled": False, "absence_established": False,
                **({"agy_chunks": True} if agy_chunks else {})}
    reconciled = bool(getattr(args, "reconciled", False))
    absent = bool(getattr(args, "absence_established", False))
    reason = args.reason if args.reason else f"Host reported {args.state} observation; not declared reconciled"
    return {"schema_version": 1, "assignment": args.assignment, "state": args.state,
            "invocation": args.invocation, "process_start": getattr(args, "process_start", None),
            "interface_model": args.interface_model, "interface_effort": args.interface_effort,
            "observed_model": None, "observed_effort": None,
            "boundary_observations": nonempty(args.boundary_observations),
            "exit_code": args.exit_code, "reason": nonempty(reason),
            "reconciled": reconciled, "absence_established": absent}


GENERIC_COMMANDS = {
    ("writer", "launch-agy"), ("writer", "complete-agy"), ("finding", "resolve"), ("task", "block"), ("task", "activate"),
                    ("task", "cancel"), ("task", "reconcile"), ("task", "complete")}


def check_command(args):
    if (args.entity, args.action) not in GENERIC_COMMANDS:
        raise ValueError("generic mutation limited to the task, finding and Agy writer commands listed by command --help")


def assignment_request(state, agent, role):
    recipe = state["spec"].get("writer_recipe")
    if role != "writer" or not recipe:
        return state["profile"]["agents"].get(agent, {})
    # The writer slot retains its original agent name. A completed handoff
    # changes the actual writer used for subsequent repair assignments.
    members = state["profile"]["routing"]["writer_recipes"][recipe["name"]]
    index = len(recipe["unavailable"]) + len(state.get("writer_preflight_unavailable", []))
    if index >= len(members):
        raise ValueError("writer recipe exhausted before launch")
    writer = next((row["continuation"]["handoff"]["agent"]
                   for row in reversed(state["assignments"])
                   if row["spec"]["role"] == "writer" and row.get("continuation")),
                  members[index])
    requested = dict(state["profile"]["agents"][writer])
    if recipe["effort"] is not None:
        requested["reasoning"] = recipe["effort"]
    return requested


def qualified_grok_writer_client():
    candidate = shutil.which("grok")
    if candidate is None:
        raise ValueError("Grok Build executable was not found")
    client = Path(candidate).resolve(strict=True)
    if grok_version_token(version_output([str(client), "--no-auto-update", "--version"],
                                        cwd="/", env={"PATH": "/usr/bin:/bin"})) not in grok_writer.QUALIFIED_VERSIONS:
        versions = " or ".join(grok_writer.QUALIFIED_VERSIONS)
        raise ValueError(f"Grok writer requires qualified CLI version {versions}")
    return client


def grok_scoped_baseline(backend, artifact, scope):
    baseline = safe.strict_json(backend.frozen(artifact))
    entries = {e["path"]: e for e in baseline["entries"]}
    return {path: backend.frozen(entries[path]["object"]).decode("utf-8") for path in scope}


GROK_TIMEOUT_REASON = "Host reaped the timed-out Grok proposal process; inspect private attempt receipts"
GROK_LEGACY_REASON = "Host launch ended without a publishable result; inspect private attempt receipts"


def grok_retry_job(state, args, capabilities):
    version = capabilities.get("grok_proposal_retry")
    if type(version) is not int or version != 1:
        raise ValueError("Configured CLI lacks Grok proposal retry support")
    if (state["schema_version"] != 13 or state["state"] != "active"
            or args.actor not in state["spec"]["decision_authorities"]):
        raise ValueError("Grok proposal retry requires an active schema 13 task and a decision authority")
    if state["spec"].get("review_required"):
        raise ValueError("The routine review opt-in route requires a stable writer session; no proposal retry")
    job = next((j for j in state["assignments"] if j["spec"]["id"] == args.assignment), None)
    if not job or job["state"] != "interrupted" or len(job["observations"]) != 3:
        raise ValueError("Grok proposal retry requires one interrupted first attempt")
    stop = job["observations"][-1]
    failed = stop["receipt"]
    if (args.approve_retry != stop["raw"] or not failed.get("invocation")
            or not failed["reconciled"] or not failed["absence_established"]
            or failed.get("grok_writer") or failed["reason"] not in (GROK_TIMEOUT_REASON, GROK_LEGACY_REASON)):
        raise ValueError("Retry requires the exact reconciled proposal interruption, not a file turn")
    return job


def check_empty_grok_attempt(root, expected):
    # An older generic interruption cannot prove a timeout. Approval explicitly
    # attests the host verified that timeout and the child's absence separately.
    check_private_grok_directory(root)
    if ({entry.name for entry in root.iterdir()} != {
            "binding.json", "grok-writer.sb", "lock", "runtime", "stdout.json", "stderr.txt"}
            or not safe.safe_path(root / "runtime/grok-home").is_dir()
            or os.path.lexists(root / "runtime/grok-home/auth.json")
            or not safe.read_regular(root / "grok-writer.sb", MAX_INPUT)
            or safe.strict_json(safe.read_regular(root / "binding.json", MAX_INPUT)) != expected
            or safe.read_regular(root / "stdout.json", grok_writer.MAX_RECEIPT)
            or safe.read_regular(root / "stderr.txt", grok_writer.MAX_RECEIPT)):
        raise ValueError("Grok proposal retry requires a matching empty attempt with no file work")


def grok_writer_root(backend, assignment):
    # Both inference sessions, file turns and completion share one assignment lock.
    return safe.safe_path(backend.host / "grok-writer" / safe.digest(assignment["spec"]["id"].encode()))


def grok_inference_directory(backend, assignment):
    root = grok_writer_root(backend, assignment)
    if any(o["receipt"].get("grok_proposal_retry") for o in assignment["observations"]):
        root = root / "retry"
    return safe.safe_path(root)


def run_grok_writer(backend, args, state):
    capabilities = require_grok_writer(backend.binary, 1 if state["schema_version"] == 12 else 2)
    retry = args.approve_retry is not None
    job = (grok_retry_job(state, args, capabilities) if retry else
           launching_assignment(state, args.assignment, "Grok writer"))
    grok_writer.proposal_budget(args.timeout_seconds, job["deadline"])
    if job["spec"]["role"] != "writer" or job["requested"]["transport"] != validator.GROK_WRITER:
        raise ValueError("Grok writer launch requires the explicit grok-build-writer transport")
    packet_id, packet = dispatch_packet(state, job)
    verify_dispatch_snapshot(backend, state)
    output = backend.output_path(job["spec"]["output_destination"], registered=True)
    artifact = packet["artifact"]
    scoped = grok_scoped_baseline(backend, artifact, job["spec"]["editable_scope"])
    sealed = safe.strict_json(backend.frozen(packet_id))
    if sealed["packet"] != packet:
        raise ValueError("Grok writer packet differs from immutable source")
    binding = {"assignment": args.assignment, "packet": packet_id, "artifact": artifact}
    acp_required = state["schema_version"] == 13
    if acp_required and not any(scoped.values()):
        raise ValueError("Grok ACP writer requires at least one nonempty editable file")
    prompt = grok_writer.proposal_prompt(binding, sealed, scoped, acp_required=acp_required)
    client = qualified_grok_writer_client()
    credential = grok_writer.credential_store()
    session = str(uuid.uuid4())
    root = grok_writer_root(backend, job)
    if not retry:
        safe.private_dir(root)
    with open_attempt_lock(root):
        latest = backend.call("task", "show")["record"]
        if not same_record_snapshot(latest, state):
            raise ValueError("Grok writer assignment changed before launch")
        prepared = {**binding, "prompt_sha256": safe.digest(prompt.encode())}
        if retry:
            check_empty_grok_attempt(root, {**prepared, "session": last_invocation(job)})
        elif any(p.name != "lock" for p in root.iterdir()):
            raise ValueError("Grok writer attempt already exists; reconcile before launch")
        attempt = root / "retry" if retry else root
        if os.path.lexists(output):
            raise ValueError("Grok proposal output already exists")
        running = argparse.Namespace(
            assignment=args.assignment, state="running", invocation=session,
            interface_model=job["requested"]["model"], interface_effort=job["requested"]["reasoning"],
            boundary_observations="Host owns the timed launch and supplied only frozen scoped text.",
            exit_code=None, reason="Host reserves the provider session before launching",
        )
        running.reason += f"; proposal timeout {args.timeout_seconds}s capped by original deadline"
        observed = receipt(running, state)
        if retry:
            observed.update(grok_proposal_retry=args.approve_retry, reconciled=True, absence_established=True,
                            reason="Authority confirms timeout and process absence; " + running.reason)
        backend.begin("grok-writer-run")
        backend.mutation("assignment", "observe", observed, expected_revision=state["revision"])
        try:
            if retry:
                attempt.mkdir(mode=0o700)
            runtime = attempt / "runtime"
            runtime.mkdir(mode=0o700)
            safe.atomic_write(attempt / "binding.json", encoded({**prepared, "session": session}))
            raw = grok_writer.run(client, runtime, attempt, session, prompt, credential,
                                  timeout=args.timeout_seconds, deadline=job["deadline"])
            result = safe.strict_json(raw)
            if not isinstance(result, dict) or result.get("sessionId") != session:
                raise ValueError("Grok output differs from reserved provider session")
            safe.atomic_write(output, raw)
        except (OSError, ValueError, subprocess.SubprocessError) as exc:
            # run() waits for the child before returning or raising, including timeouts.
            running.state = "interrupted"
            running.reconciled = running.absence_established = True
            running.reason = (GROK_TIMEOUT_REASON if isinstance(exc, grok_writer.ProposalTimeout) else
                              "No publishable Grok proposal; reconcile manually")
            backend.mutation("assignment", "observe", receipt(running, state))
            raise
    return {**binding, "session": session, "result": str(output),
            "limits": "Host must approve exact proposed bytes and record passing scoped checks before completion."}


def grok_acp_observation(assignment, state, status, reason):
    args = argparse.Namespace(assignment=assignment["spec"]["id"], state=status, invocation=last_invocation(assignment),
                              interface_model=assignment["requested"]["model"],
                              interface_effort=assignment["requested"]["reasoning"],
                              boundary_observations="Local ACP file tools only; original inference already stopped.",
                              exit_code=-9 if status == "interrupted" else None, reason=reason,
                              reconciled=True, absence_established=True)
    return receipt(args, state)


def grok_prefix(attempt, observation, approved, original, actor):
    # The engine has replayed this committed witness against the frozen files.
    # Never substitute a later host file, even if its proposal looks equivalent.
    prior = observation["receipt"].get("grok_writer")
    if not prior or observation["receipt"]["state"] != "interrupted" or not prior.get("acp"):
        raise ValueError("No committed recoverable ACP interruption")
    witness = prior["acp"]
    if (any(prior[key] != value for key, value in approved.items())
            or original != prior["provider_json"].encode("utf-8") or witness["approval_actor"] != actor
            or witness["workspace"] != str(attempt / "acp-runtime/project")
            or safe.read_regular(attempt / "acp.ndjson", grok_acp.LIMIT) != witness["transcript"].encode("utf-8")
            or safe.read_regular(attempt / "acp-approvals.json", MAX_INPUT) != encoded({
                key: prior[key] for key in ("packet", "artifact", "approved_files")})
            or os.path.lexists(attempt / "acp-witness.json")
            or os.path.lexists(attempt / "acp-runtime/grok-home/auth.json")
            or safe.read_regular(attempt / "outside-scope/credential-canary.txt", 64) != b"control"):
        raise ValueError("Recovery differs from the original ACP receipts")
    return witness


def grok_writer_acp(backend, args, state):
    recovery = require_grok_writer(backend.binary).get("grok_writer_recovery")
    resume = args.resume
    supported = type(recovery) is int and recovery == 1
    if resume and not supported:
        raise ValueError("Configured CLI lacks Grok writer recovery support")
    matches = [a for a in state["assignments"] if a["spec"]["id"] == args.assignment]
    if (state["schema_version"] != 13 or state["state"] != "active" or len(matches) != 1
            or matches[0]["spec"]["role"] != "writer" or matches[0]["state"] != ("interrupted" if resume else "running")
            or matches[0]["requested"]["transport"] != validator.GROK_WRITER):
        raise ValueError("ACP requires an active Grok writer in the expected running or interrupted state")
    if args.actor not in state["spec"]["decision_authorities"]:
        raise ValueError("ACP requires approval by a declared task authority")
    assignment = matches[0]
    provider_session = last_invocation(assignment)
    packet, spec = dispatch_packet(state, assignment)
    approval = safe.safe_path(args.approvals)
    if backend.host not in approval.parents:
        raise ValueError("ACP approvals must be inside task host/")
    approved = safe.strict_json(safe.read_regular(approval, MAX_INPUT))
    if (not isinstance(approved, dict) or set(approved) != {"packet", "artifact", "approved_files"}
            or approved["packet"] != packet or approved["artifact"] != spec["artifact"]):
        raise ValueError("ACP approvals differ from the running writer packet")
    verify_dispatch_snapshot(backend, state)
    attempt = grok_inference_directory(backend, assignment)
    client = qualified_grok_writer_client()
    with open_attempt_lock(grok_writer_root(backend, assignment)):
        latest = backend.call("task", "show")["record"]
        if not same_record_snapshot(latest, state):
            raise ValueError("Grok writer assignment changed before ACP launch")
        prepared = safe.strict_json(safe.read_regular(safe.safe_path(attempt / "binding.json"), MAX_INPUT))
        if (prepared.get("session") != provider_session or prepared.get("assignment") != args.assignment
                or prepared.get("packet") != packet or prepared.get("artifact") != spec["artifact"]):
            raise ValueError("ACP launch differs from the retained inference binding")
        if os.path.lexists(attempt / "runtime/grok-home/auth.json"):
            raise ValueError("Inference sign-in link is still present")
        output = safe.safe_path(assignment["spec"]["output_destination"])
        if backend.host not in output.parents:
            raise ValueError("Grok writer result must be inside task host/")
        original = safe.read_regular(safe.safe_path(attempt / "stdout.json"), grok_writer.MAX_RECEIPT)
        if safe.read_regular(output, grok_writer.MAX_RECEIPT) != original:
            raise ValueError("ACP launch requires the original authenticated proposal")
        baseline = grok_scoped_baseline(backend, spec["artifact"], assignment["spec"]["editable_scope"])
        binding = {"assignment": args.assignment, "packet": packet, "artifact": spec["artifact"]}
        prompt = grok_writer.proposal_prompt(binding, safe.strict_json(backend.frozen(packet)), baseline,
                                             acp_required=True)
        if prepared != {**binding, "session": provider_session, "prompt_sha256": safe.digest(prompt.encode())}:
            raise ValueError("ACP inference binding differs from the frozen brief")
        changes = grok_acp.approved_proposal(original, prepared, baseline, approved["approved_files"])
        # Record keys in the same deterministic order used by retained replay.
        approved = {"packet": packet, "artifact": spec["artifact"],
                    "approved_files": dict(sorted(approved["approved_files"].items()))}
        latest_observation = assignment["observations"][-1]
        excluded = {obs["receipt"].get("invocation") for job in state["assignments"] for obs in job["observations"]}
        excluded.update(obs["receipt"]["grok_writer"]["acp"]["session"] for job in state["assignments"]
                        for obs in job["observations"] if obs["receipt"].get("grok_writer"))
        receipts = attempt
        if resume:
            prefix = grok_prefix(attempt, latest_observation, approved, original, args.actor)
            baseline, changes = grok_acp.restore(prefix, baseline, changes)
            receipts = attempt / "resume"
            if os.path.lexists(receipts):
                raise ValueError("An ACP resume directory already exists; reconcile the attempt")
            observed = grok_acp_observation(assignment, state, "running",
                "Resume only unconfirmed ACP files after the recorded host wait; all prior grants revoked")
            observed["grok_resume"] = latest_observation["raw"]
            backend.begin("grok-writer-acp-resume")
            backend.mutation("assignment", "observe", observed, expected_revision=state["revision"])
            receipts.mkdir(mode=0o700)
        elif latest_observation["receipt"].get("grok_resume"):
            raise ValueError("ACP recovery is already reserved; reconcile before any further work")
        runtime = receipts / "acp-runtime"
        runtime.mkdir(mode=0o700)
        safe.atomic_write(receipts / "acp-approvals.json", encoded(approved))
        binding = {"inference_session": provider_session, "proposal_sha256": safe.digest(original),
                   "approval_actor": args.actor}
        try:
            witness = grok_acp.run(client, runtime, receipts, baseline, changes, excluded_sessions=excluded)
        except grok_acp.Interrupted as exc:
            if not supported or resume:
                raise
            observed = grok_acp_observation(assignment, state, "interrupted",
                "Host reaped the ACP child after SIGKILL between callbacks; unused approvals revoked")
            observed["grok_writer"] = {**approved, "provider_json": original.decode("utf-8"), "checks": {},
                                       "acp": {**exc.witness, **binding}}
            backend.begin("grok-writer-acp-interruption")
            backend.mutation("assignment", "observe", observed, expected_revision=state["revision"])
            raise ValueError("Recorded interrupted ACP writer; inspect check before explicit --resume") from None
        output_receipt = receipts / "acp-witness.json"
        safe.atomic_write(output_receipt, encoded({**witness, **binding}))
    return {"session": witness["session"], "inference_session": provider_session,
            "approved_files": approved["approved_files"], "witness": str(output_receipt)}


def grok_completion(backend, args, assignment, state):
    path = getattr(args, "grok_writer_evidence", None)
    require_grok_writer(backend.binary, 1 if state["schema_version"] == 12 else 2)
    if path is None:
        raise ValueError("Grok writer completion requires --grok-writer-evidence")
    approval = safe.safe_path(path)
    if backend.host not in approval.parents:
        raise ValueError("Grok approval/check evidence must be inside task host/")
    evidence = safe.strict_json(safe.read_regular(approval, MAX_INPUT))
    if not isinstance(evidence, dict) or set(evidence) != {"packet", "artifact", "approved_files", "checks"}:
        raise ValueError("Grok approval evidence requires packet, artifact, approved_files and checks")
    result = safe.safe_path(assignment["spec"]["output_destination"])
    if backend.host not in result.parents:
        raise ValueError("Grok result must be inside task host/")
    raw = safe.read_regular(result, grok_writer.MAX_RECEIPT)
    attempt = grok_inference_directory(backend, assignment)
    prepared = safe.strict_json(safe.read_regular(safe.safe_path(attempt / "binding.json"), MAX_INPUT))
    original = safe.read_regular(safe.safe_path(attempt / "stdout.json"), grok_writer.MAX_RECEIPT)
    if (prepared.get("session") != args.invocation or prepared.get("assignment") != args.assignment
            or any(prepared.get(key) != evidence[key] for key in ("packet", "artifact"))
            or raw != original):
        raise ValueError("Grok completion differs from the retained authenticated attempt")
    result = {**evidence, "provider_json": raw.decode("utf-8")}
    if state["schema_version"] == 13:
        running = assignment["observations"][-1]["receipt"]
        resume = running.get("grok_resume")
        receipts = attempt / "resume" if resume else attempt
        witness = safe.strict_json(safe.read_regular(receipts / "acp-witness.json", MAX_INPUT))
        approved = safe.strict_json(safe.read_regular(receipts / "acp-approvals.json", MAX_INPUT))
        trace = safe.read_regular(receipts / "acp.ndjson", grok_acp.LIMIT)
        if (approved != {key: evidence[key] for key in ("packet", "artifact", "approved_files")}
                or witness.get("transcript_sha256") != safe.digest(trace)):
            raise ValueError("Completion differs from the exact approved ACP session")
        if resume:
            grok_prefix(attempt, assignment["observations"][-2], approved, original, args.actor)
            witness["transcript"] = trace.decode("utf-8")
        result["acp"] = witness
    return result


def run_bound(backend, args, state, plan=None):
    if args.command == "context":
        return context(backend, args, state, plan)
    if args.command == "writer-next":
        return backend.mutation("task", "advance-writer", {"agent": args.unavailable, "reason": nonempty(args.reason)})
    if args.command == "assignment":
        requested = assignment_request(state, args.agent, args.role)
        effort = resolve_assignment_effort(backend, state, requested, args.role, args.packet,
                                           lead_effort=args.lead_effort, new_intent=True)
        value = {"id": args.id, "packet": args.packet, "agent": args.agent, "role": args.role,
                 "editable_scope": state["spec"]["editable_scope"] if args.role == "writer" else [],
                 "output_destination": str(backend.output_path(args.output_destination))}
        chunked = (requested.get("transport") == validator.AGY_TRANSPORT
                   and check_agy_launch(backend, state, {"spec": value}, requested, effort))
        if requested.get("transport") == validator.FREEHAND_TRANSPORT:
            if args.role == "writer":
                require_freehand_writer(backend.binary)
            freehand_launch_arguments(requested, effort)
        if requested.get("transport") == validator.GROK_WRITER:
            require_grok_writer(backend.binary, 1 if state["schema_version"] == 12 else 2)
        if effort is not None:
            backend.workflow_data["effort_resolution"] = effort
        if requested.get("transport") == validator.AGY_WRITER:
            spec = state["spec"]
            require_agy_writer(backend.binary,
                               agy_writer_version(spec["editable_scope"], spec.get("agy_create_with_scratch", False)))
        prepared = backend.mutation("assignment", "prepare", value)
        observed = receipt(args, state, launching=True, effort=effort, agy_chunks=chunked)
        if requested.get("transport") == validator.AGY_WRITER:
            intent = reserve_agy_writer(backend, observed, state["spec"])
        else:
            intent = backend.mutation("assignment", "observe", observed)
        result = {"prepared": prepared, "launch_intent": intent, "dispatch": "Host may now dispatch the authorized assignment"}
        if effort is not None:
            result["effort_resolution"] = effort
        return result
    if args.command == "extend-review":
        return backend.mutation("task", "extend-review", raw=safe.read_regular(args.input, MAX_INPUT))
    if args.command == "handoff":
        value = safe.strict_json(safe.read_regular(args.input, MAX_INPUT))
        value["output_destination"] = str(backend.output_path(value["output_destination"]))
        result = backend.mutation("assignment", "handoff", value)
        return {"result": result,
                "dispatch": "None. Inspect show and record observe launching. Run check-replacement-output "
                            "immediately before launch. Use a fresh execution identity and the retained instructions."}
    if args.command == "observe":
        check_observation(args)
        effort = None
        chunked = False
        assignment = next((a for a in state["assignments"] if a["spec"]["id"] == args.assignment), None)
        if args.state == "launching" and assignment is None:
            raise ValueError("launching requires an assignment in the checked record; inspect show before proceeding")
        if assignment is not None and args.state in {"launching", "running", "completed"}:
            effort = assignment_effort(backend, state, assignment, lead_effort=args.lead_effort,
                                       new_intent=args.state == "launching")
            requested = assignment.get("requested") or {}
            if args.state == "launching" and requested.get("transport") == validator.AGY_TRANSPORT:
                chunked = check_agy_launch(backend, state, assignment, requested, effort)
            if args.state == "launching" and requested.get("transport") == validator.FREEHAND_TRANSPORT:
                freehand_launch_arguments(requested, effort)
            if effort is not None:
                if args.state != "launching" and args.interface_effort != effort["resolved"]:
                    raise ValueError(f"{effort['requested']} reasoning resolved to {effort['resolved']}; record the accepted level with --interface-effort or reconcile the invocation")
                backend.workflow_data["effort_resolution"] = effort
        completion = freehand_writer_completion(backend, args, assignment)
        if completion is not None:
            completion["receipt"] = receipt(args, state, effort=effort)
            result = backend.mutation("writer", "complete-freehand", completion,
                                      expected_revision=state["revision"])
            backend.workflow_data["freehand_writer_evidence"] = result["result"]["freehand_writer_evidence"]
            return {**result, "limits": "The FreeHand stream check is host-supplied transport evidence, not "
                                        "filesystem isolation, provider attestation, a source diff or check results. "
                                        "Verify the writer's actual changes and checks separately"}
        observed = receipt(args, state, effort=effort, agy_chunks=chunked)
        if args.state == "launching" and assignment["requested"]["transport"] == validator.AGY_WRITER:
            return reserve_agy_writer(backend, observed, state["spec"])
        if (args.state == "completed" and assignment is not None and assignment["spec"]["role"] == "writer"
                and assignment["requested"]["transport"] == validator.GROK_WRITER):
            with open_attempt_lock(grok_writer_root(backend, assignment)):
                observed["grok_writer"] = grok_completion(backend, args, assignment, state)
                return backend.mutation("assignment", "observe", observed, expected_revision=state["revision"])
        if getattr(args, "grok_writer_evidence", None) is not None:
            raise ValueError("Grok evidence applies only to a Grok writer completion")
        return backend.mutation("assignment", "observe", observed)
    if args.command == "import-review":
        input_path = safe.safe_path(args.input)
        raw = safe.read_regular(input_path, MAX_INPUT)
        # A review under finding identity is imported only by a record CLI that agrees on it.
        check_import_identity(backend, raw)
        freehand = freehand_import_paths(
            backend, state, input_path, raw, getattr(args, "freehand_events", None),
            other_streams=any(getattr(args, name, None) is not None
                              for name in ("grok_events", "agy_input", "agy_events")))
        if freehand is not None:
            result = backend.mutation("review", "import-freehand", freehand, expected_revision=state["revision"])
            if "freehand_evidence" in result["result"]:
                backend.workflow_data["freehand_evidence"] = result["result"]["freehand_evidence"]
            return {"result": result, "valid_review": result["result"].get("validation") == "valid_structure_only",
                    "limits": "Command success alone is not a valid review or truth attestation. The FreeHand "
                              "stream check is host-supplied evidence, not filesystem isolation or provider attestation"}
        chunked = check_review_import(backend, state, getattr(args, "grok_events", None), input_path, raw,
                                      agy_input=getattr(args, "agy_input", None),
                                      agy_events=getattr(args, "agy_events", None))
        refusal = packet_witness_refusal(backend, state, raw)
        if refusal:
            kept = backend.host / ("rejected-review-" + uuid.uuid4().hex + ".json")
            safe.atomic_write(kept, raw)
            backend.workflow_data["rejected_original"] = {"path": str(kept), "sha256": safe.digest(raw),
                                                          "reason": refusal}
            backend.save_workflow()
            raise ValueError(refusal + "; original bytes preserved at " + str(kept) +
                             "; nothing was imported. Treat the assignment as blocked, not a completed review")
        if chunked is not None:
            result = backend.mutation("review", "import-chunked", chunked, expected_revision=state["revision"])
            if "agy_chunk_evidence" in result["result"]:
                backend.workflow_data["agy_chunk_evidence"] = result["result"]["agy_chunk_evidence"]
        else:
            result = backend.mutation("review", "import", raw=raw)
        return {"result": result, "valid_review": result["result"].get("validation") == "valid_structure_only",
                "limits": "Command success alone is not a valid review or truth attestation"}
    if args.command == "evidence":
        if any(a["state"] == "launching" for a in state["assignments"]):
            raise ValueError("evidence reconciliation would mark unattached launches unknown; observe them first")
        raw = safe.read_regular(args.input, MAX_INPUT)
        text = raw.decode("utf-8")
        evidence = encoded({"reason": "Host supplied evidence; original UTF-8 bytes SHA-256 " + safe.digest(raw) + "\n" + text})
        result = backend.mutation("task", "reconcile", raw=evidence)
        return {"evidence": safe.digest(evidence), "input_sha256": safe.digest(raw), "result": result,
                "limits": "Evidence retained verbatim inside operation reason; truth and authorization are host responsibilities"}
    if args.command == "complete":
        if state["spec"]["required_approvals"]:
            raise ValueError("helper cannot supply actual approval evidence; use explicit CLI completion contract")
        value = {"artifact": state["current_artifact"],
                 "criteria": {r["id"]: args.evidence for r in state["spec"]["requirements"] if r["kind"] == "criterion"},
                 "checks": {name: args.evidence for name in state["spec"]["required_checks"]},
                 "approvals": {}, "reason": nonempty(args.reason)}
        return backend.mutation("task", "complete", value)
    if args.command == "command":
        check_command(args)
        return backend.mutation(args.entity, args.action, raw=safe.read_regular(args.input, MAX_INPUT))
    raise ValueError("unknown helper command")


HELP = {
    "writer-next": "record pre-launch unavailability and advance to the next frozen candidate; never dispatches",
    "extend-review": "record an explicit task-only review ceiling amendment; never changes the profile or approves work",
    "context": ("freeze selected source and seal a writer_context or review packet; a review first requires every "
                "changed path in the editable scope since HEAD (staged, unstaged, untracked) to be selected"),
    "assignment": "prepare one writer/reviewer assignment and persist its launch intent",
    "handoff": "record an explicitly approved interrupted Claude-to-Codex continuation from a JSON file; never dispatches",
    "observe": "attach a host observation to an existing assignment (flags default false)",
    "import-review": "import a reviewer JSON result; exit 1 unless valid_structure_only",
    "evidence": ("retain a UTF-8 check/disposition text file and return its object hash; runs task reconcile, "
                 "which also quarantines incomplete staging files; refused while any launch intent is unattached"),
    "complete": ("complete the task with evidence covering every declared criterion/check; every required reviewer "
                 "must pass the current artifact, and no finding disposition overrides a changes_required verdict"),
    "show": "read the current record (revision, assignments, packets, blockers)",
    "check": "verify record integrity and list completion blockers",
    "packet": "print one registered sealed packet",
    "native-dispatch": "read-only identity-bound message for a launching codex-native assignment; does not dispatch",
    "claude-dispatch": "read-only identity-bound message for a launching claude-cli writer or reviewer; does not dispatch",
    "agy-dispatch": "read-only identity-bound message and argv for a launching antigravity-cli reviewer; does not dispatch",
    "grok-dispatch": "preview the Grok Build message and arguments; use grok-prepare before launch",
    "freehand-dispatch": ("read-only identity-bound stdin message and argv for a launching freehand-cli reviewer "
                          "or writer; does not dispatch"),
    "grok-prepare": "allocate a private Grok home and exact prompt for one host-run attempt",
    "grok-writer-run": "launch an authenticated, tool-disabled Grok writer proposal in the host sandbox",
    "grok-writer-acp": "run the exact approved proposal through a credential-free ACP file session",
    "grok-check-init": "validate the first Grok Build event for a running prepared reviewer; read-only",
    "grok-cleanup": "remove a prepared Grok runtime after the host established process absence",
    "check-replacement-output": "revalidate the saved output path for a launching quota replacement; read-only",
    "command": "send a JSON file to one supported low-level task, finding or Agy writer command",
}


class BackendArgumentParser(argparse.ArgumentParser):
    def parse_args(self, args=None, namespace=None):
        # Normalize only the three shared options. The ordinary parser still
        # validates command flags/values; no selector or profile is inferred.
        shared = argparse.ArgumentParser(add_help=False, allow_abbrev=False)
        for name in ("config", "profile", "actor"):
            shared.add_argument("--" + name, action="append")
        options, remaining = shared.parse_known_args(args)

        if remaining and remaining[0] in {"cursor-preflight", "cursor-dispatch"}:
            self.error(validator.CURSOR_RETIREMENT)
        prefix = []
        for name in ("config", "profile", "actor"):
            values = getattr(options, name)
            if values:
                # Python 3.9 argparse represents an attached exact '--' value
                # as [] even for a scalar action. Reject it before hashing;
                # reject the literal string too for consistent newer runtimes.
                if any(not isinstance(value, str) or value == "--" for value in values):
                    self.error("--" + name + " requires text other than the exact '--' sentinel")
                if len(set(values)) != 1:
                    self.error("conflicting --" + name + " values; supply one explicit value")
                prefix.append("--" + name + "=" + values[0])
        return super().parse_args(prefix + remaining, namespace)


def parser():
    result = BackendArgumentParser(description=__doc__, allow_abbrev=False)
    result.add_argument("--config", default=str(safe.DEFAULT_CONFIG), metavar="FILE", help="backend selector only; accepted before or after the command")
    result.add_argument("--profile", default=str(DEFAULT_PROFILE), metavar="FILE", help="collaboration profile, read by storage/start/writer-plan; never a backend selector")
    result.add_argument("--actor", default="lead", metavar="NAME",
                        help="attribution on each mutation, declared as decision authority at start; not authentication or human approval")
    commands = result.add_subparsers(dest="command", required=True)
    commands.add_parser("status", help="manual when absent, otherwise probe configured CLI --version")
    storage_parser = commands.add_parser("storage", help="read-only profile-derived record/host path preview; no task creation or write-access claim")
    storage_parser.add_argument("--repository", required=True, metavar="DIR", help="canonical absolute Git root")
    storage_parser.add_argument("--project", required=True, metavar="ID")
    storage_parser.add_argument("--task", required=True, metavar="ID")
    start_parser = commands.add_parser("start", help="validate unchanged profile, create and activate bounded task")
    start_parser.add_argument("--agy-create-with-scratch", action="store_true",
                              help="allow an Agy writer to create one absent scoped file and one isolated scratch file")
    writer_parser = commands.add_parser("writer-plan", help="preview an ordered writer recipe without creating a record or dispatching")
    writers = start_parser.add_mutually_exclusive_group(required=True)
    writers.add_argument("--writer", metavar="AGENT", help="profile agent or current-session")
    writers.add_argument("--writer-recipe", metavar="NAME", help="named ordered list in routing.writer_recipes")
    writer_parser.add_argument("--writer-recipe", required=True, metavar="NAME")
    for writer_options in (start_parser, writer_parser):
        writer_options.add_argument("--writer-effort", metavar="LEVEL", help="concrete effort for the recipe run, e.g. high")
        writer_options.add_argument("--writer-unavailable", action="append", default=[], metavar="AGENT=REASON",
                                    help="verified unavailable candidate before task creation; repeat in recipe order")
    route_parser = commands.add_parser("route", allow_abbrev=False,
                                      help="select the routine solo route or explicitly require one independent review")
    route_parser.add_argument("--review-required", action="store_true",
                              help="create a task bound to one writer and one independent review")
    for task_parser in (start_parser, route_parser):
        required = task_parser is start_parser
        task_parser.add_argument("--repository", required=required, metavar="DIR", help="canonical absolute Git root")
        task_parser.add_argument("--project", required=required, metavar="ID")
        task_parser.add_argument("--task", required=required, metavar="ID", help="unique task ID; never reused to reset rounds")
        if task_parser is route_parser:
            task_parser.add_argument("--writer", metavar="AGENT", help="profile agent or current-session")
        for flag, metavar, description in (
            ("reviewer", "AGENT", "fixed reviewer; opt-in route requires exactly one"),
            ("scope", "PATH", "exact editable relative path; repeat"),
            ("requirement", "ID=TEXT", "requirement, e.g. R1='Preserve API'; repeat"),
            ("criterion", "ID=TEXT", "acceptance criterion, e.g. C1='Tests pass'; repeat"),
            ("boundary", "TEXT", "authority boundary; at least one"),
            ("check", "NAME", "required check covered at completion; repeat"),
            ("approval", "NAME", "required real approval; helper cannot complete such tasks"),
        ):
            task_parser.add_argument("--" + flag, action="append", default=[], metavar=metavar, help=description)
    for name in ("context", "assignment", "writer-next", "native-dispatch", "claude-dispatch", "agy-dispatch", "grok-dispatch", "freehand-dispatch", "grok-prepare", "grok-check-init", "grok-cleanup", "grok-writer-run", "grok-writer-acp", "check-replacement-output",
                 "extend-review", "handoff", "observe", "import-review", "evidence", "complete",
                 "show", "check", "packet", "command"):
        p = commands.add_parser(name, help=HELP[name])
        p.add_argument("--record", required=True, metavar="DIR", help="collaboration record returned by start")
        if name == "writer-next":
            p.add_argument("--unavailable", required=True, metavar="AGENT", help="current recipe candidate that did not launch")
            p.add_argument("--reason", required=True, help="host evidence of unavailability before launch")
        elif name == "context":
            p.add_argument("--purpose", choices=("writer_context", "review"), required=True)
            p.add_argument("--agy-chunks", action="store_true", help="seal an experimental chunked Antigravity review packet")
            p.add_argument("--paths", action="append", required=True, metavar="PATH", help="one exact source path per flag")
            p.add_argument("--omit-other-paths", metavar="REASON", help="explicit reason applying to all unselected inventory")
            p.add_argument("--unrelated-changes", metavar="REASON",
                           help="review only: declare unselected changed paths outside the editable scope as unrelated "
                                "preexisting work (recorded per path); never use for task changes, never omits scoped changes")
            p.add_argument("--quiescence", required=True, metavar="TEXT", help="host declaration that writer has stopped")
            p.add_argument("--instructions", required=True, metavar="FILE", help="UTF-8 instruction file (a path, not inline text)")
            p.add_argument("--round", type=int, default=0, metavar="N",
                           help="0 for initial writing and initial review; N for repair writer_context and its follow-up review after round N-1 finished")
            p.add_argument("--output", required=True, metavar="FILE", help="new file inside task host/")
        elif name == "assignment":
            p.add_argument("--id", required=True, metavar="ID", help="new stable assignment ID; one per agent/packet")
            p.add_argument("--packet", required=True, metavar="HASH", help="packet hash returned by context")
            p.add_argument("--agent", required=True, metavar="AGENT")
            p.add_argument("--output-destination", required=True, metavar="FILE", help="new file inside task host/")
            p.add_argument("--role", choices=("writer", "reviewer"), required=True)
            p.add_argument("--lead-effort", metavar="LEVEL", help="active lead effort for a delegate using inherit")
        elif name in ("native-dispatch", "claude-dispatch", "agy-dispatch", "grok-dispatch",
                      "freehand-dispatch", "grok-writer-run", "check-replacement-output"):
            p.add_argument("--assignment", required=True, metavar="ID")
            if name == "claude-dispatch":
                p.add_argument("--packet-only", action="store_true",
                               help="reviewer only: request no tools, no permission prompts or session persistence")
            if name == "grok-writer-run":
                p.add_argument("--timeout-seconds", type=int, default=120,
                               help="proposal limit in seconds (1..600; default 120), capped at original deadline")
                p.add_argument("--approve-retry", metavar="INTERRUPTION_SHA256",
                               help="approve one retry of this exact timed-out proposal after confirming absence")
        elif name == "grok-writer-acp":
            p.add_argument("--resume", action="store_true", help="resume one verified interrupted ACP file turn")
            p.add_argument("--assignment", required=True, metavar="ID")
            p.add_argument("--approvals", required=True, metavar="FILE", help="exact approved proposal digests in task host/")
        elif name == "grok-check-init":
            p.add_argument("--assignment", required=True, metavar="ID")
            p.add_argument("--input", required=True, metavar="FILE", help="first complete NDJSON event retained in task host/")
        elif name in ("grok-prepare", "grok-cleanup"):
            p.add_argument("--assignment", required=True, metavar="ID")
            p.add_argument("--absence-established", action="store_true", help="host confirmed the earlier process is absent")
            if name == "grok-prepare":
                p.add_argument("--retry-reason", metavar="TEXT", help="reason for reusing the interrupted assignment, after cleanup")
            else:
                p.add_argument("--session-id", required=True, metavar="UUID")
        elif name == "observe":
            p.add_argument("--assignment", required=True, metavar="ID")
            p.add_argument("--state", required=True, choices=("launching", "running", "completed", "interrupted", "blocked", "unknown"),
                           help="launching only re-records missing intent for a prepared assignment")
            p.add_argument("--invocation", metavar="ID", help="host session/invocation identity; required for running/completed")
            p.add_argument("--process-start", metavar="TEXT", help="optional supplementary process start evidence")
            p.add_argument("--interface-model", metavar="MODEL")
            p.add_argument("--interface-effort", metavar="LEVEL")
            p.add_argument("--lead-effort", metavar="LEVEL", help="active lead effort for inherited launch intent if not already recorded")
            p.add_argument("--exit-code", type=int, metavar="N", help="leave absent when native host does not expose it")
            p.add_argument("--boundary-observations", required=True, metavar="TEXT")
            p.add_argument("--reason", metavar="TEXT", help="required with --reconciled; state the host evidence")
            p.add_argument("--reconciled", action="store_true",
                           help="host asserts it checked this assignment's actual state (default false)")
            p.add_argument("--absence-established", action="store_true",
                           help="host asserts the previous invocation is actually absent; needs --reconciled and --reason; not proof (default false)")
            p.add_argument("--freehand-events", metavar="FILE",
                           help="original FreeHand writer stdout NDJSON inside task host/; required to record a "
                                "FreeHand writer as completed")
            p.add_argument("--grok-writer-evidence", metavar="FILE",
                           help="host approval and check receipts for Grok writer completion")
        elif name in ("import-review", "evidence", "command", "handoff", "extend-review"):
            kind = {"extend-review": "explicit review allowance JSON contract (see backend reference)", "handoff": "explicit handoff JSON contract (see backend reference)", "import-review": "review result JSON file", "evidence": "UTF-8 text file with actual output",
                    "command": "low-level JSON input file"}[name]
            p.add_argument("--input", required=True, metavar="FILE", help=kind)
            if name == "import-review":
                p.add_argument("--grok-events", metavar="FILE", help="original Grok Build reviewer stream inside task host/")
                p.add_argument("--agy-input", metavar="FILE", help="sent Antigravity chunked stdin stream inside task host/")
                p.add_argument("--agy-events", metavar="FILE", help="original Antigravity chunked stdout stream inside task host/")
                p.add_argument("--freehand-events", metavar="FILE",
                               help="original FreeHand reviewer stdout NDJSON inside task host/")
            if name == "evidence":
                p.epilog = ("The text is stored as the reason of a task reconcile mutation. Reconcile also moves "
                            "incomplete files from the record's staging/ to quarantine/ and would mark unattached "
                            "launch intents unknown, so attach every launched invocation with observe first. "
                            "Stored evidence is not proof that a check ran.")
            if name == "command":
                p.add_argument("--entity", choices=("task", "finding", "writer"), required=True)
                p.add_argument("--action", required=True, choices=("resolve", "block", "activate", "cancel", "reconcile", "complete", "launch-agy", "complete-agy"),
                               help="finding: resolve; task: block, activate, cancel, reconcile or complete; writer: launch-agy or complete-agy")
        elif name == "complete":
            p.epilog = ("Rejected or deferred findings cannot complete a task while any current review is "
                        "changes_required. Only a changed artifact with a follow-up round in which every required "
                        "reviewer passes can; the same artifact cannot be re-reviewed or adjudicated.")
            p.add_argument("--evidence", action="append", required=True, metavar="HASH",
                           help="known object covering all declared criteria/checks; repeat")
            p.add_argument("--reason", required=True, metavar="TEXT")
        elif name == "packet":
            p.add_argument("--packet", required=True, metavar="HASH")
    return result


# Reviewer transports that only the CLI renderer and importer can check. Manual mode has
# neither, so an assignment on one of these transports is blocked before any packet or launch.
MANUAL_BLOCKED_TRANSPORTS = (validator.AGY_TRANSPORT, validator.GROK_TRANSPORT, validator.FREEHAND_TRANSPORT,
                             validator.GROK_WRITER, validator.AGY_WRITER, validator.RETIRED_CURSOR_TRANSPORT)
MANUAL_NEXT_ACTION = (
    "Use the skill manual procedure; settings are absent at this selected path. "
    "Block every antigravity-cli assignment before writing its packet or invoking agy: its position "
    "witnesses need the CLI agy-dispatch renderer and import-review gate. Grok Build also requires CLI records. "
    "FreeHand (freehand-cli) is blocked as well: its review import and writer completion require an observed "
    "CLI record. "
    "Cursor CLI is retired. Explicitly select an available reviewer in your profile. Other manual reviews stay available.")


def main(argv=None):
    args = parser().parse_args(argv)
    backend = None
    try:
        if args.command == "route" and not args.review_required:
            value = {"route": "solo", "review_required": False, "record": None}
        elif args.command == "writer-plan":
            value = writer_plan(load_profile(args.profile), args)
        elif args.command == "status":
            binary = selected_backend(args.config)
            if binary is None:
                value = {"mode": "manual", "config": str(safe.safe_path(args.config)),
                         "blocked_transports": list(MANUAL_BLOCKED_TRANSPORTS),
                         "next_action": MANUAL_NEXT_ACTION}
            else:
                probe = subprocess.run([str(binary), "--version"], capture_output=True, text=True, timeout=15)
                if probe.returncode or not re.fullmatch(r"agents-collab [0-9]+\.[0-9]+\.[0-9]+(?:[-+][a-zA-Z0-9.-]+)?\s*", probe.stdout):
                    raise ValueError("configured CLI version probe failed; no manual fallback")
                value = {"mode": "cli", "config": str(safe.safe_path(args.config)),
                         "binary": str(binary), "version": probe.stdout.strip(),
                         "next_action": "Read references/backend.md, then use start/context/assignment before dispatch; native transport does not select manual records."}
        else:
            # Invalid flag combinations fail before any record, trace or workflow write.
            if args.command == "route":
                if not all((args.repository, args.project, args.task, args.writer, args.scope)) or len(args.reviewer) != 1:
                    raise ValueError("--review-required needs --repository, --project, --task, --writer, --scope "
                                     "and exactly one --reviewer")
            elif args.command == "observe":
                check_observation(args)
            elif args.command == "command":
                check_command(args)
            backend = Backend(args)
            if args.command in ("start", "route"):
                value = start(backend, args)
                if args.command == "route":
                    value.update(route="review", review_required=True)
            elif args.command == "storage":
                value = storage(args)
            else:
                state = backend.bind(args.record)
                if args.command not in {"show", "check", "packet"} and any(
                    agent["transport"] == validator.RETIRED_CURSOR_TRANSPORT
                    for agent in state.get("profile", {}).get("agents", {}).values()
                ):
                    raise ValueError(validator.CURSOR_RETIREMENT)
                if args.command in {"show", "check"}:
                    value = backend.call("task", args.command)
                elif args.command == "packet":
                    value = safe.strict_json(backend.frozen(args.packet))
                    if args.packet not in {packet["id"] for packet in state["packets"]}:
                        raise ValueError("object is not a registered sealed packet")
                elif args.command == "native-dispatch":
                    value = native_dispatch(backend, args, state)
                elif args.command == "claude-dispatch":
                    value = render_dispatch(backend, args, state, "claude-cli")
                elif args.command == "agy-dispatch":
                    value = render_dispatch(backend, args, state, validator.AGY_TRANSPORT)
                elif args.command == "grok-dispatch":
                    value = render_dispatch(backend, args, state, validator.GROK_TRANSPORT)
                elif args.command == "freehand-dispatch":
                    value = render_dispatch(backend, args, state, validator.FREEHAND_TRANSPORT)
                elif args.command == "grok-prepare":
                    value = grok_prepare(backend, args, state)
                elif args.command == "grok-writer-run":
                    value = run_grok_writer(backend, args, state)
                elif args.command == "grok-writer-acp":
                    value = grok_writer_acp(backend, args, state)
                elif args.command == "grok-check-init":
                    value = grok_check_init(backend, args, state)
                elif args.command == "grok-cleanup":
                    value = grok_cleanup(backend, args, state)
                elif args.command == "check-replacement-output":
                    value = check_replacement_output(backend, args, state)
                else:
                    # Review coverage is checked read-only before any workflow trace or mutation.
                    plan = review_preflight(args, state) if args.command == "context" else None
                    backend.begin(args.command)
                    value = run_bound(backend, args, state, plan)
            if backend.workflow:
                backend.finish()
                value["workflow"] = str(backend.workflow)
        print(json.dumps(value, ensure_ascii=False, indent=2))
        # Imported invalid originals are retained; expose non-success to hosts.
        return 1 if args.command == "import-review" and not value["valid_review"] else 0
    except (ValueError, OSError, KeyError, UnicodeError, subprocess.SubprocessError) as exc:
        error = {"error": str(exc), "fallback": "none"}
        if backend and backend.workflow:
            error["incomplete_workflow"] = str(backend.workflow)
        print(json.dumps(error, ensure_ascii=False), file=sys.stderr)
        return 1


if __name__ == "__main__":
    sys.exit(main())
