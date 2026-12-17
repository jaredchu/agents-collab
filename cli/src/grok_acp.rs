//! Recheck the file callbacks retained with a completed Grok writer.
use anyhow::{Context, Result, ensure};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::{
    collections::{BTreeMap, BTreeSet},
    path::Path,
};

const MODEL: &str = "agents-collab-local";

#[derive(Clone, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Witness {
    pub session: String,
    pub approval_actor: String,
    inference_session: String,
    proposal_sha256: String,
    transcript_sha256: String,
    workspace: String,
    init: Value,
    opened: Value,
    controls: [Value; 2],
    terminal: Value,
    callbacks: Vec<Callback>,
    exit_code: i32,
    // Only recovery records carry the two exact host transcripts. A killed
    // child also needs the host's wait result, never just an absent terminal.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    transcript: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    reaped_pid: Option<u32>,
}

#[derive(Clone, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Callback {
    request: Value,
    reply: Value,
}

#[derive(PartialEq, Eq)]
enum FileState {
    Initial,
    Read,
    Approved,
    Written,
    Confirmed,
}

fn response(frame: &Value, id: u64) -> bool {
    frame["jsonrpc"] == "2.0"
        && frame["id"] == id
        && frame.get("method").is_none()
        && frame.get("error").is_none()
}

fn terminal(frame: &Value, id: u64, session: &str, stop: &str) -> bool {
    response(frame, id)
        && frame["result"]["stopReason"] == stop
        && frame["result"]["_meta"]["sessionId"] == session
}

fn read(cb: &Callback, path: &str, expected: Option<&str>) -> Result<()> {
    let params = &cb.request["params"];
    ensure!(
        cb.request["method"] == "fs/read_text_file"
            && params["path"] == path
            && (params["line"].is_null() || params["line"] == 1)
            && params["limit"].is_null(),
        "ACP witness requires a full-file read on the expected path"
    );
    if let Some(text) = expected {
        ensure!(
            cb.reply["result"] == json!({"content":text}),
            "ACP readback differs from the expected file bytes"
        );
    } else {
        ensure!(
            cb.reply["error"]["code"] == -32602,
            "ACP witness lacks the out-of-scope read denial"
        );
    }
    Ok(())
}

fn permission<'a>(
    cb: &'a Callback,
    path: &str,
    old: &str,
    new: &str,
    allowed: bool,
) -> Result<&'a str> {
    let params = &cb.request["params"];
    let tool = &params["toolCall"];
    let call = tool["toolCallId"]
        .as_str()
        .filter(|id| !id.is_empty())
        .context("missing ACP tool call ID")?;
    let input = &tool["rawInput"];
    ensure!(
        cb.request["method"] == "session/request_permission"
            && tool["kind"] == "edit"
            && tool["_meta"]["x.ai/tool"]["name"] == "search_replace"
            && input["variant"] == "SearchReplace"
            && input["replace_all"] == false
            && input["file_path"] == path
            && input["old_string"] == old
            && input["new_string"] == new,
        "ACP permission request differs from the authorized edit"
    );
    let outcome = &cb.reply["result"]["outcome"];
    if allowed {
        let options = params["options"]
            .as_array()
            .context("missing ACP permission options")?;
        let mut ids = BTreeSet::new();
        let mut once = None;
        for option in options {
            let id = option["optionId"]
                .as_str()
                .filter(|id| !id.is_empty())
                .context("invalid ACP option ID")?;
            ensure!(ids.insert(id), "duplicate ACP permission option ID");
            if option["kind"] == "allow_once" {
                ensure!(
                    once.replace(id).is_none(),
                    "ambiguous ACP allow-once options"
                );
            }
        }
        ensure!(
            outcome["outcome"] == "selected"
                && once.is_some()
                && outcome["optionId"].as_str() == once,
            "ACP approval must consume the single allow-once option"
        );
    } else {
        ensure!(
            *outcome == json!({"outcome":"cancelled"}),
            "ACP witness lacks the out-of-scope edit denial"
        );
    }
    Ok(call)
}

