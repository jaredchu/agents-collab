//! Offline `review agy-single-turn` checks on synthetic agy 1.5.25-shaped streams.
use serde_json::{Value, json};
use std::{
    fs,
    path::{Path, PathBuf},
    process::{Command, Output},
};
use tempfile::TempDir;

const SESSION: &str = "0b7c6a52-3f1d-4e8a-9c2b-5d4e3f2a1b0c";
const OTHER: &str = "9f8e7d6c-5b4a-4321-8fed-cba987654321";
const MARKER: &str = "SYNTHETIC-PRIVATE-MARKER";
// Exact bytes: outer spaces and newlines, a tab, multibyte UTF-8 and an emoji.
const RESPONSE: &str =
    "  {\"verdict\":\"pass\",\"note\":\"café Ω 🚀 SYNTHETIC-PRIVATE-MARKER\"}\n\t \n";

struct Fixture {
    _tmp: TempDir,
    dir: PathBuf,
    seq: u32,
}

impl Fixture {
    fn new() -> Self {
        let tmp = tempfile::tempdir().unwrap();
        // macOS temporary paths have a symlinked ancestor, which the command refuses.
        let dir = tmp.path().canonicalize().unwrap();
        Self {
            _tmp: tmp,
            dir,
            seq: 0,
        }
    }

    fn path(&mut self, suffix: &str) -> PathBuf {
        self.seq += 1;
        self.dir.join(format!("{}.{suffix}", self.seq))
    }

    fn stream(&mut self, events: &[Value]) -> PathBuf {
        let path = self.path("ndjson");
        let mut text = String::new();
        for event in events {
            text += &serde_json::to_string(event).unwrap();
            text.push('\n');
        }
        fs::write(&path, text).unwrap();
        path
    }

    fn request(&mut self, request: Value) -> PathBuf {
        let path = self.path("json");
        fs::write(&path, serde_json::to_vec(&request).unwrap()).unwrap();
        path
    }

    fn check(&mut self, events: &[Value], extra: Value) -> Output {
        let mut request = base(&self.stream(events));
        for (key, value) in extra.as_object().unwrap() {
            request[key] = value.clone();
        }
        let input = self.request(request);
        single(&input, &[])
    }
}

fn base(events: &Path) -> Value {
    json!({"events": events, "model": "synthetic-model", "effort": "high", "exit_code": 0})
}

fn single(input: &Path, extra: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_agents-collab"))
        .args(["review", "agy-single-turn", "--json", "--input"])
        .arg(input)
        .args(extra)
        .output()
        .unwrap()
}

fn envelope(out: &Output) -> Value {
    serde_json::from_slice(&out.stdout).unwrap_or_else(|_| panic!("bad output: {out:?}"))
}

fn error(out: &Output) -> String {
    assert_eq!(out.status.code(), Some(1), "{out:?}");
    let body = envelope(out);
    assert_eq!(body["ok"], false);
    body["error"]["message"].as_str().unwrap().to_owned()
}

fn init(model: &str, mode: &str) -> Value {
    json!({"event": "init", "conversation_id": SESSION,
           "init": {"model": model, "permission_mode": mode}})
}

fn step(kind: &str, conversation: &str) -> Value {
    json!({"event": "step_update",
           "step_update": {"step_type": kind, "conversation_id": conversation, "text": MARKER}})
}

fn result(conversation: &str, status: &str, turns: u64, response: &str) -> Value {
    json!({"event": "result",
           "result": {"conversation_id": conversation, "status": status,
                      "num_turns": turns, "response": response}})
}

fn valid() -> Vec<Value> {
    vec![
        init("synthetic-model", "strict"),
        step("user_input", SESSION),
        step("agent_response", SESSION),
        result(SESSION, "SUCCESS", 1, RESPONSE),
    ]
}

fn edited(edit: impl FnOnce(&mut Vec<Value>)) -> Vec<Value> {
    let mut events = valid();
    edit(&mut events);
    events
}

fn sha256(bytes: &[u8]) -> String {
    use sha2::{Digest, Sha256};
    hex::encode(Sha256::digest(bytes))
}

#[test]
fn valid_single_turn_returns_exact_response_and_identity() {
    let mut fx = Fixture::new();
    // agy can report an effort-qualified slug for the requested base model.
    let qualified = edited(|e| e[0] = init("synthetic-model-high", "strict"));
    let cases = [
        (valid(), json!({})),
        (qualified, json!({"invocation": SESSION})),
    ];
    for (events, extra) in cases {
        let out = fx.check(&events, extra);
        let stdout = String::from_utf8_lossy(&out.stdout).into_owned();
        assert!(out.status.success(), "{stdout}");
        let body = envelope(&out);
        assert_eq!(body["ok"], true);
        let data = &body["data"];
        assert_eq!(data["mode"], "agy-single-turn-v1");
        assert_eq!(data["invocation"], SESSION);
        assert_eq!(data["permission_mode"], "strict");
        assert_eq!(data["exit_code"], 0);
        assert_eq!(data["num_turns"], 1);
        assert_eq!(data["response"].as_str(), Some(RESPONSE));
        assert_eq!(data["response_bytes"], RESPONSE.len());
        assert_eq!(data["response_sha256"], sha256(RESPONSE.as_bytes()));
        assert_eq!(data["writes"], false);
        let limit = data["evidence_limit"].as_str().unwrap();
        for claim in [
            "runtime effort",
            "filesystem isolation",
            "authenticated delivery",
        ] {
            assert!(limit.contains(claim), "{limit}");
        }
    }
}

