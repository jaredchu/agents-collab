"""Recover buffered edits from an interrupted evaluation's retained ACP receipts."""

import argparse
import json
from pathlib import Path

from acp_callbacks import ScopedFileCallbacks
from writer_record import digest, encode, frames, require


EVIDENCE = (
    "baseline.json", "events.ndjson", "requests.ndjson", "exit.json",
    "grok.sb", "launch.json", "stderr.log", "version.log",
)
FILE_METHODS = {"session/request_permission", "fs/read_text_file", "fs/write_text_file"}


def complete_frames(data):
    complete, _, trailing = data.rpartition(b"\n")
    return frames(complete), len(trailing)


def recovery(raw):
    exit_receipt = json.loads(raw["exit.json"])
    require(exit_receipt["status"] == "interrupted" and exit_receipt["reaped"] is True
            and type(exit_receipt["returncode"]) is int and exit_receipt["returncode"] < 0,
            "Recovery requires a reaped, interrupted writer")
    sent, sent_tail = complete_frames(raw["requests.ndjson"])
    received, received_tail = complete_frames(raw["events.ndjson"])
    commands = [frame for frame in sent if "method" in frame]
    require([frame["method"] for frame in commands] == ["initialize", "session/new", "session/prompt"]
            and sent[:3] == commands, "Expected one interrupted ACP prompt")
    host_ids = [command.get("id") for command in commands]
    require(all(type(item) in (str, int) for item in host_ids) and len(set(host_ids)) == len(host_ids),
            "Invalid or repeated ACP host request IDs")
    results = [frame for frame in received if "method" not in frame and "id" in frame]
    require([(type(frame["id"]), frame["id"]) for frame in results]
            == [(type(item), item) for item in host_ids[:2]], "ACP setup incomplete or prompt already terminal")
    session = results[1]["result"]["sessionId"]
    require(commands[0]["params"]["protocolVersion"] == results[0]["result"]["protocolVersion"] == 1
            and session == commands[2]["params"]["sessionId"] == exit_receipt["session"],
            "Interrupted ACP session differs")

    calls = [frame for frame in received if "method" in frame and "id" in frame]
    setup_end = received.index(results[1])
    require(all("method" not in frame or "id" not in frame for frame in received[:setup_end]),
            "ACP callback appeared before session setup")
    require(all(frame["method"] in FILE_METHODS and frame["params"]["sessionId"] == session for frame in calls),
            "Unexpected ACP method or callback session")
    replies = sent[3:]
    call_ids = [frame["id"] for frame in calls]
    reply_ids = [frame.get("id") for frame in replies]
    require(all(type(item) in (str, int) for item in call_ids + reply_ids)
            and len(set(call_ids)) == len(call_ids) and reply_ids == call_ids[:len(replies)],
            "Invalid or unmatched ACP callback replies")

    baseline = json.loads(raw["baseline.json"])
    require(isinstance(baseline, dict) and baseline, "Missing interrupted baseline")
    callbacks = ScopedFileCallbacks(session, baseline)
    pending = {}
    writes = []
    for call, reply in zip(calls, replies):
        method = call["method"]
        params = call["params"]
        try:
            outcome = callbacks.handle(method, params)
        except (PermissionError, TypeError, ValueError):
            if method == "session/request_permission":
                require(set(reply) == {"jsonrpc", "id", "result"}
                        and reply["result"] == {"outcome": {"outcome": "cancelled"}}, "ACP permission refusal differs")
            else:
                require(set(reply) == {"jsonrpc", "id", "error"} and reply["error"]["code"] == -32602,
                        "ACP file refusal differs")
            continue
        require(set(reply) == {"jsonrpc", "id", "result"} and reply["result"] == outcome,
                "ACP callback response differs from replay")
        if method == "session/request_permission":
            pending[params["toolCall"]["rawInput"]["file_path"]] = call["id"]
        elif method == "fs/write_text_file":
            path = params["path"]
            writes.append({"id": call["id"], "approval_id": pending.pop(path), "path": path,
                           "content_sha256": digest(params["content"].encode())})
    buffers = callbacks.close()
    record = {
        "schema": "agents-collab/grok-writer-recovery-evaluation/v1",
        "status": "interrupted",
        "interrupted_session": session,
        "prompt_id": host_ids[-1],
        "exit": exit_receipt["returncode"],
        "acknowledged_writes": writes,
        "revoked_unused_approvals": list(pending.values()),
        "unacknowledged_callbacks": len(calls) - len(replies),
        "unparsed_trailing_bytes": {"events.ndjson": received_tail, "requests.ndjson": sent_tail},
        "tests": "not_run",
        "receipt_sha256": {name: digest(data) for name, data in raw.items()},
        "buffer_sha256": {name: digest(text.encode()) for name, text in buffers.items()},
    }
    return record, buffers


def load_receipts(folder):
    return {name: (folder / name).read_bytes() for name in EVIDENCE}


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    commands = parser.add_subparsers(dest="command", required=True)
    capture = commands.add_parser("recover")
    capture.add_argument("receipts", type=Path)
    capture.add_argument("output", type=Path)
    verify = commands.add_parser("verify")
    verify.add_argument("output", type=Path)
    verify.add_argument("--record-sha256", required=True)
    args = parser.parse_args()
    try:
        if args.command == "recover":
            raw = load_receipts(args.receipts)
            record, buffers = recovery(raw)
            sealed = encode(record)
            args.output.mkdir(mode=0o700)
            evidence = args.output / "evidence"
            evidence.mkdir()
            for name, data in raw.items():
                (evidence / name).write_bytes(data)
            (args.output / "buffers.json").write_bytes(encode(buffers))
            (args.output / "record.json").write_bytes(sealed)
        else:
            sealed = (args.output / "record.json").read_bytes()
            require(digest(sealed) == args.record_sha256, "Interrupted record fingerprint differs")
            record, buffers = recovery(load_receipts(args.output / "evidence"))
            require(sealed == encode(record) and (args.output / "buffers.json").read_bytes() == encode(buffers),
                    "Recovery evidence or buffers differ")
    except (KeyError, OSError, TypeError, ValueError) as error:
        parser.exit(1, f"Writer recovery refused: {error}\n")
    print(digest(sealed))


if __name__ == "__main__":
    main()