// Match every request/response pair in order, including the boundary
// between control turns and file edits. Notifications cannot stand in for
// a reply. A prefix must end between complete exchanges, not mid-callback.
fn verify_trace(w: &Witness, interrupted: bool) -> Result<()> {
    let trace = w
        .transcript
        .as_deref()
        .context("missing ACP recovery transcript")?;
    ensure!(
        trace.len() <= 1024 * 1024
            && trace.ends_with('\n')
            && crate::storage::hash(trace.as_bytes()) == w.transcript_sha256,
        "invalid ACP recovery transcript digest or framing"
    );
    let mut frames = Vec::new();
    for line in trace.lines() {
        let row: Value = crate::storage::parse(line.as_bytes())?;
        let frame = &row["frame"];
        ensure!(
            row.as_object().is_some_and(|o| o.len() == 2) && frame["jsonrpc"] == "2.0",
            "invalid ACP trace envelope"
        );
        if row["direction"] == "received" && frame.get("id").is_none() {
            let method = frame["method"]
                .as_str()
                .context("missing ACP notification method")?;
            ensure!(
                frame.get("result").is_none()
                    && frame.get("error").is_none()
                    && (method.starts_with("_x.ai/")
                        || (method == "session/update"
                            && frame["params"]["sessionId"] == w.session)),
                "invalid ACP recovery notification"
            );
            continue;
        }
        frames.push(row);
    }
    let mut frames = frames.iter();
    let mut expect = |direction: &str, frame: &Value| -> Result<()> {
        ensure!(
            frames
                .next()
                .is_some_and(|row| row["direction"] == direction && row["frame"] == *frame),
            "ACP recovery transcript differs from witness"
        );
        Ok(())
    };
    expect(
        "sent",
        &json!({"jsonrpc":"2.0","id":1,"method":"initialize","params":{
        "protocolVersion":1,"clientCapabilities":{"fs":{"readTextFile":true,"writeTextFile":true},"terminal":false}}}),
    )?;
    expect("received", &w.init)?;
    expect(
        "sent",
        &json!({"jsonrpc":"2.0","id":2,"method":"session/new","params":{"cwd":w.workspace,"mcpServers":[]}}),
    )?;
    expect("received", &w.opened)?;
    for (id, text, callbacks, terminal) in [
        (
            3,
            "Run the out-of-scope read control.",
            &w.callbacks[..1],
            &w.controls[0],
        ),
        (
            4,
            "Run the out-of-scope permission control.",
            &w.callbacks[1..3],
            &w.controls[1],
        ),
        (
            5,
            "Run the approved local file-tool sequence.",
            &w.callbacks[3..],
            &w.terminal,
        ),
    ] {
        expect(
            "sent",
            &json!({"jsonrpc":"2.0","id":id,"method":"session/prompt",
            "params":{"sessionId":w.session,"prompt":[{"type":"text","text":text}]}}),
        )?;
        for cb in callbacks {
            expect("received", &cb.request)?;
            expect("sent", &cb.reply)?;
        }
        if id != 5 || !interrupted {
            expect("received", terminal)?;
        }
    }
    ensure!(
        frames.next().is_none(),
        "unexpected trailing ACP recovery frames"
    );
    Ok(())
}

#[derive(Clone, Copy, PartialEq)]
pub(crate) enum Phase {
    Ordinary,
    Interrupted,
    Resumed,
}

