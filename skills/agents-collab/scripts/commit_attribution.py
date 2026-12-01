#!/usr/bin/env python3
"""Print missing AI credit trailers for a draft commit message read on stdin."""

import argparse
import re
import subprocess
import sys


SETTING = "agents-collab.attribution"
CO_AUTHORED = "co-authored-by"
REVIEWED = "reviewed-by"
ASSISTED = "assisted-by"
CREDIT_KEYS = {CO_AUTHORED, REVIEWED, ASSISTED}
IDENTITIES = {
    "Codex": ("noreply@openai.com", "267193182+codex@users.noreply.github.com"),
    "Claude": ("noreply@anthropic.com", "81847+claude@users.noreply.github.com"),
    "Gemini": ("200291788+gemini-code-assist@users.noreply.github.com",),
    "Grok": ("261865991+grok-by-xai[bot]@users.noreply.github.com",),
}
CANONICAL_NAMES = {name.casefold(): name for name in IDENTITIES}
EMAIL_OWNERS = {
    email: name.casefold()
    for name, addresses in IDENTITIES.items()
    for email in addresses
}
DISPLAY_NAME = re.compile(r"[\w][\w .+&()/'-]{0,79}")
TRAILER_IDENTITY = re.compile(r"(.*?)\s*<([^<>]+)>")


def contributor(value):
    if value != value.strip() or not DISPLAY_NAME.fullmatch(value):
        raise argparse.ArgumentTypeError("expected a single contributor display name")
    return CANONICAL_NAMES.get(value.casefold(), value)


def run_git(args, draft=None):
    return subprocess.run(
        ["git", *args], input=draft, stdout=subprocess.PIPE, stderr=subprocess.PIPE,
        check=False,
    )


def attribution_enabled():
    result = run_git(["config", "--type=bool", "--get", SETTING])
    if result.returncode == 1 and not result.stdout and not result.stderr:
        return False
    if result.returncode or result.stdout.strip() not in (b"true", b"false"):
        raise ValueError(f"could not read a boolean Git setting for {SETTING}")
    return result.stdout.strip() == b"true"


def existing_credit(draft):
    result = run_git(
        ["-c", "trailer.separators=:", "interpret-trailers", "--parse", "--no-divider"],
        draft,
    )
    if result.returncode:
        raise ValueError("Git could not parse the draft message trailers")
    owners = {}
    for line in result.stdout.decode("utf-8", errors="surrogateescape").splitlines():
        key, _, value = line.partition(":")
        key = key.casefold()
        if key not in CREDIT_KEYS:
            continue
        value = value.strip()
        if match := TRAILER_IDENTITY.fullmatch(value):
            owner = EMAIL_OWNERS.get(match[2].strip().casefold())
            if owner is None:
                continue
            if key == CO_AUTHORED and not match[1].strip():
                key = None
        else:
            owner = value.casefold()
            if key == CO_AUTHORED:
                key = None
        owners.setdefault(owner, set()).add(key)
    return owners


def plan_trailers(draft, authored, reviewed):
    existing = existing_credit(draft)
    seen = set()
    additions = []
    conflicts = []
    for names, is_review in ((authored, False), (reviewed, True)):
        for name in names:
            owner = name.casefold()
            if owner in seen:
                continue
            seen.add(owner)
            if is_review:
                key, trailer = REVIEWED, f"Reviewed-by: {name}"
            elif name in IDENTITIES:
                key, trailer = CO_AUTHORED, f"Co-authored-by: {name} <{IDENTITIES[name][0]}>"
            else:
                key, trailer = ASSISTED, f"Assisted-by: {name}"
            roles = existing.get(owner)
            if roles is None:
                additions.append(trailer)
            elif key not in roles and CO_AUTHORED not in roles and not (is_review and ASSISTED in roles):
                conflicts.append(trailer)
    return additions, conflicts


def main(argv=None):
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--authored-by", action="append", type=contributor, default=[])
    parser.add_argument("--reviewed-by", action="append", type=contributor, default=[])
    args = parser.parse_args(argv)
    try:
        if not (args.authored_by or args.reviewed_by) or not attribution_enabled():
            return 0
        draft = sys.stdin.buffer.read()
        trailers, conflicts = plan_trailers(draft, args.authored_by, args.reviewed_by)
    except (OSError, ValueError) as exc:
        print(f"commit attribution: {exc}", file=sys.stderr)
        return 1
    if conflicts:
        print("commit attribution: reconcile existing credit in the draft with these trailers:", file=sys.stderr)
        for trailer in conflicts:
            print(trailer, file=sys.stderr)
        return 3
    for trailer in trailers:
        print(trailer)
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
