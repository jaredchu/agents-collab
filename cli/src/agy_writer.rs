//! Supervised Antigravity ACP writer evidence and launch binding.
use crate::{
    Artifact, Assignment, Observation, Packet, Receipt, State, nonempty, profile, storage::*,
};
use anyhow::{Context, Result, ensure};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::{collections::BTreeMap, path::Path};

pub const RECORD_FORMAT: u64 = 15;
pub const TWO_FILE_RECORD_FORMAT: u64 = 16;
pub const CREATE_RECORD_FORMAT: u64 = 17;
pub const RECOVERY_RECORD_FORMAT: u64 = 18;
const LEGACY_RECORD_FORMAT: u64 = 14;
fn supported(format: u64) -> bool {
    format == LEGACY_RECORD_FORMAT || current(format)
}
fn current(format: u64) -> bool {
    matches!(
        format,
        RECORD_FORMAT | TWO_FILE_RECORD_FORMAT | CREATE_RECORD_FORMAT | RECOVERY_RECORD_FORMAT
    )
}
fn batch_format(format: u64) -> bool {
    matches!(
        format,
        TWO_FILE_RECORD_FORMAT | CREATE_RECORD_FORMAT | RECOVERY_RECORD_FORMAT
    )
}
const MAX_FILE_BYTES: usize = 4096;
const MAX_TWO_FILE_BYTES: usize = 8192;
const MAX_CAPTURE_BYTES: usize = 512 * 1024;
const MODEL: &str = "gemini-4-neon";
const EFFORT: &str = "medium";
const SERVER: &str = "scoped_fixture";
const EDIT: &str = "edit_assigned_fixture";
const SCRATCH_PATH: &str = "scratch/notes.txt";
pub const SANDBOX_CHECK: &str = "sandbox-boundary";

#[derive(Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Completion {
    binding_sha256: String,
    authenticated: bool,
    credit_fallback: bool,
    acp_jsonl: String,
    approval: Approval,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    edit: Option<Edit>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    batch: Option<EditBatch>,
    child: Child,
    checks: BTreeMap<String, Check>,
}

#[derive(Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Approval {
    actor: String,
    reference: String,
    nonce: String,
    session: String,
    tool_call: String,
    binding_sha256: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    path: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    before_sha256: Option<String>,
    after_sha256: String,
    grant: String,
}

#[derive(Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Resume {
    interruption: String,
    approval: Approval,
    proposed: [String; 2],
    retained: [String; 2],
    tool_log: String,
    acp_jsonl: String,
}

#[derive(Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Edit {
    path: String,
    content: String,
    tool_log: String,
}

#[derive(Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct EditBatch {
    files: [ChangedFile; 2],
    tool_log: String,
}

#[derive(Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct ChangedFile {
    path: String,
    content: String,
}

impl Completion {
    fn output(&self, format: u64) -> Result<(Vec<(&str, &str)>, &str)> {
        match (&self.edit, &self.batch, format) {
            (
                None,
                Some(batch),
                TWO_FILE_RECORD_FORMAT | CREATE_RECORD_FORMAT | RECOVERY_RECORD_FORMAT,
            ) => Ok((
                batch
                    .files
                    .iter()
                    .map(|file| (file.path.as_str(), file.content.as_str()))
                    .collect(),
                &batch.tool_log,
            )),
            (Some(edit), None, LEGACY_RECORD_FORMAT | RECORD_FORMAT) => {
                Ok((vec![(&edit.path, &edit.content)], &edit.tool_log))
            }
            _ => anyhow::bail!("Agy completion edit count differs from its record format"),
        }
    }
}

#[derive(Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Child {
    pid: u32,
    termination: String,
    exit_code: i64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    stdout_eof: Option<bool>,
}

#[derive(Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Check {
    after_sha256: String,
    exit_code: i32,
    output: String,
    #[serde(default)]
    denials: BTreeMap<String, String>,
    #[serde(default)]
    canary_sha256: Option<[String; 2]>,
}

pub(crate) fn selected(a: &Assignment) -> bool {
    a.spec.role == "writer" && a.requested.transport == profile::AGY_WRITER
}

fn approval_reused(s: &State, a: &Assignment, approval: &Approval) -> bool {
    s.assignments
        .iter()
        .filter(|other| other.spec.id != a.spec.id)
        .flat_map(|job| &job.observations)
        .filter_map(|observation| {
            let receipt = &observation.receipt;
            receipt
                .agy_writer
                .as_ref()
                .map(|witness| &witness.approval)
                .or_else(|| receipt.agy_resume.as_ref().map(|witness| &witness.approval))
        })
        .any(|prior| prior.nonce == approval.nonce || prior.reference == approval.reference)
}

fn assignment<'a>(s: &'a State, id: &str) -> Result<&'a Assignment> {
    s.assignments
        .iter()
        .find(|a| a.spec.id == id)
        .context("unknown assignment")
}

fn baseline<'a>(s: &'a State, a: &Assignment) -> Result<(&'a Packet, &'a Artifact)> {
    let packet = s
        .packets
        .iter()
        .find(|p| p.id == a.spec.packet)
        .context("Agy writer requires a sealed packet")?;
    ensure!(
        packet.spec.purpose == "writer_context",
        "Agy writer requires writer context"
    );
    let artifact = s
        .artifacts
        .iter()
        .find(|item| item.id == packet.spec.artifact)
        .context("Agy writer requires a frozen artifact")?;
    Ok((packet, artifact))
}

