//! Verification for the experimental packet-only FreeHand CLI reviewer.
//!
//! The host launches one fresh headless `freehand --json -p -` process with
//! its existing authentication and retains stdout. This module only checks
//! host-supplied bytes: it launches nothing, manages no sandbox and reads no
//! credentials. A passing check is not filesystem isolation or provider
//! attestation.
use crate::{Assignment, profile, storage::*};
use anyhow::{Context, Result, ensure};
use serde::Deserialize;
use serde_json::{Value, json};
use std::{
    fs,
    os::unix::fs::PermissionsExt,
    path::{Component, Path, PathBuf},
};

/// Record format that fences FreeHand tasks from engines without this check.
pub const RECORD_FORMAT: u64 = 8;
pub const SUPPORTED_VERSION: &str = "0.1.5";
pub const MODE: &str = "freehand-terminal-v1";
const EVIDENCE_LIMIT: u64 = 8 * 1024 * 1024;
const EVENT_LIMIT: usize = 100_000;
const EVIDENCE_SCOPE: &str = "Offline check of host-supplied FreeHand 0.1.5 stdout events, the \
    terminal result bytes and the host-recorded exit code. It shows one fresh, unresumed session \
    reporting this exact model and zero tool calls. It is not filesystem isolation, sandboxing, \
    provider attestation, runtime effort evidence or authenticated delivery.";

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Import {
    pub result: PathBuf,
    pub events: PathBuf,
}

pub fn selected(assignment: &Assignment) -> bool {
    assignment.requested.transport == profile::FREEHAND_TRANSPORT
}

/// Bounded read of a regular file inside this task's private `host/` folder.
pub fn private_read(root: &Path, path: &Path) -> Result<Vec<u8>> {
    let host = root
        .parent()
        .context("record has no task directory")?
        .join("host");
    let relative_path = path
        .strip_prefix(&host)
        .context("FreeHand review evidence must be in task host/")?;
    relative(
        relative_path
            .to_str()
            .context("FreeHand review evidence path must be UTF-8")?,
    )?;
    no_links(path)?;
    ensure!(
        fs::symlink_metadata(&host)?.permissions().mode() & 0o077 == 0,
        "task host/ must have private permissions (0700)"
    );
    read(path, EVIDENCE_LIMIT)
}

/// FreeHand session IDs look like `20261209-181502-e6afda`.
fn session_id(id: &str) -> bool {
    let b = id.as_bytes();
    (22..=48).contains(&b.len())
        && b[..8].iter().all(u8::is_ascii_digit)
        && b[8] == b'-'
        && b[9..15].iter().all(u8::is_ascii_digit)
        && b[15] == b'-'
        && b[16..]
            .iter()
            .all(|c| c.is_ascii_digit() || (b'a'..=b'f').contains(c))
}

fn session_path(path: &str, id: &str) -> bool {
    path.starts_with('/')
        && !path.chars().any(char::is_control)
        && Path::new(path)
            .components()
            .skip(1)
            .all(|part| matches!(part, Component::Normal(_)))
        && Path::new(path).file_name().is_some_and(|name| name == id)
}

/// Any observed tool activity: a tool-typed event, a top-level tool field or
/// nonzero tool usage.
fn tool_activity(event: &Value) -> bool {
    let tool = |text: &str| text.to_ascii_lowercase().contains("tool");
    event["type"].as_str().is_some_and(tool)
        || event
            .as_object()
            .is_some_and(|fields| fields.keys().any(|key| tool(key)))
        || event
            .get("usage")
            .and_then(|usage| usage.get("tool_calls"))
            .is_some_and(|calls| calls.as_u64() != Some(0))
}

pub struct Terminal {
    pub id: String,
    pub path: String,
    pub summary: String,
    pub events: usize,
}

