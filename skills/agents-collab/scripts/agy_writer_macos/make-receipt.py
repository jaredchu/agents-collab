"""Assemble the private backend witness for a supervised Agy writer run."""

import argparse
import hashlib
import json
import os
from pathlib import Path
import sys


def digest(data):
    return hashlib.sha256(data).hexdigest()


def assemble(binding_path, approval_path, result):
    binding_bytes = binding_path.read_bytes()
    binding = json.loads(binding_bytes)
    approval = json.loads(approval_path.read_bytes())
    child = json.loads((result / "child.json").read_bytes())
    tool_log = (result / "tool.stdout").read_text()
    if binding["version"] in (3, 4):
        first, second = binding["files"]
        files = []
        hashes = []
        for index, file in enumerate((first, second), 1):
            after = (result / f"after-{index}.txt").read_bytes()
            if (result / f"fixture-result-{index}.txt").read_bytes() != after:
                raise ValueError("Separate sandbox test checked different file bytes")
            files.append({"path": file["path"], "content": after.decode("utf-8")})
            hashes.append(digest(after) + "\n")
        after_sha = digest("".join(hashes).encode("ascii"))
        edit = {"batch": {"files": files, "tool_log": tool_log}}
        if "path" in approval or "before_sha256" in approval:
            raise ValueError("Two-file approval must cover the bound pair")
    elif binding["version"] in (2, 5):
        after = (result / "after.txt").read_bytes()
        after_sha = digest(after)
        if approval["path"] != binding["path"] or (result / "fixture-result.txt").read_bytes() != after:
            raise ValueError("Approval and checked file must agree with the binding")
        edit = {"edit": {"path": binding["path"], "content": after.decode("utf-8"), "tool_log": tool_log}}
        if binding["version"] == 5:
            retained = (result / "preserved.txt").read_bytes()
            if digest(retained) != binding["preserved_sha256"] or after_sha != binding["remaining_after_sha256"]:
                raise ValueError("Continuation differs from the preserved and approved file bytes")
            edit = {"batch": {"tool_log": tool_log, "files": [
                {"path": binding["preserved_path"], "content": retained.decode("utf-8")},
                {"path": binding["path"], "content": after.decode("utf-8")},
            ]}}
    else:
        raise ValueError("Unsupported writer launch version")
    if approval["binding_sha256"] != digest(binding_bytes) or approval["after_sha256"] != after_sha:
        raise ValueError("Launch, owner approval, written file and tested bytes must agree")
    if binding["checks"] != ["sandbox-boundary"]:
        raise ValueError("This supervisor runs the sandbox-boundary check")
    test_exit = int((result / "test-exit.txt").read_text())
    if test_exit != 0 or child.get("stdout_eof") is not True:
        raise ValueError("Acceptance and complete ACP exit evidence are required")
    preflight = (result / "host-preflight.txt").read_text().splitlines()
    settings = json.loads((result / "settings.json").read_bytes())
    canaries = [digest((result / f"canary-{phase}.txt").read_bytes()) for phase in ("before", "after")]
    return {
        "schema_version": 1, "assignment": binding["assignment"], "state": "completed",
        "invocation": approval["session"], "process_start": str(child["pid"]),
        "interface_model": binding["model"], "interface_effort": binding["effort"],
        "observed_model": None, "observed_effort": None,
        "boundary_observations": "Guest MCP file tool and separate acceptance process denied credential canaries and helper execution.",
        "exit_code": child["exit_code"], "reason": "Host imported the supervised Agy writer completion",
        "reconciled": False, "absence_established": False,
        "agy_writer": {
            "binding_sha256": digest(binding_bytes),
            "authenticated": "ACCOUNT_SESSION=verified" in preflight,
            "credit_fallback": settings.get("useG1Credits") is not False or "CREDIT_FALLBACK=false" not in preflight,
            "acp_jsonl": (result / "acp.jsonl").read_bytes().decode("utf-8"),
            "approval": approval,
            **edit,
            "child": child,
            "checks": {"sandbox-boundary": {
                "after_sha256": after_sha, "exit_code": test_exit, "output": (result / "check.txt").read_text(),
                "denials": {probe: (result / f"{probe}-denial.txt").read_text()
                            for probe in ("read", "write", "helper")},
                "canary_sha256": canaries,
            }},
        },
    }


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--binding", type=Path, required=True)
    parser.add_argument("--approval", type=Path, required=True)
    parser.add_argument("--result", type=Path, required=True)
    parser.add_argument("--output", type=Path, required=True)
    args = parser.parse_args()
    try:
        receipt = assemble(args.binding, args.approval, args.result)
        fd = os.open(args.output, os.O_WRONLY | os.O_CREAT | os.O_EXCL, 0o600)
        with os.fdopen(fd, "w", encoding="utf-8") as output:
            json.dump(receipt, output, ensure_ascii=True)
            output.write("\n")
    except (OSError, ValueError, KeyError, TypeError) as error:
        print(f"Agy writer receipt refused: {error}", file=sys.stderr)
        return 1
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