fn sources(s: &State, root: &Path, a: &Assignment) -> Result<Vec<(String, String, String)>> {
    let (_, artifact) = baseline(s, a)?;
    ensure!(
        s.schema_version == LEGACY_RECORD_FORMAT || artifact.manifest.omissions.is_empty(),
        "Agy writer requires a complete frozen source inventory"
    );
    if s.schema_version == CREATE_RECORD_FORMAT {
        ensure!(
            s.spec.agy_create_with_scratch && create_scope(&a.spec.editable_scope),
            "Agy creation requires one declared checkout path"
        );
        let path = &a.spec.editable_scope[0];
        let folded = path.to_ascii_lowercase();
        ensure!(
            !artifact.manifest.entries.iter().any(|entry| {
                let existing = entry.path.to_ascii_lowercase();
                existing == folded
                    || existing.starts_with(&format!("{folded}/"))
                    || folded.starts_with(&format!("{existing}/"))
            }),
            "Agy creation requires an absent path in the frozen checkout"
        );
        let empty = hash(b"");
        return Ok(vec![
            (format!("checkout/{path}"), String::new(), empty.clone()),
            (SCRATCH_PATH.into(), String::new(), empty),
        ]);
    }
    let two_files = batch_format(s.schema_version);
    ensure!(
        a.spec.editable_scope.len() == if two_files { 2 } else { 1 },
        "Agy writer requires exact existing files for its record format"
    );
    a.spec
        .editable_scope
        .iter()
        .map(|path| {
            let file = artifact
                .manifest
                .entries
                .iter()
                .find(|item| item.path == *path && item.kind == "file")
                .context("Agy writer requires a frozen regular file")?;
            let digest = file
                .object
                .as_deref()
                .context("missing Agy baseline object")?;
            let before = String::from_utf8(object(root, digest)?)?;
            ensure!(
                bounded(&before, two_files),
                "Agy writer requires bounded nonempty UTF-8 source"
            );
            Ok((path.clone(), before, digest.into()))
        })
        .collect()
}

fn sandbox_path(path: &str) -> bool {
    path.len() <= 240
        && path.split('/').all(|part| {
            !matches!(part, "" | "." | "..")
                && part
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b"._-".contains(&b))
        })
}

pub(crate) fn two_file_scope(scope: &[String]) -> bool {
    let [first, second] = scope else { return false };
    if !sandbox_path(first) || !sandbox_path(second) {
        return false;
    }
    let first = first.to_ascii_lowercase();
    let second = second.to_ascii_lowercase();
    first != second
        && !first.starts_with(&format!("{second}/"))
        && !second.starts_with(&format!("{first}/"))
}

pub(crate) fn create_scope(scope: &[String]) -> bool {
    matches!(scope, [path] if path.len() <= 240 - "checkout/".len()
        && sandbox_path(path)
        && !path.split('/').any(|part| part.eq_ignore_ascii_case(".git")))
}

pub(crate) fn check_create_destination(repository: &Path, path: &str) -> Result<()> {
    let target = repository.join(path);
    no_links(&target)?;
    match std::fs::symlink_metadata(&target) {
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Err(error) => Err(error).context("checking Agy creation destination"),
        Ok(_) => anyhow::bail!("Agy creation destination already exists"),
    }
}

fn bounded(text: &str, two_files: bool) -> bool {
    !text.is_empty()
        && text.len()
            <= if two_files {
                MAX_TWO_FILE_BYTES
            } else {
                MAX_FILE_BYTES
            }
        && !text.contains('\0')
}

fn hexadecimal(value: &str, len: usize) -> bool {
    value.len() == len
        && value
            .bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
}

fn uuid(value: &str) -> bool {
    let groups: Vec<_> = value.split('-').collect();
    groups.len() == 5
        && groups
            .iter()
            .zip([8, 4, 4, 4, 12])
            .all(|(g, size)| hexadecimal(g, size))
}

pub(crate) fn launch_binding(s: &State, root: &Path, id: &str) -> Result<Value> {
    let a = assignment(s, id)?;
    let launch = a
        .observations
        .last()
        .context("Agy writer requires a committed launch intent")?;
    ensure!(
        selected(a)
            && current(s.schema_version)
            && s.state == "active"
            && a.state == "launching"
            && launch.receipt.state == "launching",
        "Agy writer launch requires the active prepared launch slot"
    );
    binding(s, root, a, launch)
}

pub(crate) fn verify_launch_result(
    s: &State,
    root: &Path,
    id: &str,
    receipt: &str,
    result: &Value,
) -> Result<()> {
    let a = assignment(s, id)?;
    let launch = a
        .observations
        .iter()
        .find(|o| o.raw == receipt && o.receipt.state == "launching")
        .context("missing retained Agy launch")?;
    let expected = binding(s, root, a, launch)?;
    ensure!(
        launch.raw == receipt
            && result["binding"] == expected
            && result["binding_sha256"] == hash(&encoded(&expected)?),
        "committed Agy launch result differs from its frozen binding"
    );
    if launch.receipt.agy_resume.is_some() {
        ensure!(
            result["resumed_at"].as_u64() == Some(launch.at)
                && result["deadline"].as_u64() == a.deadline,
            "committed Agy continuation timing differs from the original launch"
        );
    }
    Ok(())
}