#[test]
fn rejects_invalid_identity_mode_result_and_invocation() {
    let mut fx = Fixture::new();
    let strict = "matching strict initialization";
    let ordered = "successful ordered turn result";
    let foreign = json!({"event": "step_update", "conversation_id": OTHER,
                         "step_update": {"step_type": "agent_response", "conversation_id": SESSION}});
    let cases: Vec<(&str, Vec<Value>, Value, &str)> = vec![
        (
            "wrong model",
            edited(|e| e[0] = init("other-model", "strict")),
            json!({}),
            strict,
        ),
        (
            "wrong effort slug",
            edited(|e| e[0] = init("synthetic-model-low", "strict")),
            json!({}),
            strict,
        ),
        (
            "wrong mode",
            edited(|e| e[0] = init("synthetic-model", "default")),
            json!({}),
            strict,
        ),
        (
            "expected conversation differs",
            valid(),
            json!({"invocation": OTHER}),
            strict,
        ),
        (
            "non-UUID conversation",
            edited(|e| e[0]["conversation_id"] = json!("not-a-session")),
            json!({}),
            "lacks a conversation UUID",
        ),
        (
            "conflicting event conversation",
            edited(|e| e[2] = foreign),
            json!({}),
            "conflicting conversation",
        ),
        (
            "conflicting result conversation",
            edited(|e| e[3] = result(OTHER, "SUCCESS", 1, RESPONSE)),
            json!({}),
            ordered,
        ),
        (
            "unbound step",
            edited(|e| e[2] = step("agent_response", OTHER)),
            json!({}),
            "unbound step",
        ),
        (
            "unsuccessful terminal",
            edited(|e| e[3] = result(SESSION, "ERROR", 1, RESPONSE)),
            json!({}),
            ordered,
        ),
        (
            "wrong turn count",
            edited(|e| e[3] = result(SESSION, "SUCCESS", 2, RESPONSE)),
            json!({}),
            ordered,
        ),
        (
            "blank response",
            edited(|e| e[3] = result(SESSION, "SUCCESS", 1, " \n\t")),
            json!({}),
            "lacks a response",
        ),
        (
            "absent result",
            edited(|e| {
                e.pop();
            }),
            json!({}),
            "missing its result",
        ),
        (
            "duplicate result",
            edited(|e| e.push(result(SESSION, "SUCCESS", 1, RESPONSE))),
            json!({}),
            "after the Antigravity final result",
        ),
        (
            "no initialization",
            Vec::new(),
            json!({}),
            "has no initialization",
        ),
        (
            "failed process",
            valid(),
            json!({"exit_code": 1}),
            "exit code 0",
        ),
        (
            "unknown exit",
            valid(),
            json!({"exit_code": null}),
            "exit code 0",
        ),
        (
            "invalid expected invocation",
            valid(),
            json!({"invocation": "SESSION"}),
            "must be a CLI conversation UUID",
        ),
        (
            "unknown request field",
            valid(),
            json!({"launch": true}),
            "unknown field",
        ),
    ];
    for (name, events, extra, message) in cases {
        let message_text = error(&fx.check(&events, extra));
        assert!(message_text.contains(message), "{name}: {message_text}");
        assert!(
            !message_text.contains(MARKER),
            "{name} leaked event content"
        );
    }
}

#[test]
fn bounds_and_record_options_are_enforced() {
    let mut fx = Fixture::new();
    let events = fx.stream(&valid());

    let mut request = base(&events);
    request["events"] = json!("relative.ndjson");
    let input = fx.request(request);
    assert!(error(&single(&input, &[])).contains("must be absolute"));

    let oversized = fx.path("ndjson");
    fs::write(&oversized, vec![b' '; 8 * 1024 * 1024 + 1]).unwrap();
    let input = fx.request(base(&oversized));
    assert!(error(&single(&input, &[])).contains("size limit"));

    let link = fx.dir.join("link.ndjson");
    std::os::unix::fs::symlink(&events, &link).unwrap();
    let input = fx.request(base(&link));
    assert!(error(&single(&input, &[])).contains("symlink"));

    let input = fx.request(base(&events));
    let record = fx.dir.to_str().unwrap().to_owned();
    let out = single(&input, &["--record", &record]);
    assert!(error(&out).contains("accepts only --input"));
    let out = single(&input, &["--actor", "owner"]);
    assert!(error(&out).contains("accepts only --input"));
}

#[test]
fn capabilities_advertise_single_turn_check_without_writes() {
    let out = Command::new(env!("CARGO_BIN_EXE_agents-collab"))
        .args(["backend", "capabilities", "--json"])
        .output()
        .unwrap();
    let data = envelope(&out)["data"].clone();
    assert_eq!(data["agy_single_turn_check"], true);
    assert_eq!(data["agy_chunk_import"], true);
    assert_eq!(data["writes"], false);
}