/// Validate a complete FreeHand 0.1.5 NDJSON stream. Errors never quote
/// event contents.
pub fn check_stream(raw: &[u8], model: &str) -> Result<Terminal> {
    let text = std::str::from_utf8(raw).context("FreeHand stream is not UTF-8")?;
    let body = text.strip_suffix('\n').unwrap_or(text);
    ensure!(!body.is_empty(), "FreeHand stream is empty");
    let mut events = Vec::new();
    for line in body.split('\n') {
        ensure!(
            events.len() < EVENT_LIMIT,
            "FreeHand stream exceeds the event limit"
        );
        ensure!(
            !line.trim().is_empty() && !line.ends_with('\r'),
            "FreeHand stream contains a blank or CRLF line"
        );
        let event: Value =
            parse(line.as_bytes()).context("FreeHand stream contains a malformed event")?;
        ensure!(
            event["type"].is_string(),
            "FreeHand stream event lacks a type"
        );
        events.push(event);
    }
    ensure!(
        events.len() >= 2,
        "FreeHand stream requires a session event and a result event"
    );
    let first = &events[0];
    let id = first["id"]
        .as_str()
        .filter(|id| session_id(id))
        .context("FreeHand session event lacks a session ID")?;
    let path = first["path"]
        .as_str()
        .filter(|path| session_path(path, id))
        .context("FreeHand session event lacks its session path")?;
    ensure!(
        first["type"] == "session"
            && first["schema"].as_u64() == Some(1)
            && first["version"] == SUPPORTED_VERSION
            && first["resumed"] == false,
        "FreeHand stream must open with one fresh, unresumed FreeHand 0.1.5 session"
    );
    let last = &events[events.len() - 1];
    for event in &events[1..events.len() - 1] {
        ensure!(
            !matches!(event["type"].as_str(), Some("session" | "result")),
            "FreeHand stream contains another session or result"
        );
        ensure!(
            !tool_activity(event),
            "FreeHand stream contains tool activity"
        );
        ensure!(
            event.get("session").is_none_or(|session| session == path),
            "FreeHand stream contains a conflicting session"
        );
    }
    ensure!(
        last["type"] == "result" && last["status"] == "done",
        "FreeHand stream lacks one completed terminal result"
    );
    ensure!(
        last["session"] == path,
        "FreeHand result does not match the initial session"
    );
    ensure!(
        last["model"] == model,
        "FreeHand result does not report the exact requested model"
    );
    ensure!(
        last["usage"]["tool_calls"].as_u64() == Some(0),
        "FreeHand result reports tool calls or lacks tool usage"
    );
    let summary = last["summary"]
        .as_str()
        .filter(|summary| !summary.trim().is_empty())
        .context("FreeHand result lacks a summary")?;
    Ok(Terminal {
        id: id.to_owned(),
        path: path.to_owned(),
        summary: summary.to_owned(),
        events: events.len(),
    })
}