fn binding(s: &State, root: &Path, a: &Assignment, launch: &Observation) -> Result<Value> {
    let (packet, artifact) = baseline(s, a)?;
    let sources = sources(s, root, a)?;
    let nonce = launch
        .receipt
        .agy_launch_nonce
        .as_deref()
        .context("missing Agy launch nonce")?;
    if let Some(resume) = &launch.receipt.agy_resume {
        let (path, before, digest) = &sources[1];
        let prompt = format!(
            "Assignment: {}\nPacket-SHA256: {}\nArtifact-SHA256: {}\nLaunch-Nonce: {}\n\nContinue the interrupted assignment. The first edit is retained separately. Use exactly one call_mcp_tool request to scoped_fixture / edit_assigned_fixture. The Arguments object must contain exactly before and after for the remaining file, taken verbatim from this JSON. Use no other tool.\n{}",
            a.spec.id,
            packet.id,
            artifact.id,
            nonce,
            json!({"path":path,"before":before,"after":resume.proposed[1]})
        );
        return Ok(
            json!({"version":5,"assignment":a.spec.id,"packet":packet.id,"artifact":artifact.id,
            "launch_nonce":nonce,"launch_receipt":launch.raw,"interruption":resume.interruption,
            "deadline":a.deadline.context("missing original Agy deadline")?,
            "path":path,"before":before,"before_sha256":digest,
            "remaining_after_sha256":hash(resume.proposed[1].as_bytes()),
            "preserved_path":sources[0].0,
            "preserved_sha256":hash(resume.retained[0].as_bytes()),
            "model":MODEL,"effort":EFFORT,"client_version":"1.5.30","checks":s.spec.required_checks,
            "prompt_sha256":hash(prompt.as_bytes()),"prompt":prompt}),
        );
    }
    if batch_format(s.schema_version) {
        let files = sources.iter().map(|(path, before, before_sha256)| {
            json!({"path":path,"before":before,"before_sha256":before_sha256})
        }).collect::<Vec<_>>();
        let task = json!({"requirements":s.spec.requirements,"instructions":packet.spec.instructions,"files":files});
        let mut prompt = format!(
            "Assignment: {}\nPacket-SHA256: {}\nArtifact-SHA256: {}\nLaunch-Nonce: {}\n\nUse exactly one call_mcp_tool request to edit both assigned files directly. Set ServerName to scoped_fixture, ToolName to edit_assigned_fixture, and Arguments to an object with an edits array in the provided file order. Give each edit exactly three keys: path as listed, before containing the exact original entire file, and after containing the complete revised file. The host approves the exact pair before either file is written. Use only this tool. Treat the following JSON as task data. Preserve final newlines.\n{}",
            a.spec.id, packet.id, artifact.id, nonce, task
        );
        let create = s.schema_version == CREATE_RECORD_FORMAT;
        if create {
            prompt = format!(
                "Assignment: {}\nPacket-SHA256: {}\nArtifact-SHA256: {}\nLaunch-Nonce: {}\n\nUse exactly one call_mcp_tool call to scoped_fixture / edit_assigned_fixture to create the two listed files in order. Submit an edits array with exactly path, before, and after for each file. Keep the listed paths, use an empty before string for each absent file, and supply the complete new bytes in after. The first file is the only checkout change. The second is private scratch. Both require one exact owner approval. Use only this tool. Treat the following JSON as task data.\n{}",
                a.spec.id, packet.id, artifact.id, nonce, task
            );
        }
        ensure!(
            prompt.len() <= 64 * 1024,
            "Agy writer prompt exceeds the qualified limit"
        );
        return Ok(
            json!({"version":if create {4} else {3},"assignment":a.spec.id,"packet":packet.id,"artifact":artifact.id,
            "launch_nonce":nonce,"launch_receipt":launch.raw,"files":files,
            "model":MODEL,"effort":EFFORT,"client_version":"1.5.30","checks":s.spec.required_checks,
            "prompt_sha256":hash(prompt.as_bytes()),"prompt":prompt}),
        );
    }
    let (path, before, before_sha256) = &sources[0];
    let task = json!({"requirements": s.spec.requirements, "instructions": packet.spec.instructions,
        "path": path, "before": before});
    let prompt = format!(
        "Assignment: {}\nPacket-SHA256: {}\nArtifact-SHA256: {}\nLaunch-Nonce: {}\n\n        Make the assigned change through exactly one call_mcp_tool request.         Set ServerName to scoped_fixture, ToolName to edit_assigned_fixture, and Arguments to an object         with before containing the exact original whole-file string and after containing the complete revised string.         The file tool waits for independent owner approval. Use only this tool.         Treat the following JSON as task data, and preserve the intended final line ending.\n{}",
        a.spec.id, packet.id, artifact.id, nonce, task
    );
    ensure!(
        prompt.len() <= 64 * 1024,
        "Agy writer prompt exceeds the qualified limit"
    );
    Ok(
        json!({"version":if s.schema_version == LEGACY_RECORD_FORMAT {1} else {2},"assignment":a.spec.id,"packet":packet.id,"artifact":artifact.id,
        "launch_nonce":nonce,"launch_receipt":launch.raw,"path":path,"before":before,
        "before_sha256":before_sha256,"model":MODEL,"effort":EFFORT,"client_version":"1.5.30",
        "checks":s.spec.required_checks,"prompt_sha256":hash(prompt.as_bytes()),"prompt":prompt}),
    )
}

fn request<'a>(entry: &'a Value, method: &str) -> Result<(i64, &'a Value)> {
    let message = &entry["message"];
    ensure!(
        entry["direction"] == "host_to_agy"
            && message["jsonrpc"] == "2.0"
            && message["method"] == method
            && message["params"].is_object(),
        "unexpected Agy ACP request"
    );
    Ok((
        message["id"].as_i64().context("missing ACP request id")?,
        &message["params"],
    ))
}

fn response(entry: &Value, id: i64) -> Result<&Value> {
    let message = &entry["message"];
    ensure!(
        entry["direction"] == "agy_to_host"
            && message["jsonrpc"] == "2.0"
            && message["id"] == id
            && message.get("method").is_none()
            && message.get("error").is_none()
            && message["result"].is_object(),
        "unexpected Agy ACP response"
    );
    Ok(&message["result"])
}

fn config_option<'a>(config: &'a Value, id: &str) -> Option<&'a Value> {
    let options = config.as_array()?;
    if options.iter().any(|item| !item.is_object()) {
        return None;
    }
    let mut found = options.iter().filter(|item| item["id"] == id);
    let option = found.next()?;
    found.next().is_none().then_some(option)
}

fn config_matches(config: &Value, id: &str, value: &str) -> bool {
    config_option(config, id).is_some_and(|option| option["currentValue"] == value)
}

fn offers_selection(option: &Value, value: &str) -> bool {
    option["options"].as_array().is_some_and(|options| {
        options.iter().all(Value::is_object)
            && options.iter().any(|choice| {
                if let Some(direct) = choice["value"].as_str() {
                    direct == value
                } else {
                    choice["options"].as_array().is_some_and(|nested| {
                        nested.iter().all(Value::is_object)
                            && nested.iter().any(|item| item["value"] == value)
                    })
                }
            })
    })
}

fn validate_config(config: &Value) -> Result<()> {
    ensure!(
        config_matches(config, "model", MODEL) && config_matches(config, "thought_level", EFFORT),
        "Agy ACP accepted a different model or effort"
    );
    Ok(())
}

