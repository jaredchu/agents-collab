"""Check synthetic Antigravity writer stdout offline. This launches no client."""

import argparse
import hashlib
import json
from pathlib import Path
import re
import sys

MAX_STREAM_BYTES = 16 * 1024 * 1024
EDIT_TOOLS = frozenset({"write_to_file", "replace_file_content"})
ALLOWED_TOOLS = EDIT_TOOLS | {"view_file"}
EVENT_TYPES = {"init", "step_update", "result"}
CONVERSATION = re.compile(r"[0-9a-f]{8}(?:-[0-9a-f]{4}){3}-[0-9a-f]{12}")
SHA256 = re.compile(r"[0-9a-f]{64}")


def unique_keys(pairs):
    result = {}
    for key, value in pairs:
        if key in result:
            raise ValueError("Duplicate JSON key in event")
        result[key] = value
    return result


def invalid_constant(_value):
    raise ValueError("Non-JSON number in event")


def events(raw, model):
    if len(raw) > MAX_STREAM_BYTES:
        raise ValueError("Stream exceeds the offline size limit")
    if not raw.endswith(b"\n"):
        raise ValueError("Stream must end with a complete JSON line")
    for line in raw[:-1].split(b"\n"):
        try:
            event = json.loads(
                line.decode("utf-8"), object_pairs_hook=unique_keys, parse_constant=invalid_constant,
            )
        except (ValueError, RecursionError):
            raise ValueError("Invalid UTF-8 JSON event") from None
        if not isinstance(event, dict):
            raise ValueError("Event must be a JSON object")
        kind = event.get("event")
        if (not isinstance(kind, str) or kind not in EVENT_TYPES
                or EVENT_TYPES.intersection(event) != {kind}):
            raise ValueError("Unexpected event envelope")
        payload = event[kind]
        if not isinstance(payload, dict):
            raise ValueError("Event payload must be a JSON object")
        for part in (event, payload):
            if part.get("model", model) != model or "subagent_info" in part:
                raise ValueError("Conflicting model or delegated event")
        yield event


def check_stream(raw, *, invocation, model, exit_code, assignment, packet, artifact,
                 expected_stream_sha256=None):
    """Bind a completed synthetic transcript to independently supplied host values."""
    if exit_code != 0 or type(exit_code) is not int:
        raise ValueError("An observed exit code of zero is required")
    if not CONVERSATION.fullmatch(invocation) or not model.strip() or model != model.strip():
        raise ValueError("An exact host conversation and model are required")
    if (not assignment or any(char.isspace() for char in assignment)
            or not SHA256.fullmatch(packet) or not SHA256.fullmatch(artifact)):
        raise ValueError("Invalid frozen writer identity")
    if expected_stream_sha256 is not None and (
        not isinstance(expected_stream_sha256, str) or not SHA256.fullmatch(expected_stream_sha256)
    ):
        raise ValueError("Expected stream SHA-256 must be 64 lowercase hexadecimal characters")

    stream = events(raw, model)
    first = next(stream)
    init = first.get("init")
    if (first.get("event") != "init" or first.get("conversation_id") != invocation
            or init.get("conversation_id", invocation) != invocation
            or init.get("model") != model
            or init.get("permission_mode") != "strict"):
        raise ValueError("Matching strict initialization is required")

    saw_input = False
    pending = {}
    completed = {}
    for event in stream:
        if event.get("conversation_id", invocation) != invocation:
            raise ValueError("Conflicting conversation")
        if event.get("event") == "result":
            result = event.get("result")
            break
        if event.get("event") != "step_update":
            raise ValueError("Unexpected event")
        step = event.get("step_update")
        if step.get("conversation_id") != invocation:
            raise ValueError("Unbound step")
        kind = step.get("step_type")
        if not saw_input:
            if kind != "user_input" or "tool_name" in step or "tool_info" in step:
                raise ValueError("Expected one initial user input step")
            saw_input = True
        elif kind == "agent_response":
            if "tool_name" in step or "tool_info" in step:
                raise ValueError("Unexpected tool metadata on response")
        elif kind == "tool":
            index, name, state = (step.get(key) for key in ("step_index", "tool_name", "state"))
            if (type(index) is not int or index < 0 or not isinstance(name, str)
                    or name not in ALLOWED_TOOLS or index in completed):
                raise ValueError("Unexpected tool or step index")
            if pending.get(index, name) != name:
                raise ValueError("Tool identity changed during a step")
            info = step.get("tool_info")
            if "tool_info" in step and (not isinstance(info, dict) or info.get("name") != name
                                        or info.get("error") is not None):
                raise ValueError("Conflicting or failed tool details")
            if state == "ACTIVE":
                pending[index] = name
            else:
                if (state != "DONE" or not isinstance(info, dict)
                        or not isinstance(info.get("parameters"), dict)
                        or not isinstance(info.get("output"), str)):
                    raise ValueError("Completed tool requires parameters and text output")
                pending.pop(index, None)
                completed[index] = name
        else:
            raise ValueError("Unexpected step category")
    else:
        raise ValueError("Missing terminal result")

    if next(stream, None) is not None:
        raise ValueError("Unexpected event after the terminal result")
    if (not saw_input or result.get("conversation_id") != invocation
            or result.get("status") != "SUCCESS" or type(result.get("num_turns")) is not int
            or result["num_turns"] != 1 or result.get("error") not in (None, "")):
        raise ValueError("Expected a successful single-turn result")
    if pending or EDIT_TOOLS.isdisjoint(completed.values()):
        raise ValueError("A complete edit and no pending tools are required")
    prefix = f"Assignment: {assignment}\nPacket-SHA256: {packet}\nArtifact-SHA256: {artifact}\n"
    report = result.get("response")
    if not isinstance(report, str) or not report.startswith(prefix) or not report[len(prefix):].strip():
        raise ValueError("Terminal report lacks the exact writer identity and body")
    try:
        report_bytes = report.encode("utf-8")
    except UnicodeError:
        raise ValueError("Terminal report is not valid UTF-8 text") from None
    digest = hashlib.sha256(raw).hexdigest()
    if expected_stream_sha256 is not None and digest != expected_stream_sha256:
        raise ValueError("Stream does not match the retained SHA-256")
    return {
        "status": "offline_stream_verified",
        "stream_sha256": digest,
        "report_sha256": hashlib.sha256(report_bytes).hexdigest(),
        "completed_tools": len(completed),
    }


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("stream", help="Captured stdout file or - for stdin")
    for field in ("invocation", "model", "assignment", "packet", "artifact"):
        parser.add_argument("--" + field, required=True)
    parser.add_argument("--exit-code", type=int, required=True)
    parser.add_argument("--expected-stream-sha256",
                        help="Replay against the original stream_sha256 from a trusted host receipt")
    args = vars(parser.parse_args())
    path = args.pop("stream")
    try:
        if path == "-":
            raw = sys.stdin.buffer.read(MAX_STREAM_BYTES + 1)
        else:
            with Path(path).open("rb") as stream:
                raw = stream.read(MAX_STREAM_BYTES + 1)
        result = check_stream(raw, **args)
    except OSError:
        print("Could not read the captured stream", file=sys.stderr)
        return 1
    except ValueError as error:
        print(str(error), file=sys.stderr)
        return 1
    print(json.dumps(result))
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