/// Bind one completed FreeHand reviewer to its exact terminal result.
pub fn verify(
    paths: &Import,
    assignment: &Assignment,
    terminal: &[u8],
    events: &[u8],
) -> Result<Value> {
    ensure!(
        selected(assignment) && assignment.spec.role == "reviewer",
        "review import-freehand requires a FreeHand reviewer assignment"
    );
    ensure!(
        paths.result == Path::new(&assignment.spec.output_destination),
        "FreeHand import requires the registered output destination"
    );
    let receipt = &assignment
        .observations
        .last()
        .context("FreeHand completion receipt missing")?
        .receipt;
    ensure!(
        assignment.state == "completed"
            && receipt.state == "completed"
            && receipt.exit_code == Some(0),
        "completed FreeHand reviewer with observed exit code 0 required"
    );
    let invocation = receipt
        .invocation
        .as_deref()
        .context("FreeHand completion lacks its session ID")?;
    let stream = check_stream(events, &assignment.requested.model)?;
    ensure!(
        stream.id == invocation,
        "FreeHand session does not match the recorded invocation"
    );
    ensure!(
        stream.summary.as_bytes() == terminal,
        "FreeHand imported bytes do not match the terminal result summary"
    );
    Ok(json!({
        "mode": MODE,
        "assignment": assignment.spec.id,
        "invocation": invocation,
        "session_path": stream.path,
        "freehand_version": SUPPORTED_VERSION,
        "model": assignment.requested.model,
        "interface_effort": receipt.interface_effort,
        "exit_code": 0,
        "tool_calls": 0,
        "event_count": stream.events,
        "events_sha256": hash(events),
        "review_sha256": hash(terminal),
        "evidence_limit": EVIDENCE_SCOPE
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    const ID: &str = "20261209-181502-e6afda";
    const MODEL: &str = "synthetic-model-1";

    fn session() -> Value {
        json!({"type":"session","schema":1,"id":ID,"path":format!("/state/sessions/{ID}"),
               "version":"0.1.5","resumed":false})
    }

    fn result() -> Value {
        json!({"type":"result","status":"done","summary":"{\"verdict\":\"pass\"}",
               "session":format!("/state/sessions/{ID}"),"model":MODEL,
               "usage":{"tool_calls":0,"input_tokens":10}})
    }

    fn stream(events: &[Value]) -> Vec<u8> {
        let mut out = Vec::new();
        for event in events {
            out.extend(serde_json::to_vec(event).unwrap());
            out.push(b'\n');
        }
        out
    }

    fn rejected(events: &[Value], needle: &str) {
        let error = check_stream(&stream(events), MODEL)
            .err()
            .unwrap()
            .to_string();
        assert!(error.contains(needle), "{error}");
    }

    #[test]
    fn accepts_one_fresh_tool_free_session() {
        let text = json!({"type":"text","text":"working"});
        let terminal = check_stream(&stream(&[session(), text, result()]), MODEL).unwrap();
        assert_eq!(terminal.id, ID);
        assert_eq!(terminal.summary, "{\"verdict\":\"pass\"}");
        assert_eq!(terminal.events, 3);
        let mut raw = stream(&[session(), result()]);
        raw.pop();
        assert!(check_stream(&raw, MODEL).is_ok());
    }

    #[test]
    fn rejects_wrong_session_model_and_resumed_streams() {
        let mut other = result();
        other["session"] = json!("/state/sessions/20261209-181502-aaaaaa");
        rejected(&[session(), other], "initial session");
        let mut model = result();
        model["model"] = json!("synthetic-model-2");
        rejected(&[session(), model], "exact requested model");
        let mut resumed = session();
        resumed["resumed"] = json!(true);
        rejected(&[resumed, result()], "fresh, unresumed");
        let mut version = session();
        version["version"] = json!("0.1.6");
        rejected(&[version, result()], "fresh, unresumed");
        let mut path = session();
        path["path"] = json!("/state/sessions/other");
        rejected(&[path, result()], "session path");
        rejected(&[session(), session(), result()], "another session");
        rejected(
            &[session(), result(), result()],
            "another session or result",
        );
    }

    #[test]
    fn rejects_tool_activity_and_malformed_streams() {
        rejected(
            &[
                session(),
                json!({"type":"tool_call","name":"read"}),
                result(),
            ],
            "tool activity",
        );
        rejected(
            &[session(), json!({"type":"text","tool":"read"}), result()],
            "tool activity",
        );
        let mut busy = result();
        busy["usage"]["tool_calls"] = json!(1);
        rejected(&[session(), busy], "tool calls");
        let mut missing = result();
        missing["usage"] = json!({});
        rejected(&[session(), missing], "tool calls");
        let mut failed = result();
        failed["status"] = json!("error");
        rejected(&[session(), failed], "completed terminal result");
        let mut empty = result();
        empty["summary"] = json!(" ");
        rejected(&[session(), empty], "summary");
        rejected(&[session()], "session event and a result event");
        let mut raw = stream(&[session(), result()]);
        raw.splice(0..0, b"\n".iter().copied());
        assert!(check_stream(&raw, MODEL).is_err());
        assert!(check_stream(b"{\"type\":\"session\"\n", MODEL).is_err());
        assert!(check_stream(b"\xff\n", MODEL).is_err());
        let duplicate = b"{\"type\":\"session\",\"type\":\"session\"}\n";
        assert!(check_stream(duplicate, MODEL).is_err());
    }
}