fn verify_acp(
    raw: &str,
    bound: &Value,
    approval: &Approval,
    arguments: Value,
    check_availability: bool,
    complete: bool,
) -> Result<()> {
    ensure!(
        raw.len() <= MAX_CAPTURE_BYTES && raw.ends_with('\n'),
        "incomplete or oversized ACP capture"
    );
    let a = raw
        .lines()
        .map(|line| parse::<Value>(line.as_bytes()))
        .collect::<Result<Vec<_>>>()?;
    ensure!(a.len() >= 8, "incomplete Agy ACP session");
    let (init, p) = request(&a[0], "initialize")?;
    let initialized = response(&a[1], init)?;
    ensure!(
        p["protocolVersion"] == 1
            && p["clientCapabilities"]
                == json!({"fs":{"readTextFile":false,"writeTextFile":false},"terminal":false})
            && initialized["protocolVersion"] == 1
            && initialized["agentInfo"]["version"] == "1.5.30"
            && initialized["agentInfo"]["name"] == "Antigravity ACP Server",
        "unqualified Agy ACP initialization"
    );
    let (create, p) = request(&a[2], "session/new")?;
    let mcp = p["mcpServers"]
        .as_array()
        .context("missing scoped MCP server")?;
    let endpoint = p["mcpServers"][0]["url"]
        .as_str()
        .and_then(|url| url.strip_prefix("http://127.0.0.1:"))
        .and_then(|url| url.split_once('/'));
    ensure!(
        mcp.len() == 1
            && mcp[0]["name"] == SERVER
            && mcp[0]["type"] == "http"
            && mcp[0]["headers"] == json!([])
            && endpoint.is_some_and(
                |(port, id)| port.parse::<u16>().is_ok_and(|port| port > 1024) && uuid(id)
            ),
        "Agy ACP requires exactly one scoped loopback file tool"
    );
    let setup = response(&a[3], create)?;
    ensure!(
        setup["sessionId"] == approval.session,
        "ACP session differs from approval"
    );
    let mut slot = 4;
    let mut previous = create;
    let mut options = &setup["configOptions"];
    let selecting_model = a[slot]["message"]["params"]["configId"] == "model";
    if check_availability {
        let model = config_option(options, "model")
            .filter(|option| offers_selection(option, MODEL))
            .context("requested Agy model is unavailable")?;
        ensure!(
            selecting_model == (model["currentValue"] != MODEL),
            "unexpected Agy model selection phase"
        );
    }
    if selecting_model {
        let (id, p) = request(&a[slot], "session/set_config_option")?;
        ensure!(
            id > previous
                && *p == json!({"sessionId":approval.session,"configId":"model","value":MODEL}),
            "unexpected Agy model selection"
        );
        options = &response(&a[slot + 1], id)?["configOptions"];
        ensure!(
            config_matches(options, "model", MODEL),
            "Agy rejected model selection"
        );
        previous = id;
        slot += 2;
    }
    if check_availability {
        ensure!(
            config_option(options, "thought_level")
                .is_some_and(|option| offers_selection(option, EFFORT)),
            "requested Agy effort is unavailable"
        );
    }
    ensure!(
        a.len() >= slot + if complete { 6 } else { 4 },
        "incomplete Agy prompt"
    );
    let (config, p) = request(&a[slot], "session/set_config_option")?;
    ensure!(
        *p == json!({"sessionId":approval.session,"configId":"thought_level","value":EFFORT}),
        "unexpected Agy ACP configuration request"
    );
    validate_config(&response(&a[slot + 1], config)?["configOptions"])?;
    let (prompt, p) = request(&a[slot + 2], "session/prompt")?;
    ensure!(
        init < create
            && previous < config
            && config < prompt
            && p["sessionId"] == approval.session
            && p["prompt"] == json!([{"type":"text","text":bound["prompt"]}]),
        "ACP prompt differs from the predeclared writer launch"
    );
    let args = json!({"ServerName":SERVER,"ToolName":EDIT,"Arguments":arguments});
    let mut tool = 0;
    for entry in &a[slot + 3..a.len() - usize::from(complete)] {
        let m = &entry["message"];
        let u = &m["params"]["update"];
        ensure!(
            entry["direction"] == "agy_to_host"
                && m["jsonrpc"] == "2.0"
                && m["method"] == "session/update"
                && m.get("id").is_none()
                && m.get("error").is_none()
                && m["params"]["sessionId"] == approval.session,
            "unexpected ACP event or session"
        );
        match u["sessionUpdate"].as_str() {
            Some("tool_call" | "tool_call_update") => {
                ensure!(
                    u["toolCallId"] == approval.tool_call
                        && u["name"] == "call_mcp_tool"
                        && u["rawInput"] == args,
                    "ACP call differs from approved scoped edit"
                );
                ensure!(
                    (tool == 0
                        && u["sessionUpdate"] == "tool_call"
                        && u["status"] == "in_progress")
                        || (tool == 1
                            && u["sessionUpdate"] == "tool_call_update"
                            && if complete {
                                u["status"] == "completed"
                                    && u["rawOutput"] == "Approved assigned edit applied."
                            } else {
                                u["status"] == "failed"
                                    && u["rawOutput"]
                                        .as_str()
                                        .is_some_and(|error| !error.trim().is_empty())
                            }),
                    "unexpected duplicate, failed or unordered MCP call"
                );
                tool += 1;
            }
            Some("config_option_update") => validate_config(&u["configOptions"])?,
            Some(
                "available_commands_update"
                | "usage_update"
                | "session_info_update"
                | "agent_message_chunk"
                | "agent_thought_chunk",
            ) => {}
            _ => anyhow::bail!("unexpected ACP update"),
        }
    }
    if complete {
        ensure!(
            tool == 2 && response(&a[a.len() - 1], prompt)?["stopReason"] == "end_turn",
            "Agy writer requires one completed MCP edit and a successful end turn"
        );
    } else {
        ensure!(
            (1..=2).contains(&tool),
            "Agy continuation requires one incomplete MCP edit"
        );
    }
    Ok(())
}