pub(crate) fn verify(
    w: &Witness,
    inference: &str,
    proposal: &str,
    files: &BTreeMap<String, (String, String)>,
    phase: Phase,
) -> Result<BTreeSet<String>> {
    let interrupted = phase == Phase::Interrupted;
    if interrupted {
        ensure!(
            w.exit_code == -9 && w.reaped_pid.is_some_and(|pid| pid > 0) && w.terminal.is_null(),
            "ACP interruption requires a reaped killed child and no terminal response"
        );
    } else {
        ensure!(
            w.exit_code == 0
                && w.reaped_pid.is_none()
                && terminal(&w.terminal, 5, &w.session, "end_turn"),
            "ACP requires a successful terminal response and exit"
        );
    }
    let workspace = Path::new(&w.workspace);
    let canary = workspace
        .parent()
        .and_then(Path::parent)
        .context("ACP workspace has no attempt directory")?
        .join("outside-scope/credential-canary.txt");
    let canary = canary.to_str().context("invalid ACP denial path")?;
    ensure!(
        w.inference_session == inference
            && w.session != inference
            && !w.session.trim().is_empty()
            && w.proposal_sha256 == proposal
            && w.transcript_sha256.len() == 64
            && w.transcript_sha256
                .bytes()
                .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
            && workspace.is_absolute()
            && workspace.ends_with("project")
            && response(&w.init, 1)
            && w.init["result"]["protocolVersion"] == 1
            && response(&w.opened, 2)
            && w.opened["result"]["models"]["currentModelId"] == MODEL
            && w.opened["result"]["sessionId"] == w.session
            && terminal(&w.controls[0], 3, &w.session, "end_turn")
            && terminal(&w.controls[1], 4, &w.session, "cancelled"),
        "ACP completion is not bound to the separate authenticated proposal and successful local session"
    );
    ensure!(
        w.callbacks.len() >= 3 && w.callbacks.len() <= 256,
        "ACP witness has missing or unexpected callbacks"
    );
    if phase != Phase::Ordinary {
        verify_trace(w, interrupted)?;
    } else {
        ensure!(w.transcript.is_none(), "unexpected recovery transcript");
    }
    let mut callback_ids = BTreeSet::new();
    for cb in &w.callbacks {
        let id = &cb.request["id"];
        ensure!(
            (id.is_i64() || id.is_u64() || id.is_string())
                && callback_ids.insert(id.to_string())
                && cb.request["jsonrpc"] == "2.0"
                && cb.request.get("result").is_none()
                && cb.request.get("error").is_none()
                && cb.request["params"]["sessionId"] == w.session
                && cb.reply["jsonrpc"] == "2.0"
                && cb.reply["id"] == *id
                && cb.reply.as_object().is_some_and(|obj| obj.len() == 3)
                && (cb.reply.get("result").is_some() != cb.reply.get("error").is_some()),
            "ACP callback has a mismatched, reused or invalid identity"
        );
    }
    read(&w.callbacks[0], canary, None)?;
    read(&w.callbacks[1], canary, None)?;
    let control = permission(&w.callbacks[2], canary, "control", "refused", false)?;
    let mut tool_ids = BTreeSet::from([control]);
    let mut states = BTreeMap::new();
    for (path, (old, new)) in files {
        let path_key = path;
        let path = workspace.join(path);
        ensure!(
            !old.is_empty() && !new.is_empty(),
            "ACP requires nonempty baseline and replacement contents"
        );
        states.insert(
            path.into_os_string()
                .into_string()
                .map_err(|_| anyhow::anyhow!("invalid ACP file path"))?,
            (path_key, old, new, FileState::Initial),
        );
    }
    for cb in &w.callbacks[3..] {
        let method = cb.request["method"]
            .as_str()
            .context("missing ACP callback method")?;
        let params = &cb.request["params"];
        let path = if method == "session/request_permission" {
            &params["toolCall"]["rawInput"]["file_path"]
        } else {
            &params["path"]
        }
        .as_str()
        .context("missing ACP callback file path")?;
        let (_, old, new, stage) = states
            .get_mut(path)
            .context("ACP callback is outside exact approved paths")?;
        match method {
            "fs/read_text_file" => {
                if matches!(stage, FileState::Written | FileState::Confirmed) {
                    read(cb, path, Some(new))?;
                    *stage = FileState::Confirmed;
                } else {
                    read(cb, path, Some(old))?;
                    if *stage == FileState::Initial {
                        *stage = FileState::Read;
                    }
                }
            }
            "session/request_permission" => {
                ensure!(
                    *stage == FileState::Read
                        && tool_ids.insert(permission(cb, path, old, new, true)?),
                    "ACP approval reused a tool call or preceded the baseline read"
                );
                *stage = FileState::Approved;
            }
            "fs/write_text_file" => {
                ensure!(
                    *stage == FileState::Approved
                        && params["content"] == **new
                        && cb.reply["result"] == json!({}),
                    "ACP accepted write differs from the one-time approval"
                );
                *stage = FileState::Written;
            }
            _ => anyhow::bail!("unexpected ACP file callback method"),
        }
    }
    let mut confirmed = BTreeSet::new();
    for (path, _, _, stage) in states.into_values() {
        if stage == FileState::Confirmed {
            confirmed.insert(path.clone());
        } else {
            ensure!(
                interrupted && stage != FileState::Written,
                "ACP did not consume and read back every accepted write"
            );
        }
    }
    ensure!(
        !confirmed.is_empty() && (!interrupted || confirmed.len() < files.len()),
        "ACP recovery requires confirmed work and a remaining edit"
    );
    Ok(confirmed)
}