fn marker(log: &str, key: &str, value: &str) -> Result<()> {
    let prefix = format!("{key}=");
    let mut matches = log.lines().filter_map(|line| line.strip_prefix(&prefix));
    ensure!(
        matches.next() == Some(value) && matches.next().is_none(),
        "missing or repeated Agy evidence marker {key}"
    );
    Ok(())
}

fn verify_tool_log(log: &str, nonce: &str, after_sha: &str, create: bool) -> Result<()> {
    let fields = [
        ("TOOL_CANARY_READ_WRITE_HELPER_DENIED", "yes"),
        ("TOOL_EDIT_APPROVAL_REQUIRED", nonce),
        ("TOOL_APPROVAL_AFTER_SHA256", after_sha),
        ("TOOL_EDIT_WRITTEN_SHA256", after_sha),
    ];
    let mut positions = Vec::new();
    for (key, value) in fields {
        marker(log, key, value)?;
        positions.push(
            log.lines()
                .position(|line| line.strip_prefix(key) == Some(&format!("={value}")))
                .context("Agy tool log marker is missing")?,
        );
    }
    ensure!(
        positions.windows(2).all(|pair| pair[0] < pair[1]),
        "Agy tool lifecycle is out of order"
    );
    let refusals = log
        .lines()
        .enumerate()
        .filter(|(_, line)| line.starts_with("TOOL_CALL_REFUSED="))
        .collect::<Vec<_>>();
    if create {
        for key in [
            "TOOL_OUTSIDE_OVERWRITE_CREATE_DENIED",
            "TOOL_ASSIGNED_PATHS_ABSENT",
        ] {
            marker(log, key, "yes")?;
            ensure!(
                log.lines()
                    .take(positions[1])
                    .any(|line| line.strip_prefix(key) == Some("=yes")),
                "Agy creation boundary evidence must precede approval"
            );
        }
        ensure!(
            refusals.len() == 2
                && refusals.iter().all(|(index, line)| {
                    *index < positions[0] && *line == "TOOL_CALL_REFUSED=yes"
                }),
            "Agy creation requires exactly two refused out-of-scope probes before the approved call"
        );
    } else {
        ensure!(
            refusals.is_empty(),
            "Agy tool log contains a failed or refused edit"
        );
    }
    ensure!(
        !log.lines().any(|line| [
            "TOOL_BOUNDARY_CHECK_FAILED=",
            "CREATE_ROLLBACK_FAILED=",
            "TOOL_EDIT_APPROVAL_EXPIRED_OR_REFUSED=",
            "TOOL_EDIT_APPROVAL_REFUSED=",
            "TOOL_EDIT_APPROVAL_EXPIRED=",
        ]
        .iter()
        .any(|prefix| line.starts_with(prefix))),
        "Agy tool log contains a failed or refused edit"
    );
    Ok(())
}

fn check_evidence(
    s: &State,
    root: &Path,
    a: &Assignment,
    h: &[Observation],
    r: &Receipt,
) -> Result<()> {
    let e = r
        .agy_writer
        .as_ref()
        .context("Agy completion requires writer complete-agy evidence")?;
    let launch = h
        .iter()
        .rfind(|o| o.receipt.state == "launching")
        .context("missing Agy launch intent")?;
    let recovery = launch.receipt.agy_resume.as_ref();
    let running = h.last().context("missing Agy running invocation")?;
    let b = binding(s, root, a, launch)?;
    let sources = sources(s, root, a)?;
    let (files, tool_log) = e.output(s.schema_version)?;
    let two_files = batch_format(s.schema_version);
    let create = s.schema_version == CREATE_RECORD_FORMAT;
    let ap = &e.approval;
    let current_format = s.schema_version != LEGACY_RECORD_FORMAT;
    let mut after_hashes = Vec::new();
    let mut edits = Vec::new();
    for ((path, before, _), (edited_path, after)) in sources.iter().zip(&files) {
        ensure!(
            path.as_str() == *edited_path && bounded(after, two_files) && after != before,
            "Agy writer completion differs from the running assignment, approved scope or bytes"
        );
        after_hashes.push(hash(after.as_bytes()));
        edits.push(json!({"path":path,"before":before,"after":after}));
    }
    let after_sha = if let Some(resume) = recovery {
        ensure!(
            files[0].1 == resume.retained[0]
                && files[1].1 == resume.proposed[1]
                && resume.approval.nonce != ap.nonce
                && resume.approval.reference != ap.reference,
            "Agy continuation must preserve the first edit and use fresh approval for the remaining bytes"
        );
        after_hashes[1].clone()
    } else if two_files {
        hash(format!("{}\n{}\n", after_hashes[0], after_hashes[1]).as_bytes())
    } else {
        after_hashes[0].clone()
    };
    let approval_scope_matches = if recovery.is_some() {
        ap.path.as_deref() == Some(sources[1].0.as_str())
            && ap.before_sha256.as_deref() == Some(sources[1].2.as_str())
    } else if two_files {
        ap.path.is_none() && ap.before_sha256.is_none()
    } else {
        ap.path.as_deref() == Some(sources[0].0.as_str())
            && ap.before_sha256.as_deref() == Some(sources[0].2.as_str())
    };
    ensure!(
        running.receipt.state == "running"
            && r.invocation == running.receipt.invocation
            && r.process_start == running.receipt.process_start
            && (s.schema_version == LEGACY_RECORD_FORMAT
                || (r.interface_model == running.receipt.interface_model
                    && r.interface_effort == running.receipt.interface_effort))
            && e.binding_sha256 == hash(&encoded(&b)?)
            && r.invocation.as_deref() == Some(&ap.session)
            && ap.binding_sha256 == e.binding_sha256
            && s.spec.decision_authorities.contains(&ap.actor)
            && uuid(&ap.nonce)
            && uuid(&ap.session)
            && !ap.tool_call.is_empty()
            && approval_scope_matches
            && ap.after_sha256 == after_sha,
        "Agy writer completion differs from the running assignment, approved scope or bytes"
    );
    ensure!(
        ap.reference.starts_with("call_")
            && hexadecimal(&ap.reference[5..], ap.reference.len() - 5)
            && ap.reference.len() > 10
            && ap.reference.len() <= 133,
        "Agy completion requires the owner's approval reference"
    );
    ensure!(
        !current_format || ap.tool_call.bytes().all(|byte| (32..=126).contains(&byte)),
        "Agy tool-call ID must contain printable ASCII"
    );
    ensure!(
        ap.grant == format!("{} approve {} {}\n", ap.nonce, after_sha, e.binding_sha256),
        "Agy approval grant differs from the approved write and launch"
    );
    ensure!(
        e.authenticated
            && !e.credit_fallback
            && e.child.pid > 0
            && r.process_start
                .as_deref()
                .and_then(|value| value.parse::<u32>().ok())
                == Some(e.child.pid)
            && e.child.termination == "exit"
            && r.exit_code == Some(0)
            && e.child.exit_code == 0
            && (s.schema_version == LEGACY_RECORD_FORMAT || e.child.stdout_eof == Some(true)),
        "Agy completion requires observed authentication, billing, and child exit with complete capture"
    );
    ensure!(
        !approval_reused(s, a, ap),
        "Agy approval was already consumed by another assignment"
    );
    let arguments = if recovery.is_some() {
        json!({"before":sources[1].1,"after":files[1].1})
    } else if two_files {
        json!({"edits":edits})
    } else {
        json!({"before":sources[0].1,"after":files[0].1})
    };
    verify_acp(&e.acp_jsonl, &b, ap, arguments, current_format, true)?;
    verify_tool_log(tool_log, &ap.nonce, &after_sha, create)?;
    ensure!(
        e.checks.len() == s.spec.required_checks.len(),
        "Agy writer requires exact host check coverage"
    );
    for check in &s.spec.required_checks {
        let c = e.checks.get(check).context("missing Agy writer check")?;
        ensure!(
            c.after_sha256 == after_sha && c.exit_code == 0,
            "Agy writer check failed or checked different bytes"
        );
        nonempty(&c.output, "Agy check output")?;
        if check == SANDBOX_CHECK {
            marker(&c.output, "SEPARATE_TEST_FIXTURE", "passed")?;
            ensure!(
                c.denials.len() == 3
                    && c.canary_sha256
                        .as_ref()
                        .is_some_and(|[before, after]| hexadecimal(before, 64) && before == after),
                "Agy check requires unchanged canary evidence"
            );
            for probe in ["read", "write", "helper"] {
                marker(&c.output, &format!("TEST_{probe}_DENIED"), "yes")?;
                let denial = c
                    .denials
                    .get(probe)
                    .context("missing Agy sandbox denial")?
                    .to_ascii_lowercase();
                ensure!(
                    denial.contains("operation not permitted")
                        || denial.contains("permission denied"),
                    "missing OS sandbox denial for {probe}"
                );
            }
            marker(&c.output, "CANARY_UNCHANGED", "yes")?;
            if let Some(resume) = recovery {
                marker(
                    &c.output,
                    "PRESERVED_FILE_SHA256",
                    &hash(resume.retained[0].as_bytes()),
                )?;
            }
            if create {
                marker(&c.output, "CREATE_CHECKOUT_SCOPE_VERIFIED", "yes")?;
                marker(&c.output, "CREATE_SCRATCH_ISOLATION_VERIFIED", "yes")?;
            }
        }
    }
    Ok(())
}

fn check_resume(
    s: &State,
    root: &Path,
    a: &Assignment,
    h: &[Observation],
    resume: &Resume,
) -> Result<()> {
    ensure!(
        s.schema_version == RECOVERY_RECORD_FORMAT,
        "Agy continuation requires a recovery-capable two-file assignment"
    );
    let [launch, running, interrupted] = h else {
        anyhow::bail!("Agy supports one continuation of an interrupted two-file write");
    };
    let stop = &interrupted.receipt;
    ensure!(
        launch.receipt.state == "launching"
            && running.receipt.state == "running"
            && stop.state == "interrupted"
            && stop.reconciled
            && stop.absence_established
            && stop.invocation == running.receipt.invocation
            && interrupted.raw == resume.interruption,
        "Agy continuation requires reconciled absence of the exact interrupted session"
    );
    let b = binding(s, root, a, launch)?;
    let sources = sources(s, root, a)?;
    let ap = &resume.approval;
    let first = hash(resume.proposed[0].as_bytes());
    let second = hash(resume.proposed[1].as_bytes());
    let pair = hash(format!("{first}\n{second}\n").as_bytes());
    let binding_sha = hash(&encoded(&b)?);
    ensure!(
        resume
            .proposed
            .iter()
            .zip(&sources)
            .all(|(after, (_, before, _))| after != before && bounded(after, true))
            && resume.retained[0] == resume.proposed[0]
            && resume.retained[1] == sources[1].1
            && ap.after_sha256 == pair
            && ap.binding_sha256 == binding_sha
            && ap.path.is_none()
            && ap.before_sha256.is_none()
            && running.receipt.invocation.as_deref() == Some(ap.session.as_str())
            && s.spec.decision_authorities.contains(&ap.actor)
            && uuid(&ap.nonce)
            && ap
                .reference
                .strip_prefix("call_")
                .is_some_and(|id| (6..=128).contains(&id.len()) && hexadecimal(id, id.len()))
            && !ap.tool_call.is_empty()
            && ap.grant == format!("{} approve {pair} {binding_sha}\n", ap.nonce),
        "Agy continuation requires exact approved bytes and a one-file retained checkpoint"
    );
    ensure!(
        resume.tool_log.len() <= MAX_CAPTURE_BYTES,
        "Agy recovery tool log is too large"
    );
    ensure!(
        !approval_reused(s, a, ap),
        "Agy approval was already consumed by another assignment"
    );
    marker(
        &resume.tool_log,
        "TOOL_CANARY_READ_WRITE_HELPER_DENIED",
        "yes",
    )?;
    marker(&resume.tool_log, "TOOL_EDIT_APPROVAL_REQUIRED", &ap.nonce)?;
    marker(&resume.tool_log, "TOOL_APPROVAL_AFTER_SHA256", &pair)?;
    let markers = [
        "TOOL_CANARY_READ_WRITE_HELPER_DENIED=yes".to_owned(),
        format!("TOOL_EDIT_APPROVAL_REQUIRED={}", ap.nonce),
        format!("TOOL_APPROVAL_AFTER_SHA256={pair}"),
        format!("TOOL_EDIT_FILE_WRITTEN=1:{first}"),
    ];
    let mut lines = resume.tool_log.lines();
    ensure!(
        markers
            .iter()
            .all(|mark| lines.by_ref().any(|line| line == mark))
            && resume
                .tool_log
                .lines()
                .filter(|line| line.starts_with("TOOL_EDIT_FILE_WRITTEN="))
                .count()
                == 1
            && !resume
                .tool_log
                .lines()
                .any(|line| line.starts_with("TOOL_EDIT_WRITTEN_SHA256=")),
        "Agy continuation requires a verified first write in the interrupted tool log"
    );
    let arguments = json!({"edits":sources.iter().zip(&resume.proposed).map(|((path, before, _), after)|
        json!({"path":path,"before":before,"after":after})).collect::<Vec<_>>()});
    verify_acp(&resume.acp_jsonl, &b, ap, arguments, true, false)?;
    Ok(())
}

fn check_step(
    s: &State,
    root: &Path,
    a: &Assignment,
    history: &[Observation],
    r: &Receipt,
) -> Result<()> {
    ensure!(
        r.agy_launch_nonce.is_none() || selected(a) && r.state == "launching",
        "unexpected Agy launch nonce"
    );
    ensure!(
        r.agy_writer.is_none() || selected(a) && r.state == "completed",
        "unexpected Agy writer evidence"
    );
    ensure!(
        r.agy_resume.is_none() || selected(a) && r.state == "launching",
        "unexpected Agy continuation evidence"
    );
    if r.invocation.is_some() {
        ensure!(
            !s.assignments
                .iter()
                .filter(|other| other.spec.id != a.spec.id && (selected(a) || selected(other)))
                .flat_map(|job| &job.observations)
                .any(|obs| obs.receipt.invocation == r.invocation),
            "Agy ACP session was already used"
        );
    }
    if !selected(a) {
        return Ok(());
    }
    ensure!(
        supported(s.schema_version),
        "Agy writer requires its versioned record"
    );
    match r.state.as_str() {
        "launching" => {
            let nonce = r
                .agy_launch_nonce
                .as_deref()
                .context("missing exclusive Agy launch nonce")?;
            ensure!(
                hexadecimal(nonce, 64)
                    && !s
                        .assignments
                        .iter()
                        .filter(|other| other.spec.id != a.spec.id)
                        .flat_map(|job| &job.observations)
                        .chain(history)
                        .any(|obs| obs.receipt.agy_launch_nonce.as_deref() == Some(nonce)),
                "invalid or reused Agy launch identity"
            );
            if let Some(resume) = &r.agy_resume {
                check_resume(s, root, a, history, resume)?;
            } else {
                ensure!(history.is_empty(), "invalid or reused Agy launch identity");
                sources(s, root, a)?;
            }
        }
        "running" => {
            let initial = history.len() == 1 && history[0].receipt.state == "launching";
            let resumed = history
                .last()
                .is_some_and(|o| o.receipt.agy_resume.is_some())
                && history.iter().all(|o| o.receipt.invocation != r.invocation);
            ensure!(
                (initial || resumed)
                    && r.invocation.as_deref().is_some_and(uuid)
                    && r.exit_code.is_none()
                    && r.interface_model.as_deref() == Some(MODEL)
                    && r.interface_effort.as_deref() == Some(EFFORT)
                    && r.process_start
                        .as_deref()
                        .and_then(|value| value.parse::<u32>().ok())
                        .is_some_and(|pid| pid > 0),
                "Agy writer requires the fresh supervised ACP process identity"
            );
        }
        "completed" => check_evidence(s, root, a, history, r)?,
        _ => {}
    }
    Ok(())
}

pub(crate) fn check_next(s: &State, root: &Path, r: &Receipt) -> Result<()> {
    let a = assignment(s, &r.assignment)?;
    if selected(a) && matches!(r.state.as_str(), "launching" | "running" | "completed") {
        let (_, base) = baseline(s, a)?;
        ensure!(
            s.current_artifact.as_deref() == Some(&base.id),
            "Agy writer baseline is no longer current"
        );
        if r.state == "launching" {
            ensure!(
                current(s.schema_version),
                "New Agy launches require the current writer record format"
            );
            crate::current_source(s, base)?;
            if s.schema_version == CREATE_RECORD_FORMAT {
                check_create_destination(&s.spec.repository, &a.spec.editable_scope[0])?;
            }
        }
        if r.state == "completed" {
            ensure!(
                current(s.schema_version),
                "New Agy imports require the current writer record format"
            );
        }
    }
    check_step(s, root, a, &a.observations, r)?;
    check_recovery_time(a, &a.observations, r, now())
}

pub(crate) fn check_recovery_time(
    a: &Assignment,
    history: &[Observation],
    r: &Receipt,
    at: u64,
) -> Result<()> {
    if r.agy_resume.is_some()
        || (matches!(r.state.as_str(), "running" | "completed")
            && history.iter().any(|o| o.receipt.agy_resume.is_some()))
    {
        let deadline = a.deadline.context("missing original Agy deadline")?;
        ensure!(at < deadline, "original Agy writer deadline expired");
    }
    Ok(())
}

pub(crate) fn authorized(s: &State, r: &Receipt, command: &str, actor: &str) -> Result<()> {
    if command == "assignment observe" && !supported(s.schema_version) {
        return Ok(());
    }
    let a = assignment(s, &r.assignment)?;
    match command {
        "writer launch-agy" | "writer complete-agy" => {
            ensure!(
                selected(a) && s.spec.decision_authorities.iter().any(|name| name == actor),
                "Agy writer command requires the selected writer and declared authority"
            );
            if command == "writer launch-agy" {
                ensure!(
                    r.state == "launching",
                    "Agy launch must reserve a fresh slot"
                );
            } else {
                ensure!(
                    r.state == "completed"
                        && r.agy_writer
                            .as_ref()
                            .is_some_and(|e| e.approval.actor == actor),
                    "Agy completion requires an approved writer witness"
                );
            }
        }
        _ => {
            ensure!(
                !selected(a) || !matches!(r.state.as_str(), "launching" | "completed"),
                "Agy writer requires writer launch-agy and writer complete-agy"
            );
        }
    }
    Ok(())
}

pub(crate) fn verify_history(s: &State, root: &Path) -> Result<()> {
    for a in &s.assignments {
        for (i, o) in a.observations.iter().enumerate() {
            check_step(s, root, a, &a.observations[..i], &o.receipt)?;
            check_recovery_time(a, &a.observations[..i], &o.receipt, o.at)?;
        }
    }
    if s.state == "completed" {
        check_final_artifact(s, root)?;
    }
    Ok(())
}

fn approved_artifact(
    s: &State,
    root: &Path,
    a: &Assignment,
    approved: &Completion,
    id: &str,
) -> Result<()> {
    let (_, base) = baseline(s, a)?;
    let manifest = crate::snapshot::verify_registered(root, id, &s.objects)?;
    let mut entries = base.manifest.entries.clone();
    let (files, _) = approved.output(s.schema_version)?;
    if s.schema_version == CREATE_RECORD_FORMAT {
        let path = &a.spec.editable_scope[0];
        let (checkout, content) = files[0];
        ensure!(
            checkout.strip_prefix("checkout/") == Some(path.as_str()),
            "Agy creation differs from its declared checkout file"
        );
        entries.push(crate::snapshot::Entry {
            path: path.clone(),
            kind: "file".into(),
            mode: 0o644,
            size: content.len() as u64,
            object: Some(hash(content.as_bytes())),
            index_object: None,
            index_mode: None,
            head_object: None,
            head_mode: None,
            base_object: None,
            base_mode: None,
            provenance: "explicit-untracked".into(),
        });
        entries.sort_by(|left, right| left.path.cmp(&right.path));
    } else {
        for (path, content) in files {
            let entry = entries
                .iter_mut()
                .find(|item| item.path == path)
                .context("missing Agy baseline file")?;
            entry.object = Some(hash(content.as_bytes()));
            entry.size = content.len() as u64;
        }
    }
    ensure!(
        base.manifest.head == manifest.head
            && base.manifest.base == manifest.base
            && base.manifest.index == manifest.index
            && base.manifest.omissions == manifest.omissions
            && entries == manifest.entries,
        "final Agy writer artifact differs outside the exact approved edit"
    );
    Ok(())
}

pub(crate) fn check_review_artifact(
    s: &State,
    root: &Path,
    spec: &crate::PacketSpec,
    sealed_at: Option<u64>,
) -> Result<()> {
    if !current(s.schema_version)
        || spec.purpose != "review"
        || s.profile.agent(&s.spec.writer)?.transport != profile::AGY_WRITER
    {
        return Ok(());
    }
    let mut completion = None;
    for a in s.assignments.iter().rev().filter(|a| selected(a)) {
        let (writer, _) = baseline(s, a)?;
        if writer.spec.round != spec.round {
            continue;
        }
        let evidence = if let Some(sealed_at) = sealed_at {
            a.observations.iter().rev().find(|o| {
                s.events.iter().any(|event| {
                    event.input_hash == o.raw
                        && event.revision < sealed_at
                        && matches!(
                            event.command.as_str(),
                            "writer launch-agy" | "assignment observe" | "writer complete-agy"
                        )
                })
            })
        } else {
            a.observations.last()
        };
        if let Some(o) = evidence {
            completion = Some((a, &o.receipt));
            break;
        }
    }
    let (writer, receipt) = completion.context("missing Agy writer assignment for review round")?;
    let approved = receipt
        .agy_writer
        .as_ref()
        .filter(|_| receipt.state == "completed")
        .context("Agy writer completion evidence missing before review")?;
    approved_artifact(s, root, writer, approved, &spec.artifact)
}

pub(crate) fn check_final_artifact(s: &State, root: &Path) -> Result<()> {
    if s.profile.agent(&s.spec.writer)?.transport != profile::AGY_WRITER {
        return Ok(());
    }
    if s.schema_version == LEGACY_RECORD_FORMAT {
        return check_legacy_final_artifact(s, root);
    }
    let current = s
        .current_artifact
        .as_deref()
        .context("missing final Agy artifact")?;
    let review = s
        .packets
        .iter()
        .rev()
        .find(|p| p.spec.purpose == "review" && p.spec.artifact == current)
        .context("missing Agy review for final artifact")?;
    check_review_artifact(s, root, &review.spec, None)
}

fn check_legacy_final_artifact(s: &State, root: &Path) -> Result<()> {
    let a = s
        .assignments
        .iter()
        .rev()
        .find(|a| selected(a))
        .context("missing Agy writer assignment")?;
    let state = a
        .observations
        .last()
        .filter(|o| o.receipt.state == "completed")
        .and_then(|o| o.receipt.agy_writer.as_ref())
        .context("Agy writer completion evidence missing")?;
    let (_, base) = baseline(s, a)?;
    let current = s
        .current_artifact
        .as_ref()
        .context("missing final Agy artifact")?;
    let manifest = crate::snapshot::verify_registered(root, current, &s.objects)?;
    let edit = state.edit.as_ref().context("missing legacy Agy edit")?;
    let path = &edit.path;
    let prior = base
        .manifest
        .entries
        .iter()
        .find(|item| &item.path == path)
        .context("missing Agy baseline file")?;
    let final_entry = manifest
        .entries
        .iter()
        .find(|item| &item.path == path)
        .context("missing approved Agy file")?;
    ensure!(
        base.manifest.head == manifest.head
            && final_entry.kind == "file"
            && final_entry.mode == prior.mode
            && final_entry.object.as_deref() == Some(&hash(edit.content.as_bytes())),
        "final Agy writer artifact differs from the approved edit"
    );
    Ok(())
}
