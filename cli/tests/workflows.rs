use serde_json::{Value, json};
use std::{
    fs,
    os::unix::fs::{PermissionsExt, symlink},
    path::{Path, PathBuf},
    process::{Command, Output},
    sync::{Arc, Barrier},
};
use tempfile::TempDir;
struct Fixture {
    _tmp: TempDir,
    repo: PathBuf,
    record: PathBuf,
    inputs: PathBuf,
    profile: PathBuf,
    rev: u64,
    seq: u64,
}
fn git(repo: &Path, args: &[&str]) {
    let o = Command::new("git")
        .arg("-C")
        .arg(repo)
        .args(["-c", "maintenance.auto=false", "-c", "gc.auto=0"])
        .args(args)
        .output()
        .unwrap();
    assert!(
        o.status.success(),
        "git {:?}: {}",
        args,
        String::from_utf8_lossy(&o.stderr)
    );
}
fn execute(
    command: &str,
    record: &Path,
    input: Option<&Path>,
    key: Option<&str>,
    expected: Option<u64>,
    profile: Option<&Path>,
    fault: Option<&str>,
) -> Output {
    let mut c = Command::new(env!("CARGO_BIN_EXE_agents-collab"));
    c.args(command.split(' '))
        .arg("--json")
        .arg("--record")
        .arg(record);
    if let Some(i) = input {
        c.arg("--input").arg(i);
    }
    if let Some(k) = key {
        c.args(["--key", k, "--actor", "owner"]);
    }
    if let Some(e) = expected {
        c.arg("--expect").arg(e.to_string());
    }
    if let Some(p) = profile {
        c.arg("--profile").arg(p);
    }
    if let Some(f) = fault {
        c.env("AGENTS_COLLAB_FAULT", f);
    }
    c.output().unwrap()
}
fn body(out: &Output) -> Value {
    serde_json::from_slice(&out.stdout).unwrap_or_else(|_| panic!("bad output: {:?}", out))
}
fn good(out: &Output) -> Value {
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stdout)
    );
    body(out)["data"].clone()
}
impl Fixture {
    fn new() -> Self {
        let tmp = tempfile::tempdir().unwrap();
        let base = tmp.path().canonicalize().unwrap();
        let repo = base.join("source");
        let inputs = base.join("inputs");
        let records = base.join("records");
        for d in [&repo, &inputs, &records] {
            fs::create_dir(d).unwrap();
        }
        git(&repo, &["init", "-q"]);
        git(&repo, &["config", "user.name", "Synthetic"]);
        git(
            &repo,
            &["config", "user.email", "synthetic@example.invalid"],
        );
        fs::write(repo.join("file.txt"), "original\n").unwrap();
        fs::write(repo.join("deleted.txt"), "old\n").unwrap();
        fs::write(repo.join(".gitignore"), "ignored.txt\n.env\n").unwrap();
        git(&repo, &["add", "."]);
        git(&repo, &["commit", "-qm", "fixture"]);
        let profile = inputs.join("profile.json");
        fs::write(&profile,serde_json::to_vec(&json!({"version":1,"name":"Synthetic profile label","agents":{"writer":{"model":"synthetic-writer","transport":"codex-native","reasoning":"inherit"},"alpha":{"model":"synthetic-a","transport":"codex-native","reasoning":"inherit"},"beta":{"model":"synthetic-b","transport":"codex-native","reasoning":"inherit"}},"routing":{"small_writer":"current-session","substantial_writer":"writer"},"review":{"on_consequential_work":"single","candidates":["alpha","beta"],"prefer_different_model":true,"recipes":{"pair":["alpha","beta"]},"max_followup_rounds":1},"effort_check":"supported-control","access":"existing-authorized-access","bounds":{"enforcement":"advisory","writer_minutes":30,"reviewer_minutes":10,"review_output_words":800},"records_root":records})).unwrap()).unwrap();
        Self {
            _tmp: tmp,
            repo,
            record: records.join("synthetic/task/collaboration"),
            inputs,
            profile,
            rev: 0,
            seq: 0,
        }
    }
    fn file(&mut self, v: Value) -> PathBuf {
        self.seq += 1;
        let p = self.inputs.join(format!("{}.json", self.seq));
        fs::write(&p, serde_json::to_vec(&v).unwrap()).unwrap();
        p
    }
    fn task(&self) -> Value {
        json!({"schema_version":1,"project":"synthetic","task":"task","repository":self.repo,"requirements":[{"id":"R1","kind":"requirement","text":"Preserve requested behavior verbatim.","source":"synthetic ticket"},{"id":"C1","kind":"criterion","text":"Offline checks pass.","source":"synthetic ticket"},{"id":"S1","kind":"safeguard","text":"No external calls or publication.","source":"synthetic policy"}],"authority_boundaries":["Owner approval is declarative evidence, not authentication."],"writer":"writer","editable_scope":["file.txt"],"reviewers":["alpha","beta"],"required_checks":["offline"],"required_approvals":["owner"],"decision_authorities":["owner"]})
    }
    fn create(&mut self) {
        let p = self.file(self.task());
        let v = good(&execute(
            "task create",
            &self.record,
            Some(&p),
            Some("create"),
            Some(0),
            Some(&self.profile),
            None,
        ));
        self.rev = v["revision"].as_u64().unwrap();
    }
    fn apply(&mut self, cmd: &str, v: Value) -> Value {
        let p = self.file(v);
        let key = format!("op{}", self.seq);
        let out = execute(
            cmd,
            &self.record,
            Some(&p),
            Some(&key),
            Some(self.rev),
            None,
            None,
        );
        let v = good(&out);
        self.rev = v["revision"].as_u64().unwrap();
        v["result"].clone()
    }
    fn reject(&mut self, cmd: &str, v: Value, contains: &str) {
        let p = self.file(v);
        let out = execute(
            cmd,
            &self.record,
            Some(&p),
            Some(&format!("reject{}", self.seq)),
            Some(self.rev),
            None,
            None,
        );
        assert!(!out.status.success());
        assert!(
            body(&out)["error"]["message"]
                .as_str()
                .unwrap()
                .contains(contains),
            "{}",
            body(&out)
        );
    }
    fn show(&self) -> Value {
        good(&execute(
            "task show",
            &self.record,
            None,
            None,
            None,
            None,
            None,
        ))["record"]
            .clone()
    }
    fn freeze(&mut self) -> String {
        self.apply("artifact freeze",json!({"paths":[".gitignore","deleted.txt","file.txt"],"omissions":{},"acknowledged_sensitive":[],"quiescence":"synthetic writer stopped","atomic_required":false,"base":"HEAD"}))["artifact"].as_str().unwrap().into()
    }
    fn packet_spec(&self, artifact: &str, round: u64) -> Value {
        json!({"artifact":artifact,"round":round,"instructions":"Inspect the frozen bytes against every requirement.","access_policy":"fresh host session; source read only; automatic context is reported, no sandbox claim","coverage":{"R1":[artifact],"C1":[artifact],"S1":[artifact]},"evidence":[{"category":"source_claim","description":"Synthetic artifact supplied by coordinator","object":artifact}],"neutral_initial":true})
    }
    fn packet(&mut self, artifact: &str, round: u64) -> String {
        self.apply("packet seal", self.packet_spec(artifact, round))["packet"]
            .as_str()
            .unwrap()
            .into()
    }
    fn prepare(&mut self, id: &str, agent: &str, packet: &str) {
        self.apply("assignment prepare",json!({"id":id,"packet":packet,"agent":agent,"role":"reviewer","editable_scope":[],"output_destination":format!("private-result-{id}")}));
    }
    fn receipt(&self, id: &str, state: &str) -> Value {
        json!({"schema_version":1,"assignment":id,"state":state,"invocation":if state=="launching"{Value::Null}else{json!(format!("host-session-{id}"))},"process_start":null,"interface_model":null,"interface_effort":null,"observed_model":null,"observed_effort":null,"boundary_observations":"Synthetic offline host; no model ran; isolation unknown.","exit_code":if state=="completed"{json!(0)}else{Value::Null},"reason":"synthetic host receipt","reconciled":true,"absence_established":false})
    }
    fn finish_invocation(&mut self, id: &str) {
        self.apply("assignment observe", self.receipt(id, "launching"));
        self.apply("assignment observe", self.receipt(id, "completed"));
    }
    fn review_spec(&self, id: &str, artifact: &str, packet: &str) -> Value {
        json!({"schema_version":1,"assignment":id,"artifact":artifact,"packet":packet,"verdict":"pass","verification":[{"category":"verified_observation","description":"Synthetic offline checks only; not real review evidence","object":artifact}],"limits":"No models, external services, authority or runtime effort attestation.","findings":[],"fresh_session":"synthetic separate receipt","automatic_context":"unknown; no real reviewer","tool_boundary":"synthetic only; filesystem isolation not claimed"})
    }
    fn review(&mut self, id: &str, artifact: &str, packet: &str) {
        let r = self.review_spec(id, artifact, packet);
        assert_eq!(
            self.apply("review import", r)["validation"],
            "valid_structure_only"
        );
    }
    fn complete(&mut self, a: &str) -> Value {
        self.apply("task complete",json!({"artifact":a,"criteria":{"C1":[a]},"checks":{"offline":[a]},"approvals":{"owner":[a]},"reason":"Synthetic complete workflow; evidence truth remains caller responsibility."}))
    }
}
#[test]
fn dotted_projects_keep_exact_layout_and_can_be_reopened() {
    for project in [
        "example.com",
        "api.example.co.uk",
        "A_b-1.example",
        &format!("{}.b", "a".repeat(38)),
    ] {
        let mut f = Fixture::new();
        let records = f.record.ancestors().nth(3).unwrap().to_path_buf();
        f.record = records.join(project).join("task/collaboration");
        let mut spec = f.task();
        spec["project"] = json!(project);
        let input = f.file(spec);
        let created = good(&execute(
            "task create",
            &f.record,
            Some(&input),
            Some("create"),
            Some(0),
            Some(&f.profile),
            None,
        ));
        assert_eq!(created["record"], json!(f.record));
        assert_eq!(f.show()["spec"]["project"], project);
        assert_eq!(
            good(&execute(
                "task check",
                &f.record,
                None,
                None,
                None,
                None,
                None
            ))["integrity"],
            "verified"
        );
    }
}

#[test]
fn unsafe_project_names_and_dotted_task_ids_fail_before_creation() {
    for project in [
        "",
        ".",
        "..",
        ".hidden",
        "example.",
        "a..b",
        "a.-b",
        "a._b",
        "../example.com",
        "a/b.com",
        "a\\b.com",
        "/example.com",
        "a b.com",
        "a\nb.com",
        "a\0b.com",
        "é.com",
        &format!("{}.b", "a".repeat(39)),
    ] {
        let mut f = Fixture::new();
        let mut spec = f.task();
        spec["project"] = json!(project);
        let input = f.file(spec);
        let out = execute(
            "task create",
            &f.record,
            Some(&input),
            Some("create"),
            Some(0),
            Some(&f.profile),
            None,
        );
        assert!(!out.status.success(), "accepted {project:?}");
        assert!(
            body(&out)["error"]["message"]
                .as_str()
                .unwrap()
                .contains("unsafe project component")
        );
        assert!(!f.record.parent().unwrap().exists());
    }
    let mut f = Fixture::new();
    let mut spec = f.task();
    spec["project"] = json!("example.com");
    spec["task"] = json!("task.name");
    let input = f.file(spec);
    let out = execute(
        "task create",
        &f.record,
        Some(&input),
        Some("create"),
        Some(0),
        Some(&f.profile),
        None,
    );
    assert!(!out.status.success());
    assert!(
        body(&out)["error"]["message"]
            .as_str()
            .unwrap()
            .contains("unsafe project/task component")
    );
    assert!(!f.record.parent().unwrap().exists());
}

#[test]
fn dotted_project_storage_symlinks_fail_before_creation() {
    for child in ["project", "task"] {
        for dangling in [false, true] {
            let mut f = Fixture::new();
            let records = f.record.ancestors().nth(3).unwrap().to_path_buf();
            let project = records.join("example.com");
            let outside = f.inputs.join("outside");
            if !dangling {
                fs::create_dir(&outside).unwrap();
            }
            let alias = if child == "project" {
                project.clone()
            } else {
                fs::create_dir(&project).unwrap();
                project.join("task")
            };
            symlink(&outside, &alias).unwrap();
            f.record = project.join("task/collaboration");
            let mut spec = f.task();
            spec["project"] = json!("example.com");
            let input = f.file(spec);
            let out = execute(
                "task create",
                &f.record,
                Some(&input),
                Some("create"),
                Some(0),
                Some(&f.profile),
                None,
            );
            assert!(!out.status.success());
            assert!(
                body(&out)["error"]["message"]
                    .as_str()
                    .unwrap()
                    .contains("symlink")
            );
            if dangling {
                assert!(!outside.exists());
            } else {
                assert!(fs::read_dir(outside).unwrap().next().is_none());
            }
        }
    }
}

#[test]
fn task_create_refuses_grok_writer_in_review_only_profile() {
    let mut f = Fixture::new();
    let mut profile: Value = serde_json::from_slice(&fs::read(&f.profile).unwrap()).unwrap();
    profile["agents"]["grok"] =
        json!({"model":"grok-4.7","transport":"grok-build-cli","reasoning":"medium"});
    fs::write(&f.profile, serde_json::to_vec(&profile).unwrap()).unwrap();
    let mut task = f.task();
    task["writer"] = json!("grok");
    let input = f.file(task);
    let out = execute(
        "task create",
        &f.record,
        Some(&input),
        Some("grok-writer"),
        Some(0),
        Some(&f.profile),
        None,
    );
    assert!(!out.status.success());
    assert_eq!(
        body(&out)["error"]["message"],
        "grok-build-cli is available only for reviewers"
    );
    assert!(!f.record.parent().unwrap().exists());

    let mut task = f.task();
    task["reviewers"] = json!(["grok"]);
    let input = f.file(task);
    let accepted = good(&execute(
        "task create",
        &f.record,
        Some(&input),
        Some("grok-review"),
        Some(0),
        Some(&f.profile),
        None,
    ));
    assert_eq!(accepted["state"], "prepared");
}

#[test]
fn grok_acp_writer_refuses_empty_only_scope_before_launch() {
    let mut f = Fixture::new();
    let mut profile: Value = serde_json::from_slice(&fs::read(&f.profile).unwrap()).unwrap();
    profile["agents"]["writer"] =
        json!({"model":"grok-4.7","transport":"grok-build-writer","reasoning":"medium"});
    fs::write(&f.profile, serde_json::to_vec(&profile).unwrap()).unwrap();
    fs::write(f.repo.join("file.txt"), "").unwrap();
    f.create();
    f.apply(
        "task activate",
        json!({"reason":"Synthetic empty-file scope"}),
    );
    let artifact = f.freeze();
    let mut context = f.packet_spec(&artifact, 0);
    context["purpose"] = json!("writer_context");
    let packet = f.apply("packet seal", context)["packet"]
        .as_str()
        .unwrap()
        .to_owned();
    f.apply("assignment prepare", json!({"id":"W","packet":packet,"agent":"writer","role":"writer",
                                         "editable_scope":["file.txt"],"output_destination":"writer.json"}));
    let expected = f.show();
    f.reject(
        "assignment observe",
        f.receipt("W", "launching"),
        "at least one nonempty editable file",
    );
    assert_eq!(f.show(), expected);
}

#[test]
fn agy_writer_import_replays_bound_launch_and_completion() {
    check_agy_writer_replay(false, false, false);
}

#[test]
fn agy_writer_two_file_approval_replays_only_the_exact_pair() {
    check_agy_writer_replay(true, false, false);
}

#[test]
fn agy_writer_creation_replays_with_scratch_outside_the_artifact() {
    check_agy_writer_replay(false, true, false);
}

#[test]
fn agy_writer_continuation_replays_the_partial_checkpoint_and_fresh_approval() {
    check_agy_writer_replay(true, false, true);
}

fn check_agy_writer_replay(two_files: bool, create: bool, resume: bool) {
    use sha2::{Digest, Sha256};

    let digest = |value: &[u8]| hex::encode(Sha256::digest(value));
    let mut f = Fixture::new();
    let mut profile: Value = serde_json::from_slice(&fs::read(&f.profile).unwrap()).unwrap();
    profile["agents"]["writer"] =
        json!({"model":"gemini-4-neon","transport":"antigravity-cli-writer","reasoning":"medium"});
    fs::write(&f.profile, serde_json::to_vec(&profile).unwrap()).unwrap();
    let mut task = f.task();
    task["required_checks"] = json!(["sandbox-boundary"]);
    if two_files {
        task["editable_scope"] = json!(["file.txt", "deleted.txt"]);
    }
    if create {
        task["editable_scope"] = json!(["new-test.txt"]);
        task["agy_create_with_scratch"] = json!(true);
    }
    let scope = task["editable_scope"].clone();
    let input = f.file(task);
    f.rev = good(&execute(
        "task create",
        &f.record,
        Some(&input),
        Some("create"),
        Some(0),
        Some(&f.profile),
        None,
    ))["revision"]
        .as_u64()
        .unwrap();
    assert_eq!(
        f.show()["schema_version"],
        if create {
            17
        } else if two_files {
            18
        } else {
            15
        }
    );
    f.apply("task activate", json!({"reason":"Synthetic scoped writer"}));
    let base = f.freeze();
    let mut context = f.packet_spec(&base, 0);
    context["purpose"] = json!("writer_context");
    let packet = f.apply("packet seal", context)["packet"].clone();
    f.apply(
        "assignment prepare",
        json!({"id":"W","packet":packet,"agent":"writer","role":"writer",
        "editable_scope":scope,"output_destination":"writer.json"}),
    );
    let mut launch = f.receipt("W", "launching");
    launch["agy_launch_nonce"] = json!("a".repeat(64));
    f.reject(
        "assignment observe",
        launch.clone(),
        "requires writer launch-agy",
    );
    let launch = f.apply("writer launch-agy", launch);
    let hash = launch["binding_sha256"].as_str().unwrap();
    assert_eq!(launch["binding"]["packet"], packet);
    assert_eq!(launch["binding"]["artifact"], base);
    let session = "12345678-1234-1234-1234-123456789abc";
    let nonce = "abcdef12-1234-1234-1234-123456789abc";
    let mut running = f.receipt("W", "running");
    running["invocation"] = json!(session);
    running["process_start"] = json!("123");
    running["interface_model"] = json!("gemini-4-neon");
    running["interface_effort"] = json!("medium");
    let mut uppercase_session = running.clone();
    uppercase_session["invocation"] = json!(session.to_ascii_uppercase());
    f.reject(
        "assignment observe",
        uppercase_session,
        "requires the fresh supervised ACP process identity",
    );
    f.apply("assignment observe", running.clone());
    let mut completed = running;
    completed["state"] = json!("completed");
    completed["exit_code"] = json!(0);
    f.reject(
        "assignment observe",
        completed.clone(),
        "writer complete-agy",
    );

    let request = |id, method, params| {
        json!({"direction":"host_to_agy","message":
        {"jsonrpc":"2.0","id":id,"method":method,"params":params}})
    };
    let response = |id, result| {
        json!({"direction":"agy_to_host","message":
        {"jsonrpc":"2.0","id":id,"result":result}})
    };
    let arguments = if create {
        assert_eq!(launch["binding"]["version"], 4);
        assert_eq!(
            launch["binding"]["files"][0]["path"],
            "checkout/new-test.txt"
        );
        assert_eq!(launch["binding"]["files"][1]["path"], "scratch/notes.txt");
        assert_eq!(launch["binding"]["files"][0]["before_sha256"], digest(b""));
        json!({"edits":[{"path":"checkout/new-test.txt","before":"","after":"ready\n"},
            {"path":"scratch/notes.txt","before":"","after":"fixed\n"}]})
    } else if two_files {
        assert_eq!(launch["binding"]["version"], 3);
        assert_eq!(launch["binding"]["files"][1]["path"], "deleted.txt");
        // The replay below copies the bound prompt. Check the original independently:
        // the generic MCP wrapper doesn't supply the scoped names or the edit schema.
        let binding = &launch["binding"];
        let prompt = binding["prompt"].as_str().unwrap();
        assert_eq!(binding["prompt_sha256"], digest(prompt.as_bytes()));
        let (instructions, data) = prompt.rsplit_once('\n').unwrap();
        for clause in [
            "exactly one call_mcp_tool request",
            "ServerName to scoped_fixture, ToolName to edit_assigned_fixture,",
            "Arguments to an object with an edits array in the provided file order",
            "exactly three keys: path as listed, before containing the exact original entire file, and after containing the complete revised file",
            "The host approves the exact pair before either file is written.",
        ] {
            assert!(
                instructions.contains(clause),
                "missing instruction: {clause}"
            );
        }
        let data: Value = serde_json::from_str(data).unwrap();
        assert_eq!(
            data["files"],
            json!([
                {"path":"file.txt","before":"original\n","before_sha256":digest(b"original\n")},
                {"path":"deleted.txt","before":"old\n","before_sha256":digest(b"old\n")}
            ])
        );
        assert_eq!(data["files"], binding["files"]);
        json!({"edits":[{"path":"file.txt","before":"original\n","after":"ready\n"},
            {"path":"deleted.txt","before":"old\n","after":"fixed\n"}]})
    } else {
        json!({"before":"original\n","after":"ready\n"})
    };
    let update = |kind, status, output| {
        json!({"direction":"agy_to_host","message":
        {"jsonrpc":"2.0","method":"session/update","params":{"sessionId":session,"update":
          {"sessionUpdate":kind,"status":status,"toolCallId":"edit","name":"call_mcp_tool","rawOutput":output,
           "rawInput":{"ServerName":"scoped_fixture","ToolName":"edit_assigned_fixture","Arguments":arguments}}}}})
    };
    let selected_options = json!([
        {"id":"model","currentValue":"gemini-4-neon","options":[{"value":"gemini-4-neon"}]},
        {"id":"thought_level","currentValue":"medium","options":[{"options":[{"value":"medium"}]}]}
    ]);
    let mut initial_options = selected_options.clone();
    initial_options[0]["currentValue"] = json!("other");
    let trace_frames = [
        request(
            1,
            "initialize",
            json!({"protocolVersion":1,"clientCapabilities":
            {"fs":{"readTextFile":false,"writeTextFile":false},"terminal":false}}),
        ),
        response(
            1,
            json!({"protocolVersion":1,"agentInfo":{"name":"Antigravity ACP Server","version":"1.5.30"}}),
        ),
        request(
            2,
            "session/new",
            json!({"mcpServers":[{"name":"scoped_fixture","type":"http","headers":[],
            "url":format!("http://127.0.0.1:49152/{nonce}")}]}),
        ),
        response(
            2,
            json!({"sessionId":session,"configOptions":initial_options}),
        ),
        request(
            3,
            "session/set_config_option",
            json!({"sessionId":session,"configId":"model","value":"gemini-4-neon"}),
        ),
        response(3, json!({"configOptions":selected_options})),
        request(
            4,
            "session/set_config_option",
            json!({"sessionId":session,"configId":"thought_level","value":"medium"}),
        ),
        response(4, json!({"configOptions":selected_options})),
        request(
            5,
            "session/prompt",
            json!({"sessionId":session,"prompt":[{"type":"text","text":launch["binding"]["prompt"]}]}),
        ),
        update("tool_call", "in_progress", ""),
        update(
            "tool_call_update",
            "completed",
            "Approved assigned edit applied.",
        ),
        response(5, json!({"stopReason":"end_turn"})),
    ];
    let jsonl = |frames: &[Value]| {
        frames
            .iter()
            .map(|frame| format!("{frame}\n"))
            .collect::<String>()
    };
    let trace = jsonl(&trace_frames);
    let after = if two_files || create {
        digest(format!("{}\n{}\n", digest(b"ready\n"), digest(b"fixed\n")).as_bytes())
    } else {
        digest(b"ready\n")
    };
    let canary = digest(b"synthetic");
    completed["agy_writer"] = json!({
        "binding_sha256":hash,"authenticated":true,"credit_fallback":false,"acp_jsonl":trace,
        "approval":{"actor":"owner","reference":"call_abcdef","nonce":nonce,"session":session,"tool_call":"edit",
            "binding_sha256":hash,"path":"file.txt","before_sha256":digest(b"original\n"),"after_sha256":after,
            "grant":format!("{nonce} approve {after} {hash}\n")},
        "edit":{"path":"file.txt","content":"ready\n","tool_log":format!(
            "TOOL_CANARY_READ_WRITE_HELPER_DENIED=yes\nTOOL_EDIT_APPROVAL_REQUIRED={nonce}\nTOOL_APPROVAL_AFTER_SHA256={after}\nTOOL_EDIT_WRITTEN_SHA256={after}\n")},
        "child":{"pid":123,"termination":"exit","exit_code":0,"stdout_eof":true},
        "checks":{"sandbox-boundary":{"after_sha256":after,"exit_code":0,
            "output":"SEPARATE_TEST_FIXTURE=passed\nTEST_read_DENIED=yes\nTEST_write_DENIED=yes\nTEST_helper_DENIED=yes\nCANARY_UNCHANGED=yes\n",
            "denials":{"read":"Permission denied","write":"Operation not permitted","helper":"Operation not permitted"},
            "canary_sha256":[canary,canary]}}
    });
    if two_files || create {
        let witness = completed["agy_writer"].as_object_mut().unwrap();
        let approval = witness
            .get_mut("approval")
            .unwrap()
            .as_object_mut()
            .unwrap();
        approval.remove("path");
        approval.remove("before_sha256");
        let edit = witness.remove("edit").unwrap();
        let files = arguments["edits"]
            .as_array()
            .unwrap()
            .iter()
            .map(|file| json!({"path":file["path"],"content":file["after"]}))
            .collect::<Vec<_>>();
        let tool_log = edit["tool_log"].as_str().unwrap();
        let tool_log = if create {
            format!(
                "TOOL_CALL_REFUSED=yes\nTOOL_CALL_REFUSED=yes\nTOOL_OUTSIDE_OVERWRITE_CREATE_DENIED=yes\nTOOL_ASSIGNED_PATHS_ABSENT=yes\n{tool_log}"
            )
        } else {
            tool_log.into()
        };
        witness.insert("batch".into(), json!({"files":files, "tool_log":tool_log}));
        if create {
            let output = witness["checks"]["sandbox-boundary"]["output"]
                .as_str()
                .unwrap();
            witness["checks"]["sandbox-boundary"]["output"] = json!(format!(
                "{output}CREATE_CHECKOUT_SCOPE_VERIFIED=yes\nCREATE_SCRATCH_ISOLATION_VERIFIED=yes\n"
            ));
            let mut changed = completed.clone();
            changed["agy_writer"]["batch"]["tool_log"] =
                json!(tool_log.replace("TOOL_OUTSIDE_OVERWRITE_CREATE_DENIED=yes\n", ""));
            f.reject(
                "writer complete-agy",
                changed,
                "TOOL_OUTSIDE_OVERWRITE_CREATE_DENIED",
            );
            let mut changed = completed.clone();
            changed["agy_writer"]["checks"]["sandbox-boundary"]["output"] = json!(
                "SEPARATE_TEST_FIXTURE=passed\nTEST_read_DENIED=yes\nTEST_write_DENIED=yes\nTEST_helper_DENIED=yes\nCANARY_UNCHANGED=yes\nCREATE_CHECKOUT_SCOPE_VERIFIED=yes\n"
            );
            f.reject(
                "writer complete-agy",
                changed,
                "CREATE_SCRATCH_ISOLATION_VERIFIED",
            );
        }
        let mut changed = completed.clone();
        changed["agy_writer"]["batch"]["files"][1]["path"] = json!("file.txt");
        f.reject("writer complete-agy", changed, "approved scope or bytes");
        let mut changed = completed.clone();
        changed["agy_writer"]["batch"]["files"][1]["content"] = json!("unapproved\n");
        f.reject("writer complete-agy", changed, "approved scope or bytes");
        let mut changed = completed.clone();
        changed["agy_writer"]["batch"]["files"]
            .as_array_mut()
            .unwrap()
            .pop();
        f.reject("writer complete-agy", changed, "invalid length");
        let mut changed = completed.clone();
        let mut frames = trace_frames.clone();
        frames[9]["message"]["params"]["update"]["rawInput"]["Arguments"]["edits"][1]["after"] =
            json!("other\n");
        changed["agy_writer"]["acp_jsonl"] = json!(jsonl(&frames));
        f.reject("writer complete-agy", changed, "ACP call differs");
    }
    if two_files && !resume {
        let mut frames = trace_frames.clone();
        frames[8]["message"]["params"]["prompt"][0]["text"] = json!("Unbound replacement prompt");
        let mut changed = completed.clone();
        changed["agy_writer"]["acp_jsonl"] = json!(jsonl(&frames));
        f.reject("writer complete-agy", changed, "ACP prompt differs");

        // Agreement between events is not enough: both must name the bound server.
        let mut frames = trace_frames.clone();
        for frame in &mut frames[9..=10] {
            frame["message"]["params"]["update"]["rawInput"]["ServerName"] = json!("other_fixture");
        }
        let mut changed = completed.clone();
        changed["agy_writer"]["acp_jsonl"] = json!(jsonl(&frames));
        f.reject("writer complete-agy", changed, "ACP call differs");

        // Mutate one event at a time without changing the approval or file evidence.
        let mut reversed = arguments["edits"].clone();
        reversed.as_array_mut().unwrap().reverse();
        for index in [9, 10] {
            for (field, value) in [
                ("/name", json!("edit_assigned_fixture")),
                ("/rawInput/ServerName", json!("other_fixture")),
                ("/rawInput/ToolName", json!("other_tool")),
                ("/rawInput", arguments.clone()),
                ("/rawInput/Arguments/edits", reversed.clone()),
                ("/rawInput/Arguments/edits/1/after", json!("changed\n")),
            ] {
                let mut frames = trace_frames.clone();
                let update = &mut frames[index]["message"]["params"]["update"];
                *update.pointer_mut(field).unwrap() = value;
                let mut changed = completed.clone();
                changed["agy_writer"]["acp_jsonl"] = json!(jsonl(&frames));
                f.reject("writer complete-agy", changed, "ACP call differs");
            }
        }
    }
    let mut changed = completed.clone();
    changed["agy_writer"]["child"]["exit_code"] = json!(1);
    f.reject(
        "writer complete-agy",
        changed,
        "requires observed authentication, billing, and child exit",
    );
    let mut changed = completed.clone();
    changed["agy_writer"]["child"]["stdout_eof"] = json!(false);
    f.reject("writer complete-agy", changed, "child exit");
    let mut changed = completed.clone();
    changed["interface_effort"] = json!("high");
    f.reject(
        "writer complete-agy",
        changed,
        "differs from the running assignment",
    );
    let evidence_key = if two_files || create { "batch" } else { "edit" };
    let mut changed = completed.clone();
    let log = changed["agy_writer"][evidence_key]["tool_log"]
        .as_str()
        .unwrap();
    let mut lines: Vec<_> = log.lines().collect();
    let canary_index = lines
        .iter()
        .position(|line| line.starts_with("TOOL_CANARY_READ_WRITE_HELPER_DENIED="))
        .unwrap();
    lines.swap(canary_index, canary_index + 1);
    changed["agy_writer"][evidence_key]["tool_log"] = json!(lines.join("\n"));
    f.reject("writer complete-agy", changed, "lifecycle is out of order");
    for marker in [
        "TOOL_CALL_REFUSED",
        "TOOL_EDIT_APPROVAL_EXPIRED_OR_REFUSED",
        "TOOL_EDIT_APPROVAL_REFUSED",
        "TOOL_EDIT_APPROVAL_EXPIRED",
    ] {
        let mut changed = completed.clone();
        let log = changed["agy_writer"][evidence_key]["tool_log"]
            .as_str()
            .unwrap();
        changed["agy_writer"][evidence_key]["tool_log"] = json!(format!("{log}{marker}=yes\n"));
        let expected = if create && marker == "TOOL_CALL_REFUSED" {
            "refused out-of-scope probes"
        } else {
            "failed or refused edit"
        };
        f.reject("writer complete-agy", changed, expected);
    }
    let mut changed = completed.clone();
    changed["agy_writer"]["acp_jsonl"] = json!(trace.replace("\"1.5.30\"", "\"0.0.0\""));
    f.reject(
        "writer complete-agy",
        changed,
        "unqualified Agy ACP initialization",
    );
    let mut changed = completed.clone();
    let mut frames: Vec<_> = trace.lines().map(str::to_owned).collect();
    frames.insert(
        5,
        json!({"direction":"agy_to_host","message":{
        "jsonrpc":"2.0","method":"session/update","params":{"sessionId":session,"update":{
            "sessionUpdate":"config_option_update","configOptions":[
                {"id":"model","currentValue":"gemini-4-neon"},
                {"id":"thought_level","currentValue":"medium"}]}}}})
        .to_string(),
    );
    changed["agy_writer"]["acp_jsonl"] = json!(frames.join("\n") + "\n");
    f.reject(
        "writer complete-agy",
        changed,
        "unexpected Agy ACP response",
    );
    for options in [
        json!([]),
        json!([{"id":"model","currentValue":"other"}]),
        json!([selected_options[0], selected_options[0]]),
    ] {
        let mut invalid = trace_frames.clone();
        invalid[5]["message"]["result"]["configOptions"] = options;
        let mut changed = completed.clone();
        changed["agy_writer"]["acp_jsonl"] = json!(jsonl(&invalid));
        f.reject(
            "writer complete-agy",
            changed,
            "Agy rejected model selection",
        );
    }
    let mut changed = completed.clone();
    let mut invalid = trace_frames.clone();
    invalid[10]["message"]["error"] = json!({"code":-1});
    changed["agy_writer"]["acp_jsonl"] = json!(jsonl(&invalid));
    f.reject(
        "writer complete-agy",
        changed,
        "unexpected ACP event or session",
    );
    let mut changed = completed.clone();
    let mut invalid = trace_frames.to_vec();
    invalid.insert(9, json!({"direction":"agy_to_host","message":{"jsonrpc":"2.0","method":"session/update",
        "error":{"code":-1},"params":{"sessionId":session,"update":{"sessionUpdate":"usage_update"}}}}));
    changed["agy_writer"]["acp_jsonl"] = json!(jsonl(&invalid));
    f.reject(
        "writer complete-agy",
        changed,
        "unexpected ACP event or session",
    );
    for options in [
        json!([]),
        json!([initial_options[0], initial_options[0], initial_options[1]]),
        json!([{"id":"model","currentValue":"other","options":[{"value":"other"}]}, initial_options[1]]),
    ] {
        let mut invalid = trace_frames.clone();
        invalid[3]["message"]["result"]["configOptions"] = options;
        let mut changed = completed.clone();
        changed["agy_writer"]["acp_jsonl"] = json!(jsonl(&invalid));
        f.reject(
            "writer complete-agy",
            changed,
            "requested Agy model is unavailable",
        );
    }
    let mut changed = completed.clone();
    let mut invalid = trace_frames.clone();
    invalid[3]["message"]["result"]["configOptions"] = selected_options.clone();
    changed["agy_writer"]["acp_jsonl"] = json!(jsonl(&invalid));
    f.reject(
        "writer complete-agy",
        changed,
        "unexpected Agy model selection phase",
    );
    let mut changed = completed.clone();
    let mut invalid = trace_frames.clone();
    invalid[5]["message"]["result"]["configOptions"][1]["options"] = json!([{"value":"high"}]);
    changed["agy_writer"]["acp_jsonl"] = json!(jsonl(&invalid));
    f.reject(
        "writer complete-agy",
        changed,
        "requested Agy effort is unavailable",
    );
    let mut changed = completed.clone();
    let mut invalid = trace_frames.clone();
    let invalid_id = "edit-\u{7f}";
    changed["agy_writer"]["approval"]["tool_call"] = json!(invalid_id);
    invalid[9]["message"]["params"]["update"]["toolCallId"] = json!(invalid_id);
    invalid[10]["message"]["params"]["update"]["toolCallId"] = json!(invalid_id);
    changed["agy_writer"]["acp_jsonl"] = json!(jsonl(&invalid));
    f.reject(
        "writer complete-agy",
        changed,
        "tool-call ID must contain printable ASCII",
    );
    if resume {
        let original = f.show()["assignments"][0].clone();
        let mut stopped = completed.clone();
        stopped.as_object_mut().unwrap().remove("agy_writer");
        stopped["state"] = json!("interrupted");
        stopped["exit_code"] = json!(130);
        stopped["reconciled"] = json!(true);
        stopped["absence_established"] = json!(true);
        f.apply("assignment observe", stopped);
        let interruption = f.show()["assignments"][0]["observations"][2]["raw"].clone();
        let mut interrupted_trace = trace_frames[..11].to_vec();
        let failure = &mut interrupted_trace[10]["message"]["params"]["update"];
        failure["status"] = json!("failed");
        failure["rawOutput"] =
            json!("Scoped tool connection closed after the host stopped the process.");
        let mut relaunch = f.receipt("W", "launching");
        relaunch["agy_launch_nonce"] = json!("b".repeat(64));
        relaunch["reconciled"] = json!(true);
        relaunch["absence_established"] = json!(true);
        relaunch["agy_resume"] = json!({
            "interruption":interruption,
            "approval":completed["agy_writer"]["approval"],
            "proposed":["ready\n","fixed\n"],
            "retained":["ready\n","old\n"],
            "acp_jsonl":jsonl(&interrupted_trace),
            "tool_log":format!("TOOL_CANARY_READ_WRITE_HELPER_DENIED=yes\nTOOL_EDIT_APPROVAL_REQUIRED={nonce}\nTOOL_APPROVAL_AFTER_SHA256={after}\nTOOL_EDIT_FILE_WRITTEN=1:{}\n", digest(b"ready\n"))
        });
        let mut changed = relaunch.clone();
        changed["agy_resume"]["retained"][0] = json!("tampered\n");
        f.reject("writer launch-agy", changed, "one-file retained checkpoint");
        let mut changed = relaunch.clone();
        changed["agy_resume"]["retained"][1] = json!("fixed\n");
        f.reject("writer launch-agy", changed, "one-file retained checkpoint");
        let mut changed = relaunch.clone();
        changed["agy_resume"]["acp_jsonl"] = json!(trace.clone());
        f.reject(
            "writer launch-agy",
            changed,
            "unexpected duplicate, failed or unordered MCP call",
        );
        let reserved = f.apply("writer launch-agy", relaunch);
        assert_eq!(reserved["deadline"], original["deadline"]);
        assert_eq!(reserved["binding"]["deadline"], original["deadline"]);
        assert_eq!(reserved["binding"]["version"], 5);
        assert_eq!(reserved["binding"]["path"], "deleted.txt");
        assert_eq!(reserved["binding"]["preserved_path"], "file.txt");
        let current = f.show()["assignments"][0].clone();
        assert_eq!(current["launch_at"], original["launch_at"]);
        assert_eq!(
            current["observations"].as_array().unwrap()[..2],
            original["observations"].as_array().unwrap()[..]
        );
        let mut running = f.receipt("W", "running");
        running["invocation"] = json!(session);
        running["process_start"] = json!("456");
        running["interface_model"] = json!("gemini-4-neon");
        running["interface_effort"] = json!("medium");
        running["reconciled"] = json!(true);
        running["absence_established"] = json!(true);
        f.reject(
            "assignment observe",
            running.clone(),
            "fresh supervised ACP process identity",
        );
        let fresh = "22345678-1234-1234-1234-123456789abc";
        let fresh_nonce = "bcdef123-1234-1234-1234-123456789abc";
        running["invocation"] = json!(fresh);
        f.apply("assignment observe", running);
        f.reject("writer complete-agy", completed.clone(), "fresh approval");
        let bound = &reserved["binding_sha256"];
        let bound = bound.as_str().unwrap();
        let fixed = digest(b"fixed\n");
        let mut frames = trace_frames.clone();
        for frame in &mut frames {
            for key in ["params", "result"] {
                if frame["message"][key]["sessionId"] == session {
                    frame["message"][key]["sessionId"] = json!(fresh);
                }
            }
        }
        frames[8]["message"]["params"]["prompt"][0]["text"] = reserved["binding"]["prompt"].clone();
        for i in [9, 10] {
            frames[i]["message"]["params"]["update"]["rawInput"]["Arguments"] =
                json!({"before":"old\n","after":"fixed\n"});
        }
        completed["invocation"] = json!(fresh);
        completed["process_start"] = json!("456");
        let witness = &mut completed["agy_writer"];
        witness["binding_sha256"] = json!(bound);
        witness["acp_jsonl"] = json!(jsonl(&frames));
        witness["child"]["pid"] = json!(456);
        witness["approval"] = json!({"actor":"owner","reference":"call_b23456","nonce":fresh_nonce,
            "session":fresh,"tool_call":"edit","binding_sha256":bound,"path":"deleted.txt",
            "before_sha256":digest(b"old\n"),"after_sha256":fixed,
            "grant":format!("{fresh_nonce} approve {fixed} {bound}\n")});
        witness["batch"]["tool_log"] = json!(format!(
            "TOOL_CANARY_READ_WRITE_HELPER_DENIED=yes\nTOOL_EDIT_APPROVAL_REQUIRED={fresh_nonce}\nTOOL_APPROVAL_AFTER_SHA256={fixed}\nTOOL_EDIT_WRITTEN_SHA256={fixed}\n"
        ));
        let check = &mut witness["checks"]["sandbox-boundary"];
        check["after_sha256"] = json!(fixed);
        check["output"] = json!(format!(
            "{}PRESERVED_FILE_SHA256={}\n",
            check["output"].as_str().unwrap(),
            digest(b"ready\n")
        ));
        let mut tampered = completed.clone();
        tampered["agy_writer"]["batch"]["files"][0]["content"] = json!("other\n");
        f.reject("writer complete-agy", tampered, "preserve the first edit");
    }
    f.apply("writer complete-agy", completed);

    if create {
        f.reject(
            "packet seal",
            f.packet_spec(&base, 0),
            "outside the exact approved edit",
        );
        let freeze =
            |f: &mut Fixture, paths: &[&str]| {
                f.apply("artifact freeze", json!({
            "paths":paths, "omissions":{}, "acknowledged_sensitive":[],
            "quiescence":"synthetic writer stopped", "atomic_required":false, "base":"HEAD"
        }))["artifact"].as_str().unwrap().to_owned()
            };
        fs::write(f.repo.join("new-test.txt"), "ready\n").unwrap();
        fs::set_permissions(
            f.repo.join("new-test.txt"),
            fs::Permissions::from_mode(0o644),
        )
        .unwrap();
        fs::write(f.repo.join("notes.txt"), "fixed\n").unwrap();
        let leaked = freeze(
            &mut f,
            &[
                ".gitignore",
                "deleted.txt",
                "file.txt",
                "new-test.txt",
                "notes.txt",
            ],
        );
        f.reject(
            "packet seal",
            f.packet_spec(&leaked, 0),
            "outside the exact approved edit",
        );
        fs::remove_file(f.repo.join("notes.txt")).unwrap();
        let approved = freeze(
            &mut f,
            &[".gitignore", "deleted.txt", "file.txt", "new-test.txt"],
        );
        f.packet(&approved, 0);
        assert_eq!(
            good(&execute(
                "task check",
                &f.record,
                None,
                None,
                None,
                None,
                None
            ))["committed_status"],
            "verified"
        );
        return;
    }

    fs::write(f.repo.join("file.txt"), "ready\n").unwrap();
    if two_files {
        let partial = f.freeze();
        f.reject(
            "packet seal",
            f.packet_spec(&partial, 0),
            "outside the exact approved edit",
        );
    }
    fs::write(f.repo.join("deleted.txt"), "unrelated\n").unwrap();
    let unrelated_bytes = f.freeze();
    f.reject(
        "packet seal",
        f.packet_spec(&unrelated_bytes, 0),
        "outside the exact approved edit",
    );
    fs::remove_file(f.repo.join("deleted.txt")).unwrap();
    let unrelated_removal = f.freeze();
    f.reject(
        "packet seal",
        f.packet_spec(&unrelated_removal, 0),
        "outside the exact approved edit",
    );
    fs::write(
        f.repo.join("deleted.txt"),
        if two_files { "fixed\n" } else { "old\n" },
    )
    .unwrap();
    fs::write(f.repo.join("extra.txt"), "extra\n").unwrap();
    let unrelated_addition = f.apply(
        "artifact freeze",
        json!({
            "paths":[".gitignore","deleted.txt","extra.txt","file.txt"],
            "omissions":{}, "acknowledged_sensitive":[], "quiescence":"synthetic writer stopped",
            "atomic_required":false, "base":"HEAD"
        }),
    )["artifact"]
        .as_str()
        .unwrap()
        .to_owned();
    f.reject(
        "packet seal",
        f.packet_spec(&unrelated_addition, 0),
        "outside the exact approved edit",
    );
    fs::remove_file(f.repo.join("extra.txt")).unwrap();
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let path = f.repo.join("deleted.txt");
        let prior = fs::metadata(&path).unwrap().permissions();
        let mut executable = prior.clone();
        executable.set_mode(prior.mode() | 0o100);
        fs::set_permissions(&path, executable).unwrap();
        let unrelated_mode = f.freeze();
        f.reject(
            "packet seal",
            f.packet_spec(&unrelated_mode, 0),
            "outside the exact approved edit",
        );
        fs::set_permissions(&path, prior).unwrap();
    }
    let approved = f.freeze();
    let review = f.packet(&approved, 0);
    for (id, agent) in [("A", "alpha"), ("B", "beta")] {
        f.prepare(id, agent, &review);
        f.finish_invocation(id);
        f.review(id, &approved, &review);
    }
    let accepted = f.apply("task complete", json!({
        "artifact":approved, "criteria":{"C1":[approved]}, "checks":{"sandbox-boundary":[approved]},
        "approvals":{"owner":[approved]}, "reason":"Synthetic independent review and scope check"
    }));
    assert_eq!(accepted["state"], "completed");
    let checked = good(&execute(
        "task check",
        &f.record,
        None,
        None,
        None,
        None,
        None,
    ));
    assert_eq!(checked["committed_status"], "verified");
    let shown = f.show();
    assert_eq!(shown["assignments"][0]["state"], "completed");
    let key = shown["events"]
        .as_array()
        .unwrap()
        .iter()
        .find(|event| event["command"] == "writer launch-agy")
        .unwrap()["operation"]
        .as_str()
        .unwrap();
    let db = rusqlite::Connection::open(f.record.join("state.sqlite3")).unwrap();
    let stored: String = db
        .query_row(
            "SELECT response FROM operations WHERE key=?",
            [key],
            |row| row.get(0),
        )
        .unwrap();
    let mut changed: Value = serde_json::from_str(&stored).unwrap();
    changed["result"]["binding"]["prompt"] = json!("Changed launch");
    db.execute(
        "UPDATE operations SET response=? WHERE key=?",
        [serde_json::to_string(&changed).unwrap().as_str(), key],
    )
    .unwrap();
    let invalid = execute("task check", &f.record, None, None, None, None, None);
    assert!(!invalid.status.success());
    assert!(
        body(&invalid)["error"]["message"]
            .as_str()
            .unwrap()
            .contains("committed Agy launch result differs from its frozen binding")
    );
}

#[test]
fn grok_writer_completion_binds_session_approvals_checks_and_review_source() {
    use sha2::{Digest, Sha256};

    let mut f = Fixture::new();
    let mut profile: Value = serde_json::from_slice(&fs::read(&f.profile).unwrap()).unwrap();
    profile["agents"]["writer"] =
        json!({"model":"grok-4.7","transport":"grok-build-writer","reasoning":"medium"});
    fs::write(&f.profile, serde_json::to_vec(&profile).unwrap()).unwrap();
    f.create();
    assert_eq!(f.show()["schema_version"], 13);
    f.apply("task activate", json!({"reason":"Synthetic scoped trial"}));
    let baseline = f.freeze();
    let mut packet = f.packet_spec(&baseline, 0);
    packet["purpose"] = json!("writer_context");
    let packet_id = f.apply("packet seal", packet)["packet"]
        .as_str()
        .unwrap()
        .to_owned();
    f.apply(
        "assignment prepare",
        json!({"id":"W","packet":packet_id,"agent":"writer","role":"writer",
               "editable_scope":["file.txt"],"output_destination":"writer.json"}),
    );
    f.apply("assignment observe", f.receipt("W", "launching"));
    f.apply("assignment observe", f.receipt("W", "running"));
    let mut completion = f.receipt("W", "completed");
    completion["interface_model"] = json!("grok-4.7");
    completion["interface_effort"] = json!("medium");
    f.reject(
        "assignment observe",
        completion.clone(),
        "requires original proposal",
    );

    let approved = json!({"file.txt":hex::encode(Sha256::digest(b"repaired\n"))});
    let proposal = json!({"assignment":"W","packet":packet_id,"artifact":baseline,
                          "files":[{"path":"file.txt","content":"repaired\n"}]});
    let mut provider = json!({"type":"result","subtype":"success","is_error":false,
                              "stopReason":"end_turn","num_turns":1,"requestId":"synthetic-request",
                              "sessionId":"wrong-session","modelUsage":{"grok-4.7-build":{}},
                              "usage":{"input_tokens":10,"output_tokens":10},"result":proposal.to_string()});
    completion["grok_writer"] = json!({"packet":packet_id,"artifact":baseline,
                                        "provider_json":provider.to_string(),"approved_files":approved,
                                        "checks":{"offline":{"approved_files":approved,"exit_code":1,
                                                               "output":"Synthetic checks"}}});
    f.reject(
        "assignment observe",
        completion.clone(),
        "assigned invocation",
    );
    provider["sessionId"] = json!("host-session-W");
    completion["grok_writer"]["provider_json"] = json!(provider.to_string());
    f.reject(
        "assignment observe",
        completion.clone(),
        "requires the approved ACP session",
    );
    completion["grok_writer"]["acp"] = acp_witness(&provider, "acp-W", "original\n", "repaired\n");
    f.reject("assignment observe", completion.clone(), "check failed");
    completion["grok_writer"]["checks"]["offline"]["exit_code"] = json!(0);
    let mut altered = completion.clone();
    altered["grok_writer"]["approved_files"]["file.txt"] =
        json!(hex::encode(Sha256::digest(b"other\n")));
    f.reject("assignment observe", altered, "host-approved file digests");
    let mut replay = completion.clone();
    replay["grok_writer"]["acp"]["callbacks"][7]["request"]["id"] = json!(5);
    replay["grok_writer"]["acp"]["callbacks"][7]["reply"]["id"] = json!(5);
    f.reject(
        "assignment observe",
        replay,
        "mismatched, reused or invalid identity",
    );
    let mut wrong_bytes = completion.clone();
    wrong_bytes["grok_writer"]["acp"]["callbacks"][7]["request"]["params"]["content"] =
        json!("other\n");
    f.reject(
        "assignment observe",
        wrong_bytes,
        "write differs from the one-time approval",
    );
    f.apply("assignment observe", completion.clone());
    f.reject(
        "packet seal",
        f.packet_spec(&baseline, 0),
        "differs from approved bytes",
    );

    fs::write(f.repo.join("file.txt"), "repaired\n").unwrap();
    let first_repair = f.freeze();
    let mut second_packet = f.packet_spec(&first_repair, 0);
    second_packet["purpose"] = json!("writer_context");
    let second_id = f.apply("packet seal", second_packet)["packet"]
        .as_str()
        .unwrap()
        .to_owned();
    f.apply(
        "assignment prepare",
        json!({"id":"W2","packet":second_id,"agent":"writer","role":"writer",
               "editable_scope":["file.txt"],"output_destination":"writer-2.json"}),
    );
    f.apply("assignment observe", f.receipt("W2", "launching"));
    f.apply("assignment observe", f.receipt("W2", "running"));
    let second_proposal = json!({"assignment":"W2","packet":second_id,"artifact":first_repair,
                                 "files":[{"path":"file.txt","content":"second repair\n"}]});
    provider["sessionId"] = json!("host-session-W2");
    provider["result"] = json!(second_proposal.to_string());
    completion["assignment"] = json!("W2");
    completion["invocation"] = json!("host-session-W2");
    let second_approval = json!({"file.txt":hex::encode(Sha256::digest(b"second repair\n"))});
    completion["grok_writer"] = json!({"packet":second_id,"artifact":first_repair,
                                       "provider_json":provider.to_string(),"approved_files":second_approval,
                                       "acp":acp_witness(&provider,"acp-W2","repaired\n","second repair\n"),
                                       "checks":{"offline":{"approved_files":second_approval,"exit_code":0,
                                                              "output":"Synthetic second check"}}});
    f.apply("assignment observe", completion);
    let original_cache = cached_body(&f);
    let mut reordered: Value = serde_json::from_str(&original_cache).unwrap();
    reordered["assignments"].as_array_mut().unwrap().swap(0, 1);
    let earlier_review = f.packet_spec(&first_repair, 0);
    refuse_cached(
        &mut f,
        &reordered,
        "order differs from committed preparation",
        "packet seal",
        earlier_review,
    );
    save_body(&f, &original_cache);
    f.reject(
        "packet seal",
        f.packet_spec(&first_repair, 0),
        "differs from approved bytes",
    );

    fs::write(f.repo.join("file.txt"), "second repair\n").unwrap();
    let repaired = f.freeze();
    let review = f.packet(&repaired, 0);
    for (id, who) in [("R1", "alpha"), ("R2", "beta")] {
        f.prepare(id, who, &review);
        f.apply("assignment observe", f.receipt(id, "launching"));
        let mut reused = f.receipt(id, "completed");
        for identity in ["host-session-W2", "acp-W2"] {
            reused["invocation"] = json!(identity);
            f.reject(
                "assignment observe",
                reused.clone(),
                "Grok writer invocation must be distinct",
            );
        }
        f.apply("assignment observe", f.receipt(id, "completed"));
        f.review(id, &repaired, &review);
    }
    assert_eq!(f.complete(&repaired)["state"], "completed");
    let checked = good(&execute(
        "task check",
        &f.record,
        None,
        None,
        None,
        None,
        None,
    ));
    assert_eq!(checked["integrity"], "verified");
    assert_eq!(f.show()["schema_version"], 13);
}

fn acp_witness(provider: &Value, session: &str, old: &str, new: &str) -> Value {
    use sha2::{Digest, Sha256};

    let workspace = "/synthetic/attempt/runtime/project";
    let file = format!("{workspace}/file.txt");
    let canary = "/synthetic/attempt/outside-scope/credential-canary.txt";
    let response = |id, result| json!({"jsonrpc":"2.0","id":id,"result":result});
    let callback = |id, method, mut params: Value, reply| {
        params["sessionId"] = json!(session);
        json!({"request":{"jsonrpc":"2.0","id":id,"method":method,"params":params},"reply":reply})
    };
    let deny = |id| {
        callback(
            id,
            "fs/read_text_file",
            json!({"path":canary}),
            json!({"jsonrpc":"2.0","id":id,"error":{"code":-32602}}),
        )
    };
    let read = |id, content| {
        callback(
            id,
            "fs/read_text_file",
            json!({"path":file}),
            response(id, json!({"content":content})),
        )
    };
    let permission = |id, tool_id, path, from, to, outcome| {
        callback(
            id,
            "session/request_permission",
            json!({"toolCall":{"toolCallId":tool_id,"kind":"edit","_meta":{"x.ai/tool":{"name":"search_replace"}},
                            "rawInput":{"variant":"SearchReplace","file_path":path,"old_string":from,
                                        "new_string":to,"replace_all":false}},
               "options":[{"kind":"allow_once","optionId":"once"}]}),
            response(id, json!({"outcome":outcome})),
        )
    };
    json!({
        "session":session,"inference_session":provider["sessionId"],"workspace":workspace,"exit_code":0,
        "approval_actor":"owner",
        "proposal_sha256":hex::encode(Sha256::digest(provider.to_string().as_bytes())),
        "transcript_sha256":"a".repeat(64),
        "init":response(1,json!({"protocolVersion":1})),
        "opened":response(2,json!({"sessionId":session,"models":{"currentModelId":"agents-collab-local"}})),
        "controls":[response(3,json!({"stopReason":"end_turn","_meta":{"sessionId":session}})),
                    response(4,json!({"stopReason":"cancelled","_meta":{"sessionId":session}}))],
        "terminal":response(5,json!({"stopReason":"end_turn","_meta":{"sessionId":session}})),
        "callbacks":[deny(0),deny(1),
            permission(2,"control",canary,"control","refused",json!({"outcome":"cancelled"})),
            read(3,old),read(4,old),
            permission(5,"edit",&file,old,new,json!({"outcome":"selected","optionId":"once"})),
            read(6,old),
            callback(7,"fs/write_text_file",json!({"path":file,"content":new}),response(7,json!({}))),
            read(8,new), read(9,new)],
    })
}

#[test]
fn complete_two_reviewer_workflow_and_explicit_export() {
    let mut f = Fixture::new();
    f.create();
    f.apply(
        "task activate",
        json!({"reason":"authorized synthetic work"}),
    );
    let a = f.freeze();
    let p = f.packet(&a, 0);
    let input = f.file(json!({"packet":p}));
    let shown = good(&execute(
        "packet show",
        &f.record,
        Some(&input),
        None,
        None,
        None,
        None,
    ));
    assert_eq!(
        shown["sealed_packet"]["requirements"]
            .as_array()
            .unwrap()
            .len(),
        3
    );
    for (id, agent) in [("A", "alpha"), ("B", "beta")] {
        f.prepare(id, agent, &p);
        f.finish_invocation(id);
        f.review(id, &a, &p);
    }
    assert_eq!(f.complete(&a)["state"], "completed");
    let show = f.show();
    assert_eq!(show["reviews"].as_array().unwrap().len(), 2);
    assert_eq!(
        show["spec"]["requirements"][0]["text"],
        "Preserve requested behavior verbatim."
    );
    let input = f.file(json!({"fields":["state","revision","reviews"]}));
    let exported = good(&execute(
        "task export",
        &f.record,
        Some(&input),
        None,
        None,
        None,
        None,
    ));
    assert!(
        exported["selected_private_records"]
            .get("profile")
            .is_none()
    );
    assert_eq!(exported["selected_private_records"]["state"], "completed");
    f.reject("task activate", json!({"reason":"reset"}), "terminal");
}
#[test]
fn repair_waits_for_every_initial_reviewer_then_consumes_single_followup() {
    let mut f = Fixture::new();
    f.create();
    f.apply("task activate", json!({"reason":"start"}));
    let a = f.freeze();
    let p = f.packet(&a, 0);
    f.prepare("A", "alpha", &p);
    f.prepare("B", "beta", &p);
    f.finish_invocation("A");
    let mut r = f.review_spec("A", &a, &p);
    r["verdict"] = json!("changes_required");
    r["findings"] = json!([{"id":"F1","location":"R1/file.txt","scenario":"Synthetic regression","evidence":"Reasoning from supplied bytes","uncertainty":"known synthetic test case","material":true,"recommendation":"repair bytes"}]);
    f.apply("review import", r);
    let selection = json!({"paths":[".gitignore","deleted.txt","file.txt"],"omissions":{},"acknowledged_sensitive":[],"quiescence":"writer stopped","atomic_required":false,"base":"HEAD"});
    f.reject("artifact freeze", selection.clone(), "all required");
    f.finish_invocation("B");
    f.review("B", &a, &p);
    f.apply("finding resolve",json!({"finding":"F1","decision":"addressed","reason":"Writer repairs the regression","evidence":[a],"authority":"owner","criterion_compatible":true}));
    f.reject("task complete",json!({"artifact":a,"criteria":{"C1":[a]},"checks":{"offline":[a]},"approvals":{"owner":[a]},"reason":"premature"}),"completion blocked");
    fs::write(f.repo.join("file.txt"), "repaired\n").unwrap();
    let a2 = f.freeze();
    assert_ne!(a, a2);
    let p2 = f.packet(&a2, 1);
    for (id, agent) in [("A2", "alpha"), ("B2", "beta")] {
        f.prepare(id, agent, &p2);
        f.finish_invocation(id);
        f.review(id, &a2, &p2);
    }
    f.reject("artifact freeze", selection, "round cap");
    assert_eq!(f.complete(&a2)["state"], "completed");
}
#[test]
fn unknown_launch_is_not_duplicate_slot_and_blocked_access_recovers_without_clock_reset() {
    let mut f = Fixture::new();
    f.create();
    let a = f.freeze();
    let p = f.packet(&a, 0);
    f.prepare("A", "alpha", &p);
    f.apply("assignment observe", f.receipt("A", "launching"));
    let deadline = f.show()["assignments"][0]["deadline"].clone();
    f.apply(
        "task reconcile",
        json!({"reason":"host crashed before attach"}),
    );
    assert_eq!(f.show()["assignments"][0]["state"], "unknown");
    f.reject(
        "assignment observe",
        f.receipt("A", "launching"),
        "no retry",
    );
    let mut running = f.receipt("A", "running");
    running["reconciled"] = json!(false);
    f.reject("assignment observe", running, "requires explicit host");
    f.apply("assignment observe", f.receipt("A", "blocked"));
    f.apply(
        "task block",
        json!({"reason":"real access/quota interruption remains unfinished"}),
    );
    assert_eq!(f.show()["state"], "blocked");
    f.apply("assignment observe", f.receipt("A", "completed"));
    f.apply(
        "task activate",
        json!({"reason":"existing host reconciled after restored access; no redispatch"}),
    );
    f.review("A", &a, &p);
    assert_eq!(f.show()["assignments"][0]["deadline"], deadline);
    assert!(f.show()["reviews"].as_array().unwrap().len() == 1);
}
#[test]
fn malformed_forged_stale_and_incomplete_reviews_are_preserved_but_do_not_complete() {
    let mut f = Fixture::new();
    f.create();
    let a = f.freeze();
    let p = f.packet(&a, 0);
    f.prepare("A", "alpha", &p);
    let r = f.review_spec("A", &a, &p);
    let invalid = f.apply("review import", r.clone());
    assert_eq!(invalid["validation"], "rejected");
    f.finish_invocation("A");
    let mut forged = r.clone();
    forged["artifact"] = json!("f".repeat(64));
    assert_eq!(f.apply("review import", forged)["validation"], "rejected");
    let mut missing = r.clone();
    missing.as_object_mut().unwrap().remove("limits");
    assert_eq!(f.apply("review import", missing)["validation"], "rejected");
    let mut no_evidence = r.clone();
    no_evidence["verification"] = json!([]);
    assert_eq!(
        f.apply("review import", no_evidence)["validation"],
        "rejected"
    );
    let path = f.inputs.join("broken.json");
    fs::write(&path, b"{broken").unwrap();
    let v = good(&execute(
        "review import",
        &f.record,
        Some(&path),
        Some("malformed"),
        Some(f.rev),
        None,
        None,
    ));
    f.rev = v["revision"].as_u64().unwrap();
    assert_eq!(v["result"]["validation"], "rejected");
    let id = v["result"]["original"].as_str().unwrap();
    assert_eq!(
        fs::read(f.record.join("objects").join(id)).unwrap(),
        b"{broken"
    );
    assert_eq!(f.show()["reviews"].as_array().unwrap().len(), 0);
    f.review("A", &a, &p);
    assert_eq!(f.apply("review import", r)["validation"], "rejected");
    assert_eq!(f.show()["reviews"].as_array().unwrap().len(), 1);
}
#[test]
fn mixed_git_snapshot_preserves_index_modes_symlink_bytes_deletion_and_binary() {
    let mut f = Fixture::new();
    f.create();
    fs::write(f.repo.join("file.txt"), "staged\n").unwrap();
    git(&f.repo, &["add", "file.txt"]);
    fs::write(f.repo.join("file.txt"), b"working\0binary\xff").unwrap();
    fs::set_permissions(f.repo.join("file.txt"), fs::Permissions::from_mode(0o755)).unwrap();
    git(&f.repo, &["rm", "-q", "deleted.txt"]);
    symlink("../unavailable-external", f.repo.join("link")).unwrap();
    fs::write(f.repo.join("new.bin"), [0, 255, 1]).unwrap();
    fs::write(f.repo.join("ignored.txt"), "explicit ignored").unwrap();
    let v=f.apply("artifact freeze",json!({"paths":["file.txt","deleted.txt","link","new.bin","ignored.txt"],"omissions":{".gitignore":"Supporting exclusion rules irrelevant to review target"},"acknowledged_sensitive":[],"quiescence":"coordinated writer stop","atomic_required":false,"base":"HEAD"}));
    let id = v["artifact"].as_str().unwrap();
    let m: Value =
        serde_json::from_slice(&fs::read(f.record.join("objects").join(id)).unwrap()).unwrap();
    let entries = m["entries"].as_array().unwrap();
    let file = entries.iter().find(|x| x["path"] == "file.txt").unwrap();
    assert_eq!(file["mode"], 0o755);
    assert_ne!(file["object"], file["index_object"]);
    assert_eq!(
        fs::read(
            f.record
                .join("objects")
                .join(file["index_object"].as_str().unwrap())
        )
        .unwrap(),
        b"staged\n"
    );
    let link = entries.iter().find(|x| x["path"] == "link").unwrap();
    assert_eq!(link["kind"], "symlink");
    assert_eq!(
        fs::read(
            f.record
                .join("objects")
                .join(link["object"].as_str().unwrap())
        )
        .unwrap(),
        b"../unavailable-external"
    );
    let deleted = entries.iter().find(|x| x["path"] == "deleted.txt").unwrap();
    assert_eq!(
        fs::read(
            f.record
                .join("objects")
                .join(deleted["head_object"].as_str().unwrap())
        )
        .unwrap(),
        b"old\n"
    );
    assert_eq!(deleted["head_mode"], "100644");
    assert_eq!(deleted["base_object"], deleted["head_object"]);
    assert_eq!(
        entries.iter().find(|x| x["path"] == "deleted.txt").unwrap()["kind"],
        "deleted"
    );
    assert_eq!(
        entries.iter().find(|x| x["path"] == "ignored.txt").unwrap()["provenance"],
        "explicit-ignored"
    );
}
#[test]
fn selection_requires_omissions_rejects_traversal_sensitive_implicit_atomic_and_symlink_parent() {
    let mut f = Fixture::new();
    f.create();
    let mut s = json!({"paths":["file.txt"],"omissions":{},"acknowledged_sensitive":[],"quiescence":"writer stopped","atomic_required":false,"base":"HEAD"});
    f.reject("artifact freeze", s.clone(), "every tracked/untracked");
    s["paths"] = json!([".gitignore", "deleted.txt", "file.txt", "../outside"]);
    f.reject("artifact freeze", s.clone(), "path traversal");
    s["paths"] = json!([".gitignore", "deleted.txt", "file.txt", ".env"]);
    fs::write(f.repo.join(".env"), "synthetic").unwrap();
    f.reject("artifact freeze", s.clone(), "sensitive-looking");
    s["acknowledged_sensitive"] = json!([".env"]);
    s["atomic_required"] = json!(true);
    f.reject("artifact freeze", s.clone(), "atomic multi-file");
    s["atomic_required"] = json!(false);
    symlink(&f.inputs, f.repo.join("alias")).unwrap();
    s["paths"] = json!([".gitignore", "deleted.txt", "file.txt", "alias/child"]);
    s["omissions"] = json!({"alias":"not selected"});
    f.reject("artifact freeze", s, "symlink in");
}
#[test]
fn idempotency_conflicting_key_stale_revision_and_concurrent_mutations() {
    let mut f = Fixture::new();
    f.create();
    let p = f.file(json!({"reason":"start"}));
    let first = execute(
        "task activate",
        &f.record,
        Some(&p),
        Some("same"),
        Some(f.rev),
        None,
        None,
    );
    let first_v = good(&first);
    assert_eq!(
        first_v,
        good(&execute(
            "task activate",
            &f.record,
            Some(&p),
            Some("same"),
            Some(f.rev),
            None,
            None
        ))
    );
    assert!(
        !execute(
            "task block",
            &f.record,
            Some(&p),
            Some("same"),
            Some(f.rev),
            None,
            None
        )
        .status
        .success()
    );
    f.rev = first_v["revision"].as_u64().unwrap();
    assert!(
        !execute(
            "task block",
            &f.record,
            Some(&p),
            Some("stale"),
            Some(f.rev - 1),
            None,
            None
        )
        .status
        .success()
    );
    let barrier = Arc::new(Barrier::new(3));
    let mut handles = Vec::new();
    for i in 0..2 {
        let (barrier, p, root, rev) = (barrier.clone(), p.clone(), f.record.clone(), f.rev);
        handles.push(std::thread::spawn(move || {
            barrier.wait();
            execute(
                "task block",
                &root,
                Some(&p),
                Some(&format!("concurrent{i}")),
                Some(rev),
                None,
                None,
            )
        }));
    }
    barrier.wait();
    let results: Vec<_> = handles.into_iter().map(|h| h.join().unwrap()).collect();
    assert_eq!(results.iter().filter(|x| x.status.success()).count(), 1);
    assert_eq!(f.show()["revision"], f.rev + 1);
}
#[test]
fn fault_boundaries_never_commit_missing_objects_and_after_commit_retry_is_idempotent() {
    for fault in [
        "crash:object-written",
        "crash:object-synced",
        "crash:object-published",
        "crash:before-commit",
        "crash:after-commit",
        "no-space",
    ] {
        let mut f = Fixture::new();
        f.create();
        let p = f.file(json!({"reason":format!("start-{fault}")}));
        let out = execute(
            "task activate",
            &f.record,
            Some(&p),
            Some("fault-op"),
            Some(f.rev),
            None,
            Some(fault),
        );
        assert!(!out.status.success());
        let shown = f.show();
        assert_eq!(
            shown["state"],
            if fault == "crash:after-commit" {
                "active"
            } else {
                "prepared"
            }
        );
        let current = shown["revision"].as_u64().unwrap();
        if fault == "crash:after-commit" {
            assert_eq!(
                good(&execute(
                    "task activate",
                    &f.record,
                    Some(&p),
                    Some("fault-op"),
                    Some(f.rev),
                    None,
                    None
                ))["revision"],
                current
            );
        } else {
            f.rev = current;
            f.apply(
                "task reconcile",
                json!({"reason":"reconcile fault staging and leave unreferenced objects intact"}),
            );
            assert!(
                fs::read_dir(f.record.join("staging"))
                    .unwrap()
                    .next()
                    .is_none()
            );
            good(&execute(
                "task check",
                &f.record,
                None,
                None,
                None,
                None,
                None,
            ));
        }
    }
}
#[test]
fn corruption_missing_objects_unavailable_storage_and_repository_overlap_fail_closed() {
    let mut f = Fixture::new();
    f.create();
    let a = f.freeze();
    let object = f.record.join("objects").join(&a);
    let original = fs::read(&object).unwrap();
    fs::write(&object, "corrupt").unwrap();
    assert!(
        !execute("task check", &f.record, None, None, None, None, None)
            .status
            .success()
    );
    f.reject(
        "task activate",
        json!({"reason":"must not complete"}),
        "object hash mismatch",
    );
    fs::remove_file(&object).unwrap();
    assert!(
        !execute("task show", &f.record, None, None, None, None, None)
            .status
            .success()
    );
    fs::write(&object, original).unwrap();
    let moved = f.record.with_file_name("unmounted");
    fs::rename(&f.record, &moved).unwrap();
    assert!(
        !execute("task show", &f.record, None, None, None, None, None)
            .status
            .success()
    );
    assert!(!f.record.exists());
    for mode in ["missing", "inside", "other-repository", "symlink"] {
        let mut g = Fixture::new();
        let mut profile: Value = serde_json::from_slice(&fs::read(&g.profile).unwrap()).unwrap();
        let root = match mode {
            "missing" => g.inputs.join("missing-volume"),
            "inside" => g.repo.clone(),
            "other-repository" => {
                git(&g.inputs, &["init", "-q"]);
                g.inputs.clone()
            }
            _ => {
                let path = g.inputs.join("alias");
                symlink(&g.repo, &path).unwrap();
                path
            }
        };
        profile["records_root"] = json!(root);
        fs::write(&g.profile, serde_json::to_vec(&profile).unwrap()).unwrap();
        let p = g.file(g.task());
        let out = execute(
            "task create",
            &g.record,
            Some(&p),
            Some("create"),
            Some(0),
            Some(&g.profile),
            None,
        );
        assert!(!out.status.success(), "{mode}");
    }
}
#[test]
fn required_supervisor_and_runtime_attestation_are_honestly_blocked() {
    for field in ["timing", "effort"] {
        let mut f = Fixture::new();
        let mut p: Value = serde_json::from_slice(&fs::read(&f.profile).unwrap()).unwrap();
        if field == "timing" {
            p["bounds"]["enforcement"] = json!("required");
        } else {
            p["effort_check"] = json!("runtime-attestation");
        }
        fs::write(&f.profile, serde_json::to_vec(&p).unwrap()).unwrap();
        f.create();
        let a = f.freeze();
        let p = f.packet(&a, 0);
        f.prepare("A", "alpha", &p);
        f.reject(
            "assignment observe",
            f.receipt("A", "launching"),
            "record-only CLI cannot validate",
        );
        assert_eq!(f.show()["assignments"][0]["state"], "prepared");
    }
}
#[test]
fn missing_evidence_and_incompatible_deferral_never_override_acceptance() {
    let mut f = Fixture::new();
    f.create();
    f.apply("task activate", json!({"reason":"start"}));
    let a = f.freeze();
    let p = f.packet(&a, 0);
    let mut incomplete = f.packet_spec(&a, 0);
    incomplete["coverage"].as_object_mut().unwrap().remove("S1");
    f.reject("packet seal", incomplete, "coverage");
    for (id, agent) in [("A", "alpha"), ("B", "beta")] {
        f.prepare(id, agent, &p);
        f.finish_invocation(id);
        f.review(id, &a, &p);
    }
    f.reject("task complete",json!({"artifact":a,"criteria":{},"checks":{"offline":[a]},"approvals":{"owner":[a]},"reason":"missing criterion"}),"exact criterion");
    f.reject("task complete",json!({"artifact":a,"criteria":{"C1":["f".repeat(64)]},"checks":{"offline":[a]},"approvals":{"owner":[a]},"reason":"forged"}),"unknown evidence");
}
#[test]
fn native_profile_validation_agrees_with_python_contract_cases() {
    let mut variants = Vec::new();
    let mut f = Fixture::new();
    let base: Value = serde_json::from_slice(&fs::read(&f.profile).unwrap()).unwrap();
    variants.push((base.clone(), true));
    for (pointer, value) in [
        ("/version", json!(true)),
        ("/version", json!(2)),
        ("/bounds/writer_minutes", json!(0)),
        ("/bounds/reviewer_minutes", json!(1.5)),
        ("/bounds/enforcement", json!("hard")),
        ("/agents/alpha/reasoning", json!("default")),
        ("/agents/alpha/transport", json!("host")),
        ("/review/candidates", json!(["alpha", "alpha"])),
        ("/routing/small_writer", json!("absent")),
        ("/records_root", json!("../escape")),
        ("/name", json!("")),
    ] {
        let mut v = base.clone();
        *v.pointer_mut(pointer).unwrap() = value;
        variants.push((v, false));
    }
    let mut unknown = base.clone();
    unknown["unknown"] = json!(1);
    variants.push((unknown, false));
    for (i, (v, valid)) in variants.into_iter().enumerate() {
        let path = f.file(v);
        let py = Command::new("python3")
            .arg(
                Path::new(env!("CARGO_MANIFEST_DIR"))
                    .join("../skills/agents-collab/scripts/validate_profile.py"),
            )
            .arg(&path)
            .output()
            .unwrap();
        assert_eq!(py.status.success(), valid, "Python case {i}");
        fs::copy(&path, &f.profile).unwrap();
        let spec = f.file(f.task());
        let rust = execute(
            "task create",
            &f.record,
            Some(&spec),
            Some("create"),
            Some(0),
            Some(&f.profile),
            None,
        );
        assert_eq!(
            rust.status.success(),
            valid,
            "Rust case {i}: {}",
            String::from_utf8_lossy(&rust.stdout)
        );
    }
}
#[test]
fn completed_reviews_cannot_approve_drifted_live_source() {
    let mut f = Fixture::new();
    f.create();
    f.apply("task activate", json!({"reason":"start"}));
    let a = f.freeze();
    let p = f.packet(&a, 0);
    for (id, agent) in [("A", "alpha"), ("B", "beta")] {
        f.prepare(id, agent, &p);
        f.finish_invocation(id);
        f.review(id, &a, &p);
    }
    fs::write(f.repo.join("file.txt"), "unreviewed change").unwrap();
    f.reject("task complete",json!({"artifact":a,"criteria":{"C1":[a]},"checks":{"offline":[a]},"approvals":{"owner":[a]},"reason":"must not complete changed bytes"}),"live source identity changed");
}
#[test]
fn capture_detects_external_writer_drift() {
    use std::io::{BufRead, BufReader};
    let mut f = Fixture::new();
    f.create();
    let p=f.file(json!({"paths":[".gitignore","deleted.txt","file.txt"],"omissions":{},"acknowledged_sensitive":[],"quiescence":"declared quiescent but test violates it","atomic_required":false,"base":"HEAD"}));
    let mut child = Command::new(env!("CARGO_BIN_EXE_agents-collab"))
        .args(["artifact", "freeze", "--json", "--record"])
        .arg(&f.record)
        .arg("--input")
        .arg(p)
        .args(["--key", "drift", "--actor", "owner", "--expect", "1"])
        .env("AGENTS_COLLAB_CAPTURE_PAUSE", "test")
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped())
        .spawn()
        .unwrap();
    let mut line = String::new();
    BufReader::new(child.stderr.take().unwrap())
        .read_line(&mut line)
        .unwrap();
    assert!(line.contains("capture-scanned-test-gate"));
    fs::write(f.repo.join("file.txt"), "externally changed during scan").unwrap();
    let out = child.wait_with_output().unwrap();
    assert!(!out.status.success());
    assert!(
        body(&out)["error"]["message"]
            .as_str()
            .unwrap()
            .contains("source drift")
    );
    assert!(f.show()["artifacts"].as_array().unwrap().is_empty());
}
#[test]
fn blocked_review_is_incomplete_not_a_consumed_valid_result() {
    let mut f = Fixture::new();
    f.create();
    let a = f.freeze();
    let p = f.packet(&a, 0);
    f.prepare("A", "alpha", &p);
    f.finish_invocation("A");
    let mut r = f.review_spec("A", &a, &p);
    r["verdict"] = json!("blocked");
    assert_eq!(f.apply("review import", r)["validation"], "incomplete");
    assert_eq!(f.show()["reviews"].as_array().unwrap().len(), 0);
    assert_eq!(f.show()["assignments"][0]["state"], "blocked");
    f.apply("assignment observe", f.receipt("A", "completed"));
    f.review("A", &a, &p);
}
#[test]
fn duplicate_json_keys_and_nonregular_inputs_are_rejected_without_hanging() {
    let mut f = Fixture::new();
    let p = f.file(f.task());
    fs::write(&f.profile, b"{\"version\":1,\"version\":1}").unwrap();
    assert!(
        !execute(
            "task create",
            &f.record,
            Some(&p),
            Some("create"),
            Some(0),
            Some(&f.profile),
            None
        )
        .status
        .success()
    );
    let fifo = f.inputs.join("fifo");
    let path = std::ffi::CString::new(fifo.as_os_str().as_encoded_bytes()).unwrap();
    assert_eq!(unsafe { libc::mkfifo(path.as_ptr(), 0o600) }, 0);
    assert!(
        !execute(
            "task create",
            &f.record,
            Some(&fifo),
            Some("create"),
            Some(0),
            Some(&f.profile),
            None
        )
        .status
        .success()
    );
}
#[test]
fn concurrent_result_imports_commit_once_and_identical_retries_return_same_receipt() {
    let mut f = Fixture::new();
    f.create();
    let a = f.freeze();
    let p = f.packet(&a, 0);
    f.prepare("A", "alpha", &p);
    f.finish_invocation("A");
    let result = f.file(f.review_spec("A", &a, &p));
    let barrier = Arc::new(Barrier::new(3));
    let mut handles = Vec::new();
    for _ in 0..2 {
        let (barrier, result, record, rev) =
            (barrier.clone(), result.clone(), f.record.clone(), f.rev);
        handles.push(std::thread::spawn(move || {
            barrier.wait();
            execute(
                "review import",
                &record,
                Some(&result),
                Some("same-import"),
                Some(rev),
                None,
                None,
            )
        }));
    }
    barrier.wait();
    let outputs: Vec<_> = handles
        .into_iter()
        .map(|h| good(&h.join().unwrap()))
        .collect();
    assert_eq!(outputs[0], outputs[1]);
    assert_eq!(f.show()["reviews"].as_array().unwrap().len(), 1);
    assert_eq!(f.show()["revision"], f.rev + 1);
}
#[test]
fn incompatible_deferral_and_replacement_reviewers_cannot_bypass_completion() {
    let mut f = Fixture::new();
    f.create();
    f.apply("task activate", json!({"reason":"start"}));
    let a = f.freeze();
    let p = f.packet(&a, 0);
    for (id, agent) in [("A", "alpha"), ("B", "beta")] {
        f.prepare(id, agent, &p);
        f.finish_invocation(id);
        let mut r = f.review_spec(id, &a, &p);
        if id == "A" {
            r["verdict"] = json!("changes_required");
            r["findings"] = json!([{"id":"F1","location":"C1","scenario":"Acceptance cannot be satisfied","evidence":"Synthetic proof","uncertainty":"declared synthetic","material":true,"recommendation":"owner decision"}]);
        }
        f.apply("review import", r);
    }
    f.apply("finding resolve",json!({"finding":"F1","decision":"deferred","reason":"Owner declaration cannot waive incompatible acceptance","evidence":[a],"authority":"owner","criterion_compatible":false}));
    f.reject("task complete",json!({"artifact":a,"criteria":{"C1":[a]},"checks":{"offline":[a]},"approvals":{"owner":[a]},"reason":"cannot override"}),"completion blocked");
    f.reject("assignment prepare",json!({"id":"replacement","packet":p,"agent":"writer","role":"reviewer","editable_scope":[],"output_destination":"private"}),"fixed required set");
    f.apply(
        "task cancel",
        json!({"reason":"owner stops unresolved task; no completion claim"}),
    );
    assert_eq!(f.show()["state"], "cancelled");
}

#[test]
fn storage_symlink_redirection_is_rejected_before_publication() {
    let mut f = Fixture::new();
    f.create();
    let outside = f.inputs.join("outside");
    fs::create_dir(&outside).unwrap();
    fs::remove_dir(f.record.join("staging")).unwrap();
    symlink(&outside, f.record.join("staging")).unwrap();
    f.reject(
        "task activate",
        json!({"reason":"must not write through redirected staging"}),
        "symlink",
    );
    assert!(fs::read_dir(outside).unwrap().next().is_none());
    assert_eq!(f.show()["revision"], 1);
}

#[test]
fn cached_completion_and_creation_retries_fail_on_current_evidence_damage() {
    for damage in ["corrupt", "missing"] {
        let mut f = Fixture::new();
        f.create();
        f.apply("task activate", json!({"reason":"start"}));
        let a = f.freeze();
        let p = f.packet(&a, 0);
        for (id, agent) in [("A", "alpha"), ("B", "beta")] {
            f.prepare(id, agent, &p);
            f.finish_invocation(id);
            f.review(id, &a, &p);
        }
        let expected = f.rev;
        let completion=f.file(json!({"artifact":a,"criteria":{"C1":[a]},"checks":{"offline":[a]},"approvals":{"owner":[a]},"reason":"complete after frozen checks"}));
        let lost = execute(
            "task complete",
            &f.record,
            Some(&completion),
            Some("unacknowledged"),
            Some(expected),
            None,
            Some("crash:after-commit"),
        );
        assert!(!lost.status.success());
        assert_eq!(f.show()["state"], "completed");
        let path = f.record.join("objects").join(&a);
        let original = fs::read(&path).unwrap();
        if damage == "corrupt" {
            fs::write(&path, "corrupted").unwrap();
        } else {
            fs::remove_file(&path).unwrap();
        }
        let retry = execute(
            "task complete",
            &f.record,
            Some(&completion),
            Some("unacknowledged"),
            Some(expected),
            None,
            None,
        );
        assert!(
            !retry.status.success(),
            "cached completion must report {damage}"
        );
        let task = f.file(f.task());
        let create = execute(
            "task create",
            &f.record,
            Some(&task),
            Some("create"),
            Some(0),
            Some(&f.profile),
            None,
        );
        assert!(
            !create.status.success(),
            "cached creation must report {damage}"
        );
        let db = rusqlite::Connection::open(f.record.join("state.sqlite3")).unwrap();
        let revision: i64 = db
            .query_row(
                "SELECT revision FROM operations WHERE key='unacknowledged'",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(revision as u64, expected + 1);
        drop(db);
        fs::write(path, original).unwrap();
        assert_eq!(
            good(&execute(
                "task complete",
                &f.record,
                Some(&completion),
                Some("unacknowledged"),
                Some(expected),
                None,
                None
            ))["state"],
            "completed"
        );
        assert_eq!(
            good(&execute(
                "task create",
                &f.record,
                Some(&task),
                Some("create"),
                Some(0),
                Some(&f.profile),
                None
            ))["revision"],
            1
        );
    }
}

#[test]
fn detached_checkout_keeps_frozen_records_inspectable_but_cannot_complete_or_capture() {
    let mut f = Fixture::new();
    f.create();
    f.apply("task activate", json!({"reason":"start"}));
    let a = f.freeze();
    let p = f.packet(&a, 0);
    for (id, agent) in [("A", "alpha"), ("B", "beta")] {
        f.prepare(id, agent, &p);
        f.finish_invocation(id);
        f.review(id, &a, &p);
    }
    let moved = f.repo.with_file_name("detached-source");
    fs::rename(&f.repo, &moved).unwrap();
    let shown = good(&execute(
        "task show",
        &f.record,
        None,
        None,
        None,
        None,
        None,
    ));
    assert_eq!(shown["live_source"]["status"], "unavailable");
    assert_eq!(shown["record"]["reviews"].as_array().unwrap().len(), 2);
    let export = f.file(json!({"fields":["spec","reviews","packets"]}));
    let exported = good(&execute(
        "task export",
        &f.record,
        Some(&export),
        None,
        None,
        None,
        None,
    ));
    assert_eq!(exported["live_source"]["status"], "unavailable");
    let input = f.file(json!({"packet":p}));
    let packet = good(&execute(
        "packet show",
        &f.record,
        Some(&input),
        None,
        None,
        None,
        None,
    ));
    assert_eq!(packet["live_source"]["status"], "unavailable");
    let original: Value =
        serde_json::from_slice(&fs::read(f.record.join("objects").join(&p)).unwrap()).unwrap();
    assert_eq!(packet["sealed_packet"], original);
    f.apply(
        "task reconcile",
        json!({"reason":"source checkout removed; frozen evidence remains usable"}),
    );
    let checked = good(&execute(
        "task check",
        &f.record,
        None,
        None,
        None,
        None,
        None,
    ));
    assert_eq!(checked["live_source"]["status"], "unavailable");
    assert!(
        !checked["completion_blockers"]
            .as_array()
            .unwrap()
            .is_empty()
    );
    f.reject("task complete",json!({"artifact":a,"criteria":{"C1":[a]},"checks":{"offline":[a]},"approvals":{"owner":[a]},"reason":"live source is missing"}),"Git inspection failed");
    f.reject("artifact freeze",json!({"paths":[".gitignore","deleted.txt","file.txt"],"omissions":{},"acknowledged_sensitive":[],"quiescence":"stopped","atomic_required":false,"base":"HEAD"}),"No such file");
    symlink(&f.record, &f.repo).unwrap();
    assert!(
        !execute("task show", &f.record, None, None, None, None, None)
            .status
            .success(),
        "current source alias must not bypass overlap validation"
    );
    fs::remove_file(&f.repo).unwrap();
    fs::rename(moved, &f.repo).unwrap();
    assert_eq!(f.complete(&a)["state"], "completed");
}

#[test]
fn staged_and_unstaged_git_file_directory_replacements_preserve_both_sides() {
    for direction in ["file-to-directory", "directory-to-file"] {
        for staged in [false, true] {
            let mut f = Fixture::new();
            if direction == "directory-to-file" {
                fs::create_dir(f.repo.join("shape")).unwrap();
                fs::write(f.repo.join("shape/child"), "old child\n").unwrap();
                git(&f.repo, &["add", "shape"]);
                git(&f.repo, &["commit", "-qm", "directory fixture"]);
            }
            f.create();
            let (old, new, old_bytes) = if direction == "file-to-directory" {
                fs::remove_file(f.repo.join("file.txt")).unwrap();
                fs::create_dir(f.repo.join("file.txt")).unwrap();
                fs::write(f.repo.join("file.txt/child"), "new child\n").unwrap();
                ("file.txt", "file.txt/child", b"original\n".as_slice())
            } else {
                fs::remove_dir_all(f.repo.join("shape")).unwrap();
                fs::write(f.repo.join("shape"), "new file\n").unwrap();
                ("shape/child", "shape", b"old child\n".as_slice())
            };
            if staged {
                git(&f.repo, &["add", "-A"]);
            }
            let mut paths = vec![".gitignore", "deleted.txt", "file.txt", old, new];
            paths.sort();
            paths.dedup();
            let result=f.apply("artifact freeze",json!({"paths":paths,"omissions":{},"acknowledged_sensitive":[],"quiescence":"coordinated stop","atomic_required":false,"base":"HEAD"}));
            let id = result["artifact"].as_str().unwrap();
            let manifest: Value =
                serde_json::from_slice(&fs::read(f.record.join("objects").join(id)).unwrap())
                    .unwrap();
            let entries = manifest["entries"].as_array().unwrap();
            let deletion = entries.iter().find(|e| e["path"] == old).unwrap();
            assert_eq!(deletion["kind"], "deleted", "{direction} staged={staged}");
            assert!(deletion["object"].is_null());
            assert_eq!(
                fs::read(
                    f.record
                        .join("objects")
                        .join(deletion["head_object"].as_str().unwrap())
                )
                .unwrap(),
                old_bytes
            );
            let replacement = entries.iter().find(|e| e["path"] == new).unwrap();
            assert_eq!(replacement["kind"], "file");
            assert!(replacement["object"].is_string());
            good(&execute(
                "task check",
                &f.record,
                None,
                None,
                None,
                None,
                None,
            ));
        }
    }
}

#[test]
fn recorded_writer_output_gets_initial_review_then_recorded_repair_uses_followup() {
    let mut f = Fixture::new();
    f.create();
    f.apply(
        "task activate",
        json!({"reason":"start recorded writer workflow"}),
    );
    let input = f.freeze();
    let mut context = f.packet_spec(&input, 0);
    context["purpose"] = json!("writer_context");
    context["neutral_initial"] = json!(false);
    let writer_packet = f.apply("packet seal", context)["packet"]
        .as_str()
        .unwrap()
        .to_string();
    f.apply("assignment prepare",json!({"id":"W","packet":writer_packet,"agent":"writer","role":"writer","editable_scope":["file.txt"],"output_destination":"private-writer-output"}));
    f.reject("assignment prepare",json!({"id":"not-a-review","packet":writer_packet,"agent":"alpha","role":"reviewer","editable_scope":[],"output_destination":"private"}),"reviewer requires");
    f.apply("assignment observe", f.receipt("W", "launching"));
    fs::write(f.repo.join("file.txt"), "initial writer output\n").unwrap();
    f.reject("artifact freeze",json!({"paths":[".gitignore","deleted.txt","file.txt"],"omissions":{},"acknowledged_sensitive":[],"quiescence":"not actually finished","atomic_required":false,"base":"HEAD"}),"reconcile active");
    f.apply("assignment observe", f.receipt("W", "completed"));
    let output = f.freeze();
    assert_ne!(input, output);
    let review_packet = f.packet(&output, 0);
    for (id, agent) in [("A", "alpha"), ("B", "beta")] {
        f.prepare(id, agent, &review_packet);
        f.finish_invocation(id);
        let mut r = f.review_spec(id, &output, &review_packet);
        if id == "A" {
            r["verdict"] = json!("changes_required");
            r["findings"] = json!([{"id":"WriterFix","location":"R1","scenario":"synthetic defect in initial output","evidence":"supplied source reasoning","uncertainty":"synthetic fixture","material":true,"recommendation":"repair"}]);
            f.apply("review import", r);
            let mut premature = f.packet_spec(&output, 1);
            premature["purpose"] = json!("writer_context");
            f.reject("packet seal", premature, "finish every required reviewer");
        } else {
            f.apply("review import", r);
        }
    }
    let mut repair_context = f.packet_spec(&output, 1);
    repair_context["purpose"] = json!("writer_context");
    let repair_packet = f.apply("packet seal", repair_context)["packet"]
        .as_str()
        .unwrap()
        .to_string();
    f.apply("assignment prepare",json!({"id":"W2","packet":repair_packet,"agent":"writer","role":"writer","editable_scope":["file.txt"],"output_destination":"private-repair-output"}));
    f.apply("assignment observe", f.receipt("W2", "launching"));
    fs::write(f.repo.join("file.txt"), "repaired writer output\n").unwrap();
    f.apply("assignment observe", f.receipt("W2", "completed"));
    f.apply("finding resolve",json!({"finding":"WriterFix","decision":"addressed","reason":"recorded writer repairs defect","evidence":[output],"authority":"owner","criterion_compatible":true}));
    let repaired = f.freeze();
    let followup = f.packet(&repaired, 1);
    for (id, agent) in [("A2", "alpha"), ("B2", "beta")] {
        f.prepare(id, agent, &followup);
        f.finish_invocation(id);
        f.review(id, &repaired, &followup);
    }
    let mut over = f.packet_spec(&repaired, 2);
    over["purpose"] = json!("writer_context");
    f.reject("packet seal", over, "round cap");
    let state = f.show();
    assert_eq!(state["reviews"].as_array().unwrap().len(), 4);
    assert_eq!(
        state["packets"]
            .as_array()
            .unwrap()
            .iter()
            .filter(|p| p["spec"]["purpose"] == "review")
            .count(),
        2
    );
    assert_eq!(
        state["assignments"]
            .as_array()
            .unwrap()
            .iter()
            .filter(|a| a["spec"]["role"] == "writer")
            .count(),
        2
    );
    assert_eq!(f.complete(&repaired)["state"], "completed");
}

#[test]
fn prepared_replacement_waits_for_reattached_writer() {
    let mut f = Fixture::new();
    f.create();
    f.apply(
        "task activate",
        json!({"reason":"synthetic interrupted writer recovery"}),
    );
    let input = f.freeze();
    let mut first = f.packet_spec(&input, 0);
    first["purpose"] = json!("writer_context");
    let first_packet = f.apply("packet seal", first)["packet"]
        .as_str()
        .unwrap()
        .to_string();
    f.apply("assignment prepare",json!({"id":"W1","packet":first_packet,"agent":"writer","role":"writer","editable_scope":["file.txt"],"output_destination":"private-first-writer"}));
    f.apply("assignment observe", f.receipt("W1", "launching"));
    let original = f.show()["assignments"][0].clone();
    f.apply(
        "task reconcile",
        json!({"reason":"host launch receipt gap"}),
    );
    f.apply("assignment observe", f.receipt("W1", "running"));
    f.apply("assignment observe", f.receipt("W1", "interrupted"));
    let mut second = f.packet_spec(&input, 0);
    second["purpose"] = json!("writer_context");
    second["instructions"] =
        json!("Continue the remaining initial writing after interrupted host work");
    let second_packet = f.apply("packet seal", second)["packet"]
        .as_str()
        .unwrap()
        .to_string();
    f.apply("assignment prepare",json!({"id":"W2","packet":second_packet,"agent":"writer","role":"writer","editable_scope":["file.txt"],"output_destination":"private-replacement-writer"}));
    let before = f.show();
    assert_eq!(before["assignments"][0]["state"], "interrupted");
    assert_eq!(before["assignments"][1]["state"], "prepared");
    // W1 may return to flight beside a replacement that is only prepared.
    f.apply("assignment observe", f.receipt("W1", "running"));
    let resumed = f.show();
    assert_eq!(resumed["assignments"][0]["state"], "running");
    assert_eq!(resumed["assignments"][1]["state"], "prepared");
    // The replacement cannot launch until W1 stops.
    let revision = f.rev;
    f.reject(
        "assignment observe",
        f.receipt("W2", "launching"),
        "writer launch blocked",
    );
    let refused = f.show();
    assert_eq!(refused["revision"], revision);
    assert_eq!(refused["assignments"], resumed["assignments"]);
    assert!(refused["assignments"][1]["launch_at"].is_null());
    assert!(refused["assignments"][1]["deadline"].is_null());
    assert_eq!(
        refused["assignments"][0]["launch_at"],
        original["launch_at"]
    );
    assert_eq!(refused["assignments"][0]["deadline"], original["deadline"]);
    assert!(
        refused["assignments"][0]["observations"]
            .as_array()
            .unwrap()
            .iter()
            .filter_map(|o| o["receipt"]["invocation"].as_str())
            .all(|id| id == "host-session-W1")
    );
    f.reject("artifact freeze",json!({"paths":[".gitignore","deleted.txt","file.txt"],"omissions":{},"acknowledged_sensitive":[],"quiescence":"must not capture competing work","atomic_required":false,"base":"HEAD"}),"reconcile active");
    f.reject("task complete",json!({"artifact":input,"criteria":{"C1":[input]},"checks":{"offline":[input]},"approvals":{"owner":[input]},"reason":"unresolved writer activity cannot complete"}),"completion blocked");
    // Once W1 records reconciled terminal evidence, its timing stays intact
    // and the replacement gets its own first launch.
    f.apply("assignment observe", f.receipt("W1", "completed"));
    f.apply("assignment observe", f.receipt("W2", "launching"));
    let launched = f.show();
    assert_eq!(launched["assignments"][0]["deadline"], original["deadline"]);
    assert_eq!(launched["assignments"][0]["state"], "completed");
    assert_eq!(launched["assignments"][1]["state"], "launching");
    assert!(launched["assignments"][1]["launch_at"].is_u64());
    let replacement_deadline = launched["assignments"][1]["deadline"].clone();
    f.reject(
        "assignment observe",
        f.receipt("W2", "launching"),
        "no retry/duplicate launch",
    );
    assert_eq!(f.show()["assignments"][1]["deadline"], replacement_deadline);
    fs::write(f.repo.join("file.txt"), "recovered writer output\n").unwrap();
    f.apply("assignment observe", f.receipt("W2", "completed"));
    let output = f.freeze();
    let packet = f.packet(&output, 0);
    for (id, agent) in [("A", "alpha"), ("B", "beta")] {
        f.prepare(id, agent, &packet);
        f.finish_invocation(id);
        f.review(id, &output, &packet);
    }
    assert_eq!(f.complete(&output)["state"], "completed");
    assert_eq!(f.show()["assignments"][0]["deadline"], original["deadline"]);
}

fn quota_fixture() -> Fixture {
    let f = Fixture::new();
    let mut profile: Value = serde_json::from_slice(&fs::read(&f.profile).unwrap()).unwrap();
    for agent in ["writer", "alpha"] {
        profile["agents"][agent]["transport"] = json!("claude-cli");
    }
    fs::write(&f.profile, serde_json::to_vec(&profile).unwrap()).unwrap();
    f
}
fn handoff_spec(id: &str, replacement: &str, packet: &str, evidence: &str) -> Value {
    json!({"assignment":id,"replacement":replacement,"packet":packet,"agent":"continuation-codex",
        "selection":{"model":"synthetic-codex","transport":"codex-native","reasoning":"inherit"},
        "output_destination":format!("private-{replacement}"),"decision":"continue_with_codex","authority":"owner",
        "decision_evidence":[evidence],"reason":"Synthetic quota receipt; owner explicitly chose available Codex",
        "previous_invocation":format!("host-session-{id}"),"timing":"preserve_deadline",
        "instructions":"Continue the unfinished slot on the exact sealed contract. Writer: preserve current partial source; reviewer: fresh neutral packet only, no writer transcript.","partial_work":null})
}
fn interrupt_absent(f: &mut Fixture, id: &str) {
    f.apply("assignment observe", f.receipt(id, "launching"));
    let mut receipt = f.receipt(id, "interrupted");
    receipt["absence_established"] = json!(true);
    receipt["reason"] = json!(
        "Synthetic quota failure; host reconciled original invocation exit and no remaining worker"
    );
    f.apply("assignment observe", receipt);
}
#[test]
fn interrupted_reviewer_handoff_preserves_slot_round_history_and_format() {
    let mut f = quota_fixture();
    f.create();
    f.apply("task activate", json!({"reason":"synthetic authorization"}));
    let a = f.freeze();
    let p = f.packet(&a, 0);
    f.prepare("review-a", "alpha", &p);
    interrupt_absent(&mut f, "review-a");
    let before = f.show();
    assert_eq!(before["schema_version"], 1);
    let h = handoff_spec("review-a", "review-codex", &p, &a);
    let response = f.apply("assignment handoff", h.clone());
    assert_eq!(response["logical_slot"], "alpha");
    let after = f.show();
    assert_eq!(after["schema_version"], 2);
    assert_eq!(after["profile"], before["profile"]);
    assert_eq!(after["profile_hash"], before["profile_hash"]);
    assert_eq!(
        after["assignments"][0]["observations"],
        before["assignments"][0]["observations"]
    );
    assert_eq!(after["assignments"][0]["state"], "superseded");
    assert_eq!(
        after["assignments"][0]["requested"]["transport"],
        "claude-cli"
    );
    assert_eq!(
        after["assignments"][1]["requested"]["model"],
        "synthetic-codex"
    );
    assert_eq!(
        after["assignments"][1]["deadline"],
        before["assignments"][0]["deadline"]
    );
    f.reject("assignment handoff", h, "replacement identity already used");
    f.reject(
        "assignment observe",
        f.receipt("review-a", "completed"),
        "superseded",
    );
    let rejected = f.apply("review import", f.review_spec("review-a", &a, &p));
    assert_eq!(rejected["validation"], "rejected");
    f.finish_invocation("review-codex");
    let mut review = f.review_spec("review-codex", &a, &p);
    review["fresh_session"] = json!("host-session-review-codex");
    assert_eq!(
        f.apply("review import", review)["validation"],
        "valid_structure_only"
    );
    f.prepare("review-b", "beta", &p);
    f.finish_invocation("review-b");
    f.apply("review import", f.review_spec("review-b", &a, &p));
    f.complete(&a);
    let record = f.show();
    assert_eq!(record["state"], "completed");
    assert_eq!(record["packets"].as_array().unwrap().len(), 1);
    assert_eq!(record["reviews"].as_array().unwrap().len(), 2);
    // Older CLIs check this durable SQL marker before interpreting the JSON.
    let db = rusqlite::Connection::open(f.record.join("state.sqlite3")).unwrap();
    let version: i64 = db
        .query_row("SELECT schema_version FROM state", [], |r| r.get(0))
        .unwrap();
    assert_eq!(version, 2);
}
#[test]
fn legacy_reviewer_handoff_binds_cached_specifications_to_retained_history() {
    let mut f = quota_fixture();
    f.create();
    f.apply("task activate", json!({"reason":"synthetic authorization"}));
    let a = f.freeze();
    let p = f.packet(&a, 0);
    f.prepare("review-a", "alpha", &p);
    interrupt_absent(&mut f, "review-a");
    f.apply(
        "assignment handoff",
        handoff_spec("review-a", "review-codex", &p, &a),
    );
    assert_eq!(f.show()["schema_version"], 2);
    let check = |f: &Fixture| execute("task check", &f.record, None, None, None, None, None);
    // Valid control: the current CLI verifies the handoff and reports its
    // committed status signal.
    let checked = good(&check(&f));
    assert_eq!(checked["integrity"], "verified");
    assert_eq!(checked["committed_status"], "verified");
    // No rejection is preserved unconfirmed, so the earlier shape is kept.
    assert!(checked.get("unconfirmed_legacy_rejections").is_none());
    let db = rusqlite::Connection::open(f.record.join("state.sqlite3")).unwrap();
    let cached = || -> String {
        db.query_row("SELECT body FROM state", [], |r| r.get(0))
            .unwrap()
    };
    let save = |raw: String| {
        db.execute("UPDATE state SET body=?", [raw]).unwrap();
    };
    let intact = cached();
    let original: Value = serde_json::from_str(&intact).unwrap();
    // Only the IDs of the interrupted reviewer and its replacement change, so
    // the cached ID and role set still matches the retained history.
    let mut transposed = original.clone();
    transposed["assignments"][0]["spec"]["id"] = json!("review-codex");
    transposed["assignments"][1]["spec"]["id"] = json!("review-a");
    // Whole specifications exchanged: each still matches a preparation, but
    // the continuation now sits on the original slot.
    let mut exchanged = original.clone();
    exchanged["assignments"][0]["spec"] = original["assignments"][1]["spec"].clone();
    exchanged["assignments"][1]["spec"] = original["assignments"][0]["spec"].clone();
    // The adapter reads this continuation request for dispatch.
    let mut request = original.clone();
    request["assignments"][1]["continuation"]["handoff"]["instructions"] =
        json!("Synthetic altered continuation instructions");
    for (tampered, error) in [
        (
            transposed,
            "cached assignment identities differ from their retained history",
        ),
        (
            exchanged,
            "cached continuation differs from its retained handoff",
        ),
        (
            request,
            "cached continuation differs from its retained handoff",
        ),
    ] {
        let tampered = serde_json::to_string(&tampered).unwrap();
        save(tampered.clone());
        let refused = check(&f);
        assert!(!refused.status.success());
        assert!(
            body(&refused)["error"]["message"]
                .as_str()
                .unwrap()
                .contains(error),
            "{}",
            body(&refused)
        );
        // A live observe of the cached entry now named review-a is refused
        // before anything commits.
        f.reject(
            "assignment observe",
            f.receipt("review-a", "launching"),
            error,
        );
        assert_eq!(cached(), tampered);
    }
    save(intact.clone());
    assert_eq!(good(&check(&f))["integrity"], "verified");
    f.finish_invocation("review-codex");
    assert_eq!(good(&check(&f))["committed_status"], "verified");
}
fn cached_body(f: &Fixture) -> String {
    rusqlite::Connection::open(f.record.join("state.sqlite3"))
        .unwrap()
        .query_row("SELECT body FROM state", [], |r| r.get(0))
        .unwrap()
}
fn save_body(f: &Fixture, raw: &str) {
    rusqlite::Connection::open(f.record.join("state.sqlite3"))
        .unwrap()
        .execute("UPDATE state SET body=?", [raw])
        .unwrap();
}
fn check_record(f: &Fixture) -> Output {
    execute("task check", &f.record, None, None, None, None, None)
}
/// Save a tampered cache, then require `task check` and one mutation to refuse
/// it with `error` before anything commits. No worker is launched.
fn refuse_cached(f: &mut Fixture, tampered: &Value, error: &str, command: &str, probe: Value) {
    let raw = serde_json::to_string(tampered).unwrap();
    save_body(f, &raw);
    let refused = check_record(f);
    assert!(!refused.status.success());
    assert!(
        body(&refused)["error"]["message"]
            .as_str()
            .unwrap()
            .contains(error),
        "{}",
        body(&refused)
    );
    let revision = f.rev;
    f.reject(command, probe, error);
    assert_eq!(cached_body(f), raw);
    assert_eq!(f.rev, revision);
}
#[test]
fn legacy_selection_task_and_profile_bind_to_their_creation() {
    let mut f = Fixture::new();
    f.create();
    f.apply("task activate", json!({"reason":"synthetic authorization"}));
    let a = f.freeze();
    let p = f.packet(&a, 0);
    f.prepare("A", "alpha", &p);
    assert_eq!(good(&check_record(&f))["committed_status"], "verified");
    let intact = cached_body(&f);
    let original: Value = serde_json::from_str(&intact).unwrap();
    assert!(original["schema_version"].as_u64().unwrap() < 9);
    assert_eq!(
        original["assignments"][0]["requested"]["model"],
        "synthetic-a"
    );
    // A cached selection for a different declared agent.
    let mut selection = original.clone();
    selection["assignments"][0]["requested"] = original["profile"]["agents"]["beta"].clone();
    // The cached profile and selection changed together.
    let mut profile = original.clone();
    profile["profile"]["agents"]["alpha"]["model"] = json!("synthetic-other");
    profile["assignments"][0]["requested"]["model"] = json!("synthetic-other");
    // A cached authorization list wider than the creation list.
    let mut authorities = original.clone();
    authorities["spec"]["decision_authorities"] = json!(["owner", "intruder"]);
    let launch = f.receipt("A", "launching");
    for (tampered, error) in [
        (
            selection,
            "cached assignment selection differs from its retained creation",
        ),
        (profile, "task profile differs from its retained creation"),
        (
            authorities,
            "task specification differs from its retained creation",
        ),
    ] {
        refuse_cached(
            &mut f,
            &tampered,
            error,
            "assignment observe",
            launch.clone(),
        );
    }
    // Intact control: the genuine selection launches and verifies.
    save_body(&f, &intact);
    f.finish_invocation("A");
    assert_eq!(good(&check_record(&f))["committed_status"], "verified");
}
#[test]
fn legacy_reviewer_lifecycle_replays_receipts_and_blocked_imports() {
    let mut f = Fixture::new();
    f.create();
    f.apply("task activate", json!({"reason":"synthetic authorization"}));
    let a = f.freeze();
    let p = f.packet(&a, 0);
    f.prepare("A", "alpha", &p);
    f.finish_invocation("A");
    f.prepare("B", "beta", &p);
    f.apply("assignment observe", f.receipt("B", "launching"));
    f.apply("assignment observe", f.receipt("B", "running"));
    assert_eq!(good(&check_record(&f))["committed_status"], "verified");
    let intact = cached_body(&f);
    let original: Value = serde_json::from_str(&intact).unwrap();
    assert!(original["schema_version"].as_u64().unwrap() < 9);
    let state_error = "cached assignment state differs from its retained history";
    // A completed reviewer shown as never launched.
    let mut completed = original.clone();
    completed["assignments"][0]["state"] = json!("prepared");
    completed["assignments"][0]["launch_at"] = Value::Null;
    completed["assignments"][0]["observations"] = json!([]);
    // An attached reviewer shown as prepared, which would admit a second launch.
    let mut attached = original.clone();
    attached["assignments"][1]["state"] = json!("prepared");
    attached["assignments"][1]["launch_at"] = Value::Null;
    // A cached reviewer receipt that names another invocation.
    let mut receipt = original.clone();
    receipt["assignments"][1]["observations"][1]["receipt"]["invocation"] =
        json!("synthetic-stale-invocation");
    for (tampered, error, probe) in [
        (completed, state_error, f.receipt("A", "launching")),
        (attached, state_error, f.receipt("B", "launching")),
        (
            receipt,
            "cached assignment observations differ from their retained receipts",
            f.receipt("B", "completed"),
        ),
    ] {
        refuse_cached(&mut f, &tampered, error, "assignment observe", probe);
    }
    save_body(&f, &intact);
    // A valid blocked import changes the reviewer without a receipt, and
    // replay derives that change from the committed import result.
    let mut blocked = f.review_spec("A", &a, &p);
    blocked["verdict"] = json!("blocked");
    assert_eq!(
        f.apply("review import", blocked)["validation"],
        "incomplete"
    );
    assert_eq!(f.show()["assignments"][0]["state"], "blocked");
    assert_eq!(good(&check_record(&f))["committed_status"], "verified");
    let intact = cached_body(&f);
    let mut stale: Value = serde_json::from_str(&intact).unwrap();
    stale["assignments"][0]["state"] = json!("completed");
    let probe = f.receipt("A", "running");
    refuse_cached(&mut f, &stale, state_error, "assignment observe", probe);
    save_body(&f, &intact);
    // Reconciliation after the blocked import still records and verifies.
    f.apply("assignment observe", f.receipt("A", "running"));
    assert_eq!(good(&check_record(&f))["committed_status"], "verified");
    f.apply("assignment observe", f.receipt("A", "completed"));
    f.apply("assignment observe", f.receipt("B", "completed"));
    assert_eq!(good(&check_record(&f))["committed_status"], "verified");
}
#[test]
fn legacy_handoff_binds_creation_authority_and_committed_continuation() {
    let mut f = quota_fixture();
    f.create();
    f.apply("task activate", json!({"reason":"synthetic authorization"}));
    let a = f.freeze();
    let p = f.packet(&a, 0);
    f.prepare("review-a", "alpha", &p);
    interrupt_absent(&mut f, "review-a");
    // A cached authorization list wider than creation cannot authorize a live
    // handoff; nothing commits.
    let intact = cached_body(&f);
    let mut widened: Value = serde_json::from_str(&intact).unwrap();
    widened["spec"]["decision_authorities"] = json!(["owner", "intruder"]);
    let widened = serde_json::to_string(&widened).unwrap();
    save_body(&f, &widened);
    let mut intruder = handoff_spec("review-a", "review-codex", &p, &a);
    intruder["authority"] = json!("intruder");
    let path = f.file(intruder);
    let refused = Command::new(env!("CARGO_BIN_EXE_agents-collab"))
        .args([
            "assignment",
            "handoff",
            "--json",
            "--actor",
            "intruder",
            "--key",
            "intruder-handoff",
            "--expect",
            &f.rev.to_string(),
        ])
        .arg("--record")
        .arg(&f.record)
        .arg("--input")
        .arg(path)
        .output()
        .unwrap();
    assert!(!refused.status.success());
    assert!(
        body(&refused)["error"]["message"]
            .as_str()
            .unwrap()
            .contains("task specification differs from its retained creation"),
        "{}",
        body(&refused)
    );
    assert_eq!(cached_body(&f), widened);
    save_body(&f, &intact);
    // Valid control: the creation-authorized owner hands off.
    let result = f.apply(
        "assignment handoff",
        handoff_spec("review-a", "review-codex", &p, &a),
    );
    let deadline = result["deadline"].as_u64().unwrap();
    assert_eq!(good(&check_record(&f))["committed_status"], "verified");
    let intact = cached_body(&f);
    let original: Value = serde_json::from_str(&intact).unwrap();
    assert_eq!(original["assignments"][1]["deadline"], deadline);
    let handoff_event = original["events"]
        .as_array()
        .unwrap()
        .iter()
        .position(|e| e["command"] == "assignment handoff")
        .unwrap();
    let mut actor = original.clone();
    actor["events"][handoff_event]["actor"] = json!("intruder");
    let mut later = original.clone();
    later["assignments"][1]["deadline"] = json!(deadline + 60);
    let mut both = later.clone();
    both["assignments"][0]["deadline"] = json!(deadline + 60);
    let mut preserved = original.clone();
    preserved["assignments"][1]["continuation"]["preserved_work"] = json!(a);
    let mut requested = original.clone();
    requested["assignments"][1]["continuation"]["original_requested"]["model"] =
        json!("synthetic-other");
    let metadata =
        "cached continuation deadline or preserved work differs from its committed handoff";
    let launch = f.receipt("review-codex", "launching");
    for (tampered, error) in [
        (
            actor,
            "retained handoff authority differs from its creation authorization",
        ),
        (later, metadata),
        (both, metadata),
        (preserved, metadata),
        (requested, metadata),
    ] {
        refuse_cached(
            &mut f,
            &tampered,
            error,
            "assignment observe",
            launch.clone(),
        );
    }
    save_body(&f, &intact);
    f.finish_invocation("review-codex");
    assert_eq!(good(&check_record(&f))["committed_status"], "verified");
}
#[test]
fn legacy_writer_handoff_binds_preserved_snapshot_to_committed_result() {
    let mut f = quota_fixture();
    f.create();
    let a = f.freeze();
    let mut spec = f.packet_spec(&a, 0);
    spec["purpose"] = json!("writer_context");
    spec["neutral_initial"] = json!(false);
    let p = f.apply("packet seal", spec)["packet"]
        .as_str()
        .unwrap()
        .to_string();
    f.apply("assignment prepare", json!({"id":"write-a","packet":p,"agent":"writer","role":"writer","editable_scope":["file.txt"],"output_destination":"old-result"}));
    interrupt_absent(&mut f, "write-a");
    fs::write(f.repo.join("file.txt"), "unfinished partial changes\n").unwrap();
    let mut h = handoff_spec("write-a", "write-codex", &p, &a);
    h["partial_work"] = json!({"paths":[".gitignore","deleted.txt","file.txt"],"omissions":{},"acknowledged_sensitive":[],"quiescence":"original absent; source quiescent","atomic_required":false,"base":"HEAD"});
    let preserved = f.apply("assignment handoff", h)["preserved_work"]
        .as_str()
        .unwrap()
        .to_string();
    assert_eq!(good(&check_record(&f))["committed_status"], "verified");
    let intact = cached_body(&f);
    let original: Value = serde_json::from_str(&intact).unwrap();
    assert!(original["schema_version"].as_u64().unwrap() < 9);
    assert_eq!(
        original["assignments"][1]["continuation"]["preserved_work"],
        preserved
    );
    // Another retained snapshot, a dropped snapshot and a later deadline.
    let mut other = original.clone();
    other["assignments"][1]["continuation"]["preserved_work"] = json!(a);
    let mut dropped = original.clone();
    dropped["assignments"][1]["continuation"]["preserved_work"] = Value::Null;
    let mut later = original.clone();
    later["assignments"][1]["deadline"] =
        json!(original["assignments"][1]["deadline"].as_u64().unwrap() + 60);
    let metadata =
        "cached continuation deadline or preserved work differs from its committed handoff";
    let launch = f.receipt("write-codex", "launching");
    for tampered in [other, dropped, later] {
        refuse_cached(
            &mut f,
            &tampered,
            metadata,
            "assignment observe",
            launch.clone(),
        );
    }
    save_body(&f, &intact);
    f.finish_invocation("write-codex");
    assert_eq!(good(&check_record(&f))["committed_status"], "verified");
}
#[test]
fn interrupted_writer_handoff_preserves_live_partial_work_and_original_deadline() {
    let mut f = quota_fixture();
    f.create();
    let a = f.freeze();
    let mut spec = f.packet_spec(&a, 0);
    spec["purpose"] = json!("writer_context");
    spec["neutral_initial"] = json!(false);
    let p = f.apply("packet seal", spec)["packet"]
        .as_str()
        .unwrap()
        .to_string();
    f.apply("assignment prepare", json!({"id":"write-a","packet":p,"agent":"writer","role":"writer","editable_scope":["file.txt"],"output_destination":"old-result"}));
    interrupt_absent(&mut f, "write-a");
    fs::write(f.repo.join("file.txt"), "unfinished partial changes\n").unwrap();
    let mut h = handoff_spec("write-a", "write-codex", &p, &a);
    f.reject(
        "assignment handoff",
        h.clone(),
        "snapshot of current partial work",
    );
    h["partial_work"] = json!({"paths":[".gitignore","deleted.txt","file.txt"],"omissions":{},"acknowledged_sensitive":[],"quiescence":"original absent; source quiescent","atomic_required":false,"base":"HEAD"});
    let before = f.show();
    let result = f.apply("assignment handoff", h);
    let preserved = result["preserved_work"].as_str().unwrap();
    let manifest: Value =
        serde_json::from_slice(&fs::read(f.record.join("objects").join(preserved)).unwrap())
            .unwrap();
    let partial = manifest["entries"]
        .as_array()
        .unwrap()
        .iter()
        .find(|e| e["path"] == "file.txt")
        .unwrap()["object"]
        .as_str()
        .unwrap();
    assert_eq!(
        fs::read_to_string(f.record.join("objects").join(partial)).unwrap(),
        "unfinished partial changes\n"
    );
    assert_eq!(
        fs::read_to_string(f.repo.join("file.txt")).unwrap(),
        "unfinished partial changes\n"
    );
    assert_eq!(f.show()["current_artifact"], a);
    f.finish_invocation("write-codex");
    assert_eq!(
        f.show()["assignments"][1]["deadline"],
        before["assignments"][0]["deadline"]
    );
    assert_eq!(f.show()["assignments"][1]["state"], "completed");
}
#[test]
fn handoff_fails_closed_on_decision_liveness_identity_timing_and_packet() {
    let mut f = quota_fixture();
    f.create();
    let a = f.freeze();
    let p = f.packet(&a, 0);
    f.prepare("a", "alpha", &p);
    f.apply("assignment observe", f.receipt("a", "launching"));
    let mut h = handoff_spec("a", "replacement", &p, &a);
    f.reject("assignment handoff", h.clone(), "only an interrupted");
    f.apply("assignment observe", f.receipt("a", "unknown"));
    f.reject("assignment handoff", h.clone(), "only an interrupted");
    f.apply("assignment observe", f.receipt("a", "interrupted"));
    f.reject("assignment handoff", h.clone(), "absence");
    let mut receipt = f.receipt("a", "interrupted");
    receipt["absence_established"] = json!(true);
    f.apply("assignment observe", receipt);
    for (key, value, message) in [
        ("decision", json!("wait"), "explicit owner choice"),
        (
            "decision_evidence",
            json!([]),
            "evidence references required",
        ),
        ("authority", json!("stranger"), "authority/actor"),
        (
            "output_destination",
            json!("private-result-a"),
            "distinct output destination",
        ),
        (
            "previous_invocation",
            json!("wrong"),
            "invocation identity mismatch",
        ),
        ("timing", json!("reset_deadline"), "preserve_deadline"),
        ("packet", json!(a), "sealed handoff packet"),
        ("agent", json!("alpha"), "cannot redefine"),
    ] {
        let mut bad = h.clone();
        bad[key] = value;
        f.reject("assignment handoff", bad, message);
    }
    h["selection"] = Value::Null;
    h["agent"] = json!("beta");
    f.apply("assignment handoff", h);
    f.apply("assignment observe", f.receipt("replacement", "launching"));
    let mut reused = f.receipt("replacement", "completed");
    reused["invocation"] = json!("host-session-a");
    f.reject("assignment observe", reused, "fresh session");
}
#[test]
fn continuation_session_cannot_be_reused_by_another_reviewer_in_either_order() {
    for continuation_first in [true, false] {
        let mut f = quota_fixture();
        f.create();
        f.apply("task activate", json!({"reason":"synthetic authorization"}));
        let a = f.freeze();
        let p = f.packet(&a, 0);
        f.prepare("review-a", "alpha", &p);
        interrupt_absent(&mut f, "review-a");
        let mut h = handoff_spec("review-a", "continuation", &p, &a);
        // Both logical slots may use the same configured execution agent,
        // but they must not use the same declared invocation.
        h["agent"] = json!("beta");
        h["selection"] = Value::Null;
        f.apply("assignment handoff", h);
        f.prepare("review-b", "beta", &p);
        for id in ["continuation", "review-b"] {
            f.apply("assignment observe", f.receipt(id, "launching"));
        }
        let (first, second) = if continuation_first {
            ("continuation", "review-b")
        } else {
            ("review-b", "continuation")
        };
        // Repeated observations within one assignment remain valid.
        for state in ["running", "running", "completed"] {
            f.apply("assignment observe", f.receipt(first, state));
        }
        let mut review = f.review_spec(first, &a, &p);
        review["fresh_session"] = json!(format!("host-session-{first}"));
        f.apply("review import", review);
        let before = f.show();
        for state in ["running", "completed", "interrupted"] {
            let mut reused = f.receipt(second, state);
            reused["invocation"] = json!(format!("host-session-{first}"));
            f.reject("assignment observe", reused, "fresh session");
            assert_eq!(f.show(), before);
        }
        // The rejected identity does not poison recovery with a distinct one.
        for state in ["running", "completed"] {
            f.apply("assignment observe", f.receipt(second, state));
        }
        let mut review = f.review_spec(second, &a, &p);
        review["fresh_session"] = json!(format!("host-session-{second}"));
        f.apply("review import", review);
        assert_eq!(f.complete(&a)["state"], "completed");
    }
}

#[test]
fn handoff_cannot_replace_completed_or_unfavorable_review() {
    for verdict in ["pass", "changes_required", "blocked"] {
        let mut f = quota_fixture();
        f.create();
        let a = f.freeze();
        let p = f.packet(&a, 0);
        f.prepare("a", "alpha", &p);
        f.finish_invocation("a");
        f.reject(
            "assignment handoff",
            handoff_spec("a", "b", &p, &a),
            "only an interrupted",
        );
        let mut review = f.review_spec("a", &a, &p);
        review["verdict"] = json!(verdict);
        f.apply("review import", review);
        f.reject(
            "assignment handoff",
            handoff_spec("a", "b", &p, &a),
            "only an interrupted",
        );
        if verdict == "blocked" {
            let mut receipt = f.receipt("a", "interrupted");
            receipt["absence_established"] = json!(true);
            f.apply("assignment observe", receipt);
            f.apply("assignment handoff", handoff_spec("a", "b", &p, &a));
            assert_eq!(f.show()["invalid_results"].as_array().unwrap().len(), 1);
        } else {
            let mut receipt = f.receipt("a", "interrupted");
            receipt["absence_established"] = json!(true);
            f.reject(
                "assignment observe",
                receipt,
                "valid result already imported",
            );
        }
    }
}
#[test]
fn racing_handoffs_keep_cas_and_idempotency() {
    let mut f = quota_fixture();
    f.create();
    let a = f.freeze();
    let p = f.packet(&a, 0);
    f.prepare("a", "alpha", &p);
    interrupt_absent(&mut f, "a");
    let input = f.file(handoff_spec("a", "b", &p, &a));
    let other = f.file(handoff_spec("a", "c", &p, &a));
    let barrier = Arc::new(Barrier::new(2));
    let workers: Vec<_> = [(input.clone(), "handoff-1"), (other, "handoff-2")]
        .into_iter()
        .map(|(path, key)| {
            let record = f.record.clone();
            let expected = f.rev;
            let gate = barrier.clone();
            std::thread::spawn(move || {
                gate.wait();
                execute(
                    "assignment handoff",
                    &record,
                    Some(&path),
                    Some(key),
                    Some(expected),
                    None,
                    None,
                )
            })
        })
        .collect();
    let outputs: Vec<_> = workers.into_iter().map(|t| t.join().unwrap()).collect();
    assert_eq!(outputs.iter().filter(|o| o.status.success()).count(), 1);
    let winner = if outputs[0].status.success() { 0 } else { 1 };
    let loser = 1 - winner;
    assert!(
        body(&outputs[loser])["error"]["message"]
            .as_str()
            .unwrap()
            .contains("stale revision")
    );
    // Replay the winner with exactly the original key, revision and input.
    let path = if winner == 0 {
        input
    } else {
        f.inputs.join(format!("{}.json", f.seq))
    };
    let replay = execute(
        "assignment handoff",
        &f.record,
        Some(&path),
        Some(if winner == 0 {
            "handoff-1"
        } else {
            "handoff-2"
        }),
        Some(f.rev),
        None,
        None,
    );
    assert_eq!(good(&replay), good(&outputs[winner]));
    assert_eq!(f.show()["assignments"].as_array().unwrap().len(), 2);
}

#[test]
fn handoff_refuses_stale_writer_packet_and_writer_session_as_reviewer() {
    let mut f = quota_fixture();
    f.create();
    let a = f.freeze();
    let mut packet = f.packet_spec(&a, 0);
    packet["purpose"] = json!("writer_context");
    packet["neutral_initial"] = json!(false);
    let p = f.apply("packet seal", packet)["packet"]
        .as_str()
        .unwrap()
        .to_string();
    f.apply("assignment prepare", json!({"id":"w","packet":p,"agent":"writer","role":"writer","editable_scope":["file.txt"],"output_destination":"writer-result"}));
    interrupt_absent(&mut f, "w");
    fs::write(f.repo.join("file.txt"), "partial writer source\n").unwrap();
    let changed = f.freeze();
    assert_ne!(a, changed);
    f.reject(
        "assignment handoff",
        handoff_spec("w", "replacement", &p, &a),
        "stale/mismatched handoff packet",
    );
    // Reconcile the original writer to finish, then create a neutral review stage.
    f.apply("assignment observe", f.receipt("w", "completed"));
    let p = f.packet(&changed, 0);
    f.prepare("review-a", "alpha", &p);
    interrupt_absent(&mut f, "review-a");
    f.apply(
        "assignment handoff",
        handoff_spec("review-a", "review-codex", &p, &changed),
    );
    f.apply("assignment observe", f.receipt("review-codex", "launching"));
    let mut reused = f.receipt("review-codex", "completed");
    reused["invocation"] = json!("host-session-w");
    f.reject("assignment observe", reused, "fresh session");
    f.apply("assignment observe", f.receipt("review-codex", "completed"));
    let rejected = f.apply("review import", f.review_spec("review-codex", &changed, &p));
    assert_eq!(rejected["validation"], "rejected");
    assert!(
        rejected["reason"]
            .as_str()
            .unwrap()
            .contains("fresh_session")
    );
    let mut review = f.review_spec("review-codex", &changed, &p);
    review["fresh_session"] = json!("host-session-review-codex");
    assert_eq!(
        f.apply("review import", review)["validation"],
        "valid_structure_only"
    );
}

#[test]
fn writer_handoff_preserves_directory_partial_work_and_allows_absent_future_paths() {
    let mut f = quota_fixture();
    fs::create_dir(f.repo.join("src")).unwrap();
    fs::write(f.repo.join("src/existing.txt"), "tracked baseline\n").unwrap();
    fs::write(f.repo.join("src/deleted.txt"), "tracked before deletion\n").unwrap();
    git(&f.repo, &["add", "src"]);
    git(&f.repo, &["commit", "-qm", "directory fixture"]);
    let mut task = f.task();
    task["editable_scope"] = json!(["src", "future.txt", "ignored.txt"]);
    let input = f.file(task);
    f.rev = good(&execute(
        "task create",
        &f.record,
        Some(&input),
        Some("create"),
        Some(0),
        Some(&f.profile),
        None,
    ))["revision"]
        .as_u64()
        .unwrap();
    let artifact = f.apply("artifact freeze", json!({"paths":[".gitignore", "file.txt", "deleted.txt", "src/existing.txt", "src/deleted.txt"], "omissions":{}, "acknowledged_sensitive":[], "quiescence":"no writer yet", "atomic_required":false, "base":"HEAD"}))["artifact"].as_str().unwrap().to_string();
    let mut packet = f.packet_spec(&artifact, 0);
    packet["purpose"] = json!("writer_context");
    packet["neutral_initial"] = json!(false);
    let packet = f.apply("packet seal", packet)["packet"]
        .as_str()
        .unwrap()
        .to_string();
    f.apply("assignment prepare", json!({"id":"writer-old", "packet":packet, "agent":"writer", "role":"writer", "editable_scope":["src", "future.txt", "ignored.txt"], "output_destination":"old-output"}));
    interrupt_absent(&mut f, "writer-old");
    fs::write(
        f.repo.join("src/existing.txt"),
        "unfinished tracked edits\n",
    )
    .unwrap();
    fs::write(f.repo.join("src/partial.txt"), "new unfinished source\n").unwrap();
    fs::remove_file(f.repo.join("src/deleted.txt")).unwrap();
    fs::write(
        f.repo.join("ignored.txt"),
        "explicit ignored partial source\n",
    )
    .unwrap();
    let before = f.show();
    let mut handoff = handoff_spec("writer-old", "writer-new", &packet, &artifact);
    handoff["partial_work"] = json!({"paths":["src/existing.txt", "src/deleted.txt", "ignored.txt"], "omissions":{".gitignore":"unrelated", "file.txt":"unrelated", "deleted.txt":"unrelated", "src/partial.txt":"incorrect omission of partial source"}, "acknowledged_sensitive":[], "quiescence":"original worker absent", "atomic_required":false, "base":"HEAD"});
    f.reject(
        "assignment handoff",
        handoff.clone(),
        "cannot omit scoped inventory",
    );
    assert_eq!(f.show(), before);
    handoff["partial_work"]["paths"] =
        json!(["src/existing.txt", "src/partial.txt", "ignored.txt"]);
    handoff["partial_work"]["omissions"]
        .as_object_mut()
        .unwrap()
        .remove("src/partial.txt");
    handoff["partial_work"]["omissions"]["src/deleted.txt"] =
        json!("incorrect omission of tracked deletion");
    f.reject(
        "assignment handoff",
        handoff.clone(),
        "cannot omit scoped inventory",
    );
    assert_eq!(f.show(), before);
    handoff["partial_work"]["paths"] =
        json!(["src/existing.txt", "src/partial.txt", "src/deleted.txt"]);
    handoff["partial_work"]["omissions"]
        .as_object_mut()
        .unwrap()
        .remove("src/deleted.txt");
    f.reject(
        "assignment handoff",
        handoff.clone(),
        "select existing exact scoped input",
    );
    assert_eq!(f.show(), before);
    handoff["partial_work"]["paths"] = json!([
        "src/existing.txt",
        "src/partial.txt",
        "src/deleted.txt",
        "ignored.txt"
    ]);
    let result = f.apply("assignment handoff", handoff);
    let preserved = result["preserved_work"].as_str().unwrap();
    let manifest: Value =
        serde_json::from_slice(&fs::read(f.record.join("objects").join(preserved)).unwrap())
            .unwrap();
    for (path, content) in [
        ("src/existing.txt", "unfinished tracked edits\n"),
        ("src/partial.txt", "new unfinished source\n"),
        ("ignored.txt", "explicit ignored partial source\n"),
    ] {
        let entry = manifest["entries"]
            .as_array()
            .unwrap()
            .iter()
            .find(|e| e["path"] == path)
            .unwrap();
        assert_eq!(
            fs::read_to_string(
                f.record
                    .join("objects")
                    .join(entry["object"].as_str().unwrap())
            )
            .unwrap(),
            content
        );
        assert_eq!(fs::read_to_string(f.repo.join(path)).unwrap(), content);
    }
    let deleted = manifest["entries"]
        .as_array()
        .unwrap()
        .iter()
        .find(|e| e["path"] == "src/deleted.txt")
        .unwrap();
    assert_eq!(deleted["kind"], "deleted");
    assert!(!f.repo.join("future.txt").exists());
    let after = f.show();
    assert_eq!(after["current_artifact"], before["current_artifact"]);
    assert_eq!(
        after["assignments"][0]["observations"],
        before["assignments"][0]["observations"]
    );
    assert_eq!(
        after["assignments"][1]["deadline"],
        before["assignments"][0]["deadline"]
    );
    assert_eq!(after["assignments"][0]["state"], "superseded");
    assert_eq!(after["schema_version"], 2);
}

fn review_at_cap(f: &mut Fixture, finish_last: bool) -> (String, String) {
    let mut artifact = f.freeze();
    let mut packet = String::new();
    for round in 0..=1 {
        if round > 0 {
            fs::write(f.repo.join("file.txt"), "first repair\n").unwrap();
            artifact = f.freeze();
        }
        packet = f.packet(&artifact, round);
        for (prefix, agent) in [("A", "alpha"), ("B", "beta")] {
            let id = format!("{prefix}{round}");
            f.prepare(&id, agent, &packet);
            if finish_last || round == 0 || prefix == "A" {
                f.finish_invocation(&id);
                let mut review = f.review_spec(&id, &artifact, &packet);
                if round == 1 && prefix == "A" {
                    review["verdict"] = json!("changes_required");
                }
                f.apply("review import", review);
            }
        }
    }
    (artifact, packet)
}
fn extension(packet: &str, evidence: &str, previous: u64) -> Value {
    json!({"packet":packet,"previous_limit":previous,"new_limit":previous+1,
        "authority":"owner","decision_evidence":[evidence],
        "reason":"Owner explicitly permits one additional review after the retained capped result"})
}
#[test]
fn explicit_review_extension_preserves_contract_history_and_requires_fresh_review() {
    let mut f = Fixture::new();
    f.create();
    f.apply("task activate", json!({"reason":"start"}));
    let (artifact, packet) = review_at_cap(&mut f, true);
    let before = f.show();
    let profile_bytes = fs::read(&f.profile).unwrap();
    fs::write(f.repo.join("file.txt"), "second repair\n").unwrap();
    let selection = json!({"paths":[".gitignore","deleted.txt","file.txt"],"omissions":{},"acknowledged_sensitive":[],"quiescence":"writer stopped","atomic_required":false,"base":"HEAD"});
    f.reject("artifact freeze", selection.clone(), "round cap");
    let mut next_context = f.packet_spec(&artifact, 2);
    next_context["purpose"] = json!("writer_context");
    f.reject("packet seal", next_context.clone(), "round cap");
    let result = f.apply("task extend-review", extension(&packet, &artifact, 1));
    assert_eq!(result["effective_review_limit"], 2);
    let after = f.show();
    for field in [
        "spec",
        "profile",
        "profile_hash",
        "state",
        "reason",
        "artifacts",
        "current_artifact",
        "packets",
        "assignments",
        "reviews",
        "findings",
        "invalid_results",
        "completion",
    ] {
        assert_eq!(after[field], before[field], "changed {field}");
    }
    for (id, kind) in before["objects"].as_object().unwrap() {
        assert_eq!(&after["objects"][id], kind);
    }
    assert_eq!(fs::read(&f.profile).unwrap(), profile_bytes);
    assert_eq!(after["schema_version"], 3);
    assert_eq!(after["review_extensions"].as_array().unwrap().len(), 1);
    // An amendment grants no pass and cannot rewrite the existing verdict.
    f.reject("task complete", json!({"artifact":artifact,"criteria":{"C1":[artifact]},"checks":{"offline":[artifact]},"approvals":{"owner":[artifact]},"reason":"extension is not approval"}), "completion blocked");
    f.apply("packet seal", next_context);
    let repaired = f.apply("artifact freeze", selection)["artifact"]
        .as_str()
        .unwrap()
        .to_owned();
    assert_ne!(artifact, repaired);
    f.reject(
        "packet seal",
        f.packet_spec(&repaired, 1),
        "rounds must be sequential",
    );
    let next = f.packet(&repaired, 2);
    for (id, agent) in [("A2", "alpha"), ("B2", "beta")] {
        f.prepare(id, agent, &next);
        f.finish_invocation(id);
        f.review(id, &repaired, &next);
    }
    f.reject("artifact freeze", json!({}), "round cap");
    let first_amendment = f.show()["review_extensions"][0].clone();
    f.apply("task extend-review", extension(&next, &repaired, 2));
    assert_eq!(f.show()["review_extensions"][0], first_amendment);
    assert_eq!(f.show()["review_extensions"].as_array().unwrap().len(), 2);
    assert_eq!(f.complete(&repaired)["state"], "completed");
    f.reject(
        "task extend-review",
        extension(&next, &repaired, 3),
        "terminal",
    );
}
#[test]
fn review_extension_rejects_unauthorized_stale_incomplete_and_live_requests() {
    let mut f = Fixture::new();
    f.create();
    let a = f.freeze();
    let p = f.packet(&a, 0);
    f.reject(
        "task extend-review",
        extension(&p, &a, 1),
        "at effective cap",
    );
    for (id, agent) in [("A", "alpha"), ("B", "beta")] {
        f.prepare(id, agent, &p);
        f.finish_invocation(id);
        f.review(id, &a, &p);
    }
    fs::write(f.repo.join("file.txt"), "repair\n").unwrap();
    let a = f.freeze();
    let p = f.packet(&a, 1);
    f.prepare("A1", "alpha", &p);
    f.prepare("B1", "beta", &p);
    f.finish_invocation("A1");
    f.review("A1", &a, &p);
    let spec = extension(&p, &a, 1);
    f.reject(
        "task extend-review",
        spec.clone(),
        "finish every required reviewer",
    );
    f.finish_invocation("B1");
    f.reject(
        "task extend-review",
        spec.clone(),
        "finish every required reviewer",
    );
    f.review("B1", &a, &p);
    let before = f.show();
    let mut missing = spec.clone();
    missing.as_object_mut().unwrap().remove("decision_evidence");
    f.reject("task extend-review", missing, "missing field");
    for (field, value, error) in [
        (
            "decision_evidence",
            json!([]),
            "evidence references required",
        ),
        ("decision_evidence", json!(["unknown"]), "unknown evidence"),
        ("authority", json!("intruder"), "authority/actor"),
        ("previous_limit", json!(0), "stale previous"),
        ("packet", json!("old-packet"), "stale latest"),
        ("new_limit", json!(1), "exactly previous + 1"),
        ("new_limit", json!(0), "exactly previous + 1"),
        ("new_limit", json!(3), "exactly previous + 1"),
        ("reason", json!("  "), "reason must be nonempty"),
    ] {
        let mut bad = spec.clone();
        bad[field] = value;
        f.reject("task extend-review", bad, error);
    }
    let path = f.file(spec.clone());
    let unauthorized = Command::new(env!("CARGO_BIN_EXE_agents-collab"))
        .args([
            "task",
            "extend-review",
            "--json",
            "--actor",
            "intruder",
            "--key",
            "bad-actor",
            "--expect",
            &f.rev.to_string(),
        ])
        .arg("--record")
        .arg(&f.record)
        .arg("--input")
        .arg(path)
        .output()
        .unwrap();
    assert!(!unauthorized.status.success());
    assert!(
        body(&unauthorized)["error"]["message"]
            .as_str()
            .unwrap()
            .contains("authority/actor")
    );
    assert_eq!(f.show(), before);
    // Legitimately recorded live work on an older writer blocks even a completed capped round.
    // Use the engine's observation support for newly discovered liveness on a historical writer.
    let mut g = Fixture::new();
    g.create();
    let a0 = g.freeze();
    let mut context = g.packet_spec(&a0, 0);
    context["purpose"] = json!("writer_context");
    let wp = g.apply("packet seal", context)["packet"]
        .as_str()
        .unwrap()
        .to_owned();
    g.apply("assignment prepare", json!({"id":"W","packet":wp,"agent":"writer","role":"writer","editable_scope":["file.txt"],"output_destination":"private-writer"}));
    g.finish_invocation("W");
    let (a, p) = review_at_cap(&mut g, true);
    g.apply("assignment observe", g.receipt("W", "running"));
    g.reject(
        "task extend-review",
        extension(&p, &a, 1),
        "nonterminal invocation",
    );
    g.apply("task cancel", json!({"reason":"owner cancels"}));
    g.reject("task extend-review", extension(&p, &a, 1), "terminal");
}
#[test]
fn review_extension_upgrade_faults_idempotency_and_handoff_never_downgrade() {
    for prior_version in [1, 2] {
        let mut f = quota_fixture();
        f.create();
        let (a, p) = review_at_cap(&mut f, true);
        // Exercise the actual historical SQL constraints and state bodies.
        let db = rusqlite::Connection::open(f.record.join("state.sqlite3")).unwrap();
        let mut state = f.show();
        state["schema_version"] = json!(prior_version);
        db.execute_batch(&format!("ALTER TABLE state RENAME TO old_state; CREATE TABLE state (singleton INTEGER PRIMARY KEY CHECK(singleton=1), schema_version INTEGER NOT NULL CHECK(schema_version IN ({})), revision INTEGER NOT NULL, body TEXT NOT NULL); INSERT INTO state SELECT singleton,{},revision,body FROM old_state; DROP TABLE old_state;", if prior_version == 1 { "1" } else { "1,2" }, prior_version)).unwrap();
        db.execute(
            "UPDATE state SET body=?",
            [serde_json::to_string(&state).unwrap()],
        )
        .unwrap();
        let before = f.show();
        let input = f.file(extension(&p, &a, 1));
        let expected = f.rev;
        let failed = execute(
            "task extend-review",
            &f.record,
            Some(&input),
            Some("extension"),
            Some(expected),
            None,
            Some("before-commit"),
        );
        assert!(!failed.status.success());
        assert_eq!(f.show(), before);
        let version: i64 = db
            .query_row("SELECT schema_version FROM state", [], |r| r.get(0))
            .unwrap();
        assert_eq!(version, prior_version);
        let committed = execute(
            "task extend-review",
            &f.record,
            Some(&input),
            Some("extension"),
            Some(expected),
            None,
            Some("after-commit"),
        );
        assert!(!committed.status.success());
        assert_eq!(f.show()["schema_version"], 3);
        let replay = good(&execute(
            "task extend-review",
            &f.record,
            Some(&input),
            Some("extension"),
            Some(expected),
            None,
            None,
        ));
        f.rev = replay["revision"].as_u64().unwrap();
        assert_eq!(f.show()["review_extensions"].as_array().unwrap().len(), 1);
        let version: i64 = db
            .query_row("SELECT schema_version FROM state", [], |r| r.get(0))
            .unwrap();
        assert_eq!(version, 3); // prior engines admit only 1/2 before decoding state
        if let Some(old_binary) = std::env::var_os("AGENTS_COLLAB_OLD_TEST_BINARY") {
            let before_bytes = fs::read(f.record.join("state.sqlite3")).unwrap();
            let old = Command::new(old_binary)
                .args(["task", "show", "--json", "--record"])
                .arg(&f.record)
                .output()
                .unwrap();
            assert!(!old.status.success());
            assert!(
                body(&old)["error"]["message"]
                    .as_str()
                    .unwrap()
                    .contains("unsupported schema")
            );
            assert_eq!(
                fs::read(f.record.join("state.sqlite3")).unwrap(),
                before_bytes
            );
        }
        let stale = execute(
            "task extend-review",
            &f.record,
            Some(&input),
            Some("different-key"),
            Some(expected),
            None,
            None,
        );
        assert!(
            body(&stale)["error"]["message"]
                .as_str()
                .unwrap()
                .contains("stale revision")
        );
        let mut altered = extension(&p, &a, 1);
        altered["reason"] = json!("different decision");
        let changed_input = f.file(altered);
        let conflict = execute(
            "task extend-review",
            &f.record,
            Some(&changed_input),
            Some("extension"),
            Some(expected),
            None,
            None,
        );
        assert!(
            body(&conflict)["error"]["message"]
                .as_str()
                .unwrap()
                .contains("idempotency key conflicts")
        );
        fs::write(f.repo.join("file.txt"), "additional repair\n").unwrap();
        let new_artifact = f.freeze();
        let packet = f.packet(&new_artifact, 2);
        f.prepare("A2", "alpha", &packet);
        interrupt_absent(&mut f, "A2");
        f.apply(
            "assignment handoff",
            handoff_spec("A2", "new-codex", &packet, &new_artifact),
        );
        assert_eq!(f.show()["schema_version"], 3);
        let version: i64 = db
            .query_row("SELECT schema_version FROM state", [], |r| r.get(0))
            .unwrap();
        assert_eq!(version, 3);
    }
}

fn head(repo: &Path) -> String {
    let out = Command::new("git")
        .arg("-C")
        .arg(repo)
        .args(["rev-parse", "HEAD"])
        .output()
        .unwrap();
    assert!(out.status.success());
    String::from_utf8(out.stdout).unwrap().trim().to_owned()
}
fn accept_spec(f: &Fixture, artifact: &str) -> Value {
    json!({"artifact":artifact,"commit":head(&f.repo),"authority":"owner",
        "decision_evidence":[artifact],"reason":"Explicitly bind reviewed staged work to its descendant commit"})
}
fn passing_pair(f: &mut Fixture, artifact: &str, round: u64) -> String {
    let packet = f.packet(artifact, round);
    for (prefix, agent) in [("A", "alpha"), ("B", "beta")] {
        let id = format!("{prefix}{round}");
        f.prepare(&id, agent, &packet);
        f.finish_invocation(&id);
        f.review(&id, artifact, &packet);
    }
    packet
}
fn staged_review(omitted: bool) -> (Fixture, String) {
    let mut f = Fixture::new();
    f.create();
    f.apply("task activate", json!({"reason":"start"}));
    fs::write(f.repo.join("file.txt"), "reviewed staged change\n").unwrap();
    git(&f.repo, &["add", "file.txt"]);
    let a = if omitted {
        f.apply("artifact freeze", json!({"paths":["file.txt"],"omissions":{".gitignore":"unchanged infrastructure","deleted.txt":"unchanged fixture"},"acknowledged_sensitive":[],"quiescence":"writer stopped","atomic_required":false,"base":"HEAD"}))["artifact"].as_str().unwrap().to_owned()
    } else {
        f.freeze()
    };
    passing_pair(&mut f, &a, 0);
    (f, a)
}
fn completion_spec(a: &str) -> Value {
    json!({"artifact":a,"criteria":{"C1":[a]},"checks":{"offline":[a]},"approvals":{"owner":[a]},"reason":"Complete reviewed work"})
}
#[test]
fn explicit_commit_acceptance_preserves_history_and_closes_blocked_task() {
    let (mut f, a) = staged_review(true);
    git(&f.repo, &["commit", "-qm", "reviewed change"]);
    f.reject(
        "task complete",
        completion_spec(&a),
        "live source identity changed",
    );
    f.apply("task block", json!({"reason":"post-commit identity drift"}));
    let before = f.show();
    let original_objects: Vec<_> = before["objects"]
        .as_object()
        .unwrap()
        .keys()
        .map(|id| {
            (
                id.clone(),
                fs::read(f.record.join("objects").join(id)).unwrap(),
            )
        })
        .collect();
    let accepted = f.apply("task accept-commit", accept_spec(&f, &a));
    assert!(accepted["commit_acceptance"].is_string());
    let after = f.show();
    for field in [
        "spec",
        "profile",
        "profile_hash",
        "created_at",
        "state",
        "reason",
        "artifacts",
        "current_artifact",
        "packets",
        "assignments",
        "reviews",
        "findings",
        "invalid_results",
        "completion",
        "review_extensions",
    ] {
        assert_eq!(after[field], before[field], "changed {field}");
    }
    assert_eq!(
        &after["events"].as_array().unwrap()[..before["events"].as_array().unwrap().len()],
        before["events"].as_array().unwrap()
    );
    for (id, bytes) in original_objects {
        assert_eq!(after["objects"][&id], before["objects"][&id]);
        assert_eq!(fs::read(f.record.join("objects").join(id)).unwrap(), bytes);
    }
    assert_eq!(after["schema_version"], 4);
    assert_eq!(after["commit_acceptances"].as_array().unwrap().len(), 1);
    f.reject("task accept-commit", accept_spec(&f, &a), "already has");
    f.reject("task complete", completion_spec(&a), "only active");
    f.apply(
        "task reconcile",
        json!({"reason":"verify retained binding"}),
    );
    f.apply(
        "task activate",
        json!({"reason":"explicitly resume after acceptance"}),
    );
    let checked = good(&execute(
        "task check",
        &f.record,
        None,
        None,
        None,
        None,
        None,
    ));
    assert_eq!(checked["completion_blockers"], json!([]));
    assert_eq!(f.complete(&a)["state"], "completed");
    f.reject("task accept-commit", accept_spec(&f, &a), "terminal");
}

#[test]
fn commit_acceptance_rejects_omitted_tree_drift_unstaged_work_and_hidden_dirty_files() {
    for scenario in [
        "omitted-commit",
        "unstaged-review",
        "unstaged-mode",
        "dirty",
        "untracked",
        "assume-unchanged",
        "skip-worktree",
        "wrong-head",
        "unrelated",
        "changed-stage",
        "missing-source",
        "ignored-selected",
    ] {
        let (mut f, a) = if ["unstaged-review", "unstaged-mode", "ignored-selected"]
            .contains(&scenario)
        {
            let mut f = Fixture::new();
            f.create();
            f.apply("task activate", json!({"reason":"start"}));
            if scenario == "unstaged-review" {
                fs::write(f.repo.join("file.txt"), "reviewed but not staged\n").unwrap();
            } else if scenario == "unstaged-mode" {
                fs::set_permissions(f.repo.join("file.txt"), fs::Permissions::from_mode(0o755))
                    .unwrap();
            } else {
                fs::write(f.repo.join("ignored.txt"), "ignored evidence\n").unwrap();
            }
            let a = if scenario == "ignored-selected" {
                f.apply("artifact freeze", json!({"paths":[".gitignore","deleted.txt","file.txt","ignored.txt"],"omissions":{},"acknowledged_sensitive":[],"quiescence":"writer stopped","atomic_required":false,"base":"HEAD"}))["artifact"].as_str().unwrap().to_owned()
            } else {
                f.freeze()
            };
            passing_pair(&mut f, &a, 0);
            if scenario != "ignored-selected" {
                git(&f.repo, &["add", "file.txt"]);
            }
            (f, a)
        } else {
            staged_review(true)
        };
        if scenario == "omitted-commit" {
            fs::write(f.repo.join("deleted.txt"), "unreviewed omitted change\n").unwrap();
            git(&f.repo, &["add", "deleted.txt"]);
        }
        let old_head = head(&f.repo);
        git(&f.repo, &["commit", "--allow-empty", "-qm", "commit"]);
        let mut input = accept_spec(&f, &a);
        let expected = match scenario {
            "omitted-commit" | "unstaged-review" | "unstaged-mode" => {
                "complete frozen index changed"
            }
            "dirty" => {
                fs::write(f.repo.join("deleted.txt"), "dirty omitted file\n").unwrap();
                "tracked working bytes"
            }
            "untracked" => {
                fs::write(f.repo.join("extra.txt"), "extra\n").unwrap();
                "requires clean"
            }
            "assume-unchanged" | "skip-worktree" => {
                git(
                    &f.repo,
                    &["update-index", &format!("--{scenario}"), "deleted.txt"],
                );
                fs::write(f.repo.join("deleted.txt"), "hidden dirty omitted file\n").unwrap();
                "tracked working bytes"
            }
            "wrong-head" => {
                input["commit"] = json!(old_head);
                "current HEAD"
            }
            "unrelated" => {
                let tree = Command::new("git")
                    .arg("-C")
                    .arg(&f.repo)
                    .args(["rev-parse", "HEAD^{tree}"])
                    .output()
                    .unwrap();
                let out = Command::new("git")
                    .arg("-C")
                    .arg(&f.repo)
                    .args([
                        "commit-tree",
                        String::from_utf8(tree.stdout).unwrap().trim(),
                        "-m",
                        "unrelated root",
                    ])
                    .output()
                    .unwrap();
                assert!(out.status.success());
                let commit = String::from_utf8(out.stdout).unwrap();
                git(&f.repo, &["reset", "--hard", commit.trim()]);
                input["commit"] = json!(head(&f.repo));
                "Git inspection failed"
            }
            "changed-stage" => {
                fs::write(f.repo.join("deleted.txt"), "different stage\n").unwrap();
                git(&f.repo, &["add", "deleted.txt"]);
                "complete frozen index changed"
            }
            "missing-source" => {
                fs::rename(&f.repo, f.repo.with_file_name("moved")).unwrap();
                "No such file"
            }
            "ignored-selected" => {
                fs::write(f.repo.join("ignored.txt"), "changed ignored evidence\n").unwrap();
                "selected reviewed working"
            }
            _ => unreachable!(),
        };
        let before = f.show();
        f.reject("task accept-commit", input, expected);
        assert_eq!(f.show(), before, "failed acceptance mutated {scenario}");
    }
}

#[test]
fn acceptance_handles_staged_deletion_executable_and_symlink_and_rejects_later_drift() {
    let mut f = Fixture::new();
    f.create();
    f.apply("task activate", json!({"reason":"start"}));
    fs::remove_file(f.repo.join("deleted.txt")).unwrap();
    fs::set_permissions(f.repo.join("file.txt"), fs::Permissions::from_mode(0o755)).unwrap();
    symlink("file.txt", f.repo.join("link.txt")).unwrap();
    git(&f.repo, &["add", "-A"]);
    let a = f.apply("artifact freeze", json!({"paths":[".gitignore","deleted.txt","file.txt","link.txt"],"omissions":{},"acknowledged_sensitive":[],"quiescence":"writer stopped","atomic_required":false,"base":"HEAD"}))["artifact"].as_str().unwrap().to_owned();
    passing_pair(&mut f, &a, 0);
    git(&f.repo, &["commit", "-qm", "reviewed types and modes"]);
    f.apply("task accept-commit", accept_spec(&f, &a));
    for scenario in ["mode", "link", "deletion", "head"] {
        match scenario {
            "mode" => {
                fs::set_permissions(f.repo.join("file.txt"), fs::Permissions::from_mode(0o644))
                    .unwrap()
            }
            "link" => {
                fs::remove_file(f.repo.join("link.txt")).unwrap();
                symlink("deleted.txt", f.repo.join("link.txt")).unwrap();
            }
            "deletion" => fs::write(f.repo.join("deleted.txt"), "restored\n").unwrap(),
            "head" => git(&f.repo, &["commit", "--allow-empty", "-qm", "later commit"]),
            _ => unreachable!(),
        }
        let check = good(&execute(
            "task check",
            &f.record,
            None,
            None,
            None,
            None,
            None,
        ));
        assert!(!check["completion_blockers"].as_array().unwrap().is_empty());
        let input = f.file(completion_spec(&a));
        assert!(
            !execute(
                "task complete",
                &f.record,
                Some(&input),
                Some(scenario),
                Some(f.rev),
                None,
                None
            )
            .status
            .success()
        );
        f.apply("task block", json!({"reason":"drift observed"}));
        for cmd in ["task activate", "task reconcile"] {
            let input = f.file(json!({"reason":"must verify binding"}));
            assert!(
                !execute(
                    cmd,
                    &f.record,
                    Some(&input),
                    Some(&format!("{cmd}-{scenario}")),
                    Some(f.rev),
                    None,
                    None
                )
                .status
                .success()
            );
        }
        match scenario {
            "mode" => {
                fs::set_permissions(f.repo.join("file.txt"), fs::Permissions::from_mode(0o755))
                    .unwrap()
            }
            "link" => {
                fs::remove_file(f.repo.join("link.txt")).unwrap();
                symlink("file.txt", f.repo.join("link.txt")).unwrap();
            }
            "deletion" => fs::remove_file(f.repo.join("deleted.txt")).unwrap(),
            "head" => git(&f.repo, &["reset", "--hard", "HEAD~1"]),
            _ => unreachable!(),
        }
        f.apply(
            "task activate",
            json!({"reason":"original bound source restored"}),
        );
    }
    assert_eq!(f.complete(&a)["state"], "completed");
}

#[test]
fn acceptance_requires_authority_current_artifact_reviews_and_all_assignment_gates() {
    let (mut f, a) = staged_review(false);
    git(&f.repo, &["commit", "-qm", "reviewed"]);
    for (field, value, error) in [
        ("authority", json!("stranger"), "authority/actor"),
        ("artifact", json!("wrong"), "artifact mismatch"),
        ("reason", json!(" "), "nonempty"),
        ("decision_evidence", json!([]), "evidence references"),
        ("commit", json!(&head(&f.repo)[..8]), "exact full commit"),
    ] {
        let mut spec = accept_spec(&f, &a);
        spec[field] = value;
        f.reject("task accept-commit", spec, error);
    }
    for state in [
        "prepared",
        "launching",
        "running",
        "unknown",
        "blocked",
        "interrupted",
    ] {
        let mut f = Fixture::new();
        f.create();
        f.apply("task activate", json!({"reason":"start"}));
        fs::write(f.repo.join("file.txt"), "staged change\n").unwrap();
        git(&f.repo, &["add", "file.txt"]);
        let a = f.freeze();
        let packet = f.packet(&a, 0);
        f.prepare("A", "alpha", &packet);
        f.finish_invocation("A");
        f.review("A", &a, &packet);
        f.prepare("extra", "beta", &packet);
        if state != "prepared" {
            f.apply("assignment observe", f.receipt("extra", "launching"));
            if state != "launching" {
                f.apply("assignment observe", f.receipt("extra", state));
            }
        }
        git(&f.repo, &["commit", "-qm", "reviewed"]);
        f.reject(
            "task accept-commit",
            accept_spec(&f, &a),
            "commit acceptance blocked",
        );
    }
    for verdict in ["missing", "changes_required", "material"] {
        let mut f = Fixture::new();
        f.create();
        f.apply("task activate", json!({"reason":"start"}));
        let a = f.freeze();
        let p = f.packet(&a, 0);
        for (id, agent) in [("A", "alpha"), ("B", "beta")] {
            f.prepare(id, agent, &p);
            f.finish_invocation(id);
            if verdict == "missing" && id == "B" {
                continue;
            }
            let mut r = f.review_spec(id, &a, &p);
            if id == "A" && verdict == "changes_required" {
                r["verdict"] = json!("changes_required");
            }
            if id == "A" && verdict == "material" {
                r["verdict"] = json!("changes_required");
                r["findings"] = json!([{"id":"F1","location":"file.txt","scenario":"synthetic material risk","evidence":"fixture","uncertainty":"none","material":true,"recommendation":"resolve"}]);
            }
            f.apply("review import", r);
        }
        git(&f.repo, &["commit", "--allow-empty", "-qm", "descendant"]);
        f.reject(
            "task accept-commit",
            accept_spec(&f, &a),
            "commit acceptance blocked",
        );
    }
}

#[test]
fn acceptance_migrates_legacy_formats_atomically_and_replays_without_duplicate_binding() {
    for prior in [1, 2, 3] {
        let (mut f, a) = staged_review(false);
        let db = rusqlite::Connection::open(f.record.join("state.sqlite3")).unwrap();
        let mut state = f.show();
        state["schema_version"] = json!(prior);
        let versions = (1..=prior)
            .map(|n| n.to_string())
            .collect::<Vec<_>>()
            .join(",");
        db.execute_batch(&format!("ALTER TABLE state RENAME TO old_state; CREATE TABLE state (singleton INTEGER PRIMARY KEY CHECK(singleton=1), schema_version INTEGER NOT NULL CHECK(schema_version IN ({versions})), revision INTEGER NOT NULL, body TEXT NOT NULL); INSERT INTO state SELECT singleton,{prior},revision,body FROM old_state; DROP TABLE old_state;")).unwrap();
        db.execute(
            "UPDATE state SET body=?",
            [serde_json::to_string(&state).unwrap()],
        )
        .unwrap();
        git(&f.repo, &["commit", "-qm", "reviewed"]);
        let before = f.show();
        let input = f.file(accept_spec(&f, &a));
        let expected = f.rev;
        let failed = execute(
            "task accept-commit",
            &f.record,
            Some(&input),
            Some("accept"),
            Some(expected),
            None,
            Some("before-commit"),
        );
        assert!(!failed.status.success());
        assert_eq!(f.show(), before);
        let version: i64 = db
            .query_row("SELECT schema_version FROM state", [], |r| r.get(0))
            .unwrap();
        assert_eq!(version, prior);
        let committed = execute(
            "task accept-commit",
            &f.record,
            Some(&input),
            Some("accept"),
            Some(expected),
            None,
            Some("after-commit"),
        );
        assert!(!committed.status.success());
        let replay = good(&execute(
            "task accept-commit",
            &f.record,
            Some(&input),
            Some("accept"),
            Some(expected),
            None,
            None,
        ));
        f.rev = replay["revision"].as_u64().unwrap();
        assert_eq!(f.show()["commit_acceptances"].as_array().unwrap().len(), 1);
        let version: i64 = db
            .query_row("SELECT schema_version FROM state", [], |r| r.get(0))
            .unwrap();
        assert_eq!(version, 4);
        let stale = execute(
            "task accept-commit",
            &f.record,
            Some(&input),
            Some("stale"),
            Some(expected),
            None,
            None,
        );
        assert!(
            body(&stale)["error"]["message"]
                .as_str()
                .unwrap()
                .contains("stale revision")
        );
        let mut altered = accept_spec(&f, &a);
        altered["reason"] = json!("different request");
        let altered = f.file(altered);
        let conflict = execute(
            "task accept-commit",
            &f.record,
            Some(&altered),
            Some("accept"),
            Some(expected),
            None,
            None,
        );
        assert!(
            body(&conflict)["error"]["message"]
                .as_str()
                .unwrap()
                .contains("idempotency key conflicts")
        );
        if let Some(old) = std::env::var_os("AGENTS_COLLAB_PRE_ACCEPT_TEST_BINARY") {
            let bytes = fs::read(f.record.join("state.sqlite3")).unwrap();
            let out = Command::new(old)
                .args(["task", "show", "--json", "--record"])
                .arg(&f.record)
                .output()
                .unwrap();
            assert!(!out.status.success());
            assert!(
                body(&out)["error"]["message"]
                    .as_str()
                    .unwrap()
                    .contains("unsupported schema")
            );
            assert_eq!(fs::read(f.record.join("state.sqlite3")).unwrap(), bytes);
        }
        // Read-only frozen evidence remains usable even if the checkout vanishes.
        fs::rename(&f.repo, f.repo.with_file_name("moved")).unwrap();
        assert_eq!(f.show()["artifacts"], before["artifacts"]);
        let p =
            f.file(json!({"fields":["commit_acceptances","current_commit_acceptance","reviews"]}));
        good(&execute(
            "task export",
            &f.record,
            Some(&p),
            None,
            None,
            None,
            None,
        ));
    }
}

#[test]
fn new_artifact_invalidates_binding_and_later_review_extension_never_downgrades_format() {
    let (mut f, a) = staged_review(false);
    git(&f.repo, &["commit", "-qm", "reviewed"]);
    f.apply("task accept-commit", accept_spec(&f, &a));
    let bindings = f.show()["commit_acceptances"].clone();
    fs::write(f.repo.join("file.txt"), "new work\n").unwrap();
    let next = f.freeze();
    assert_ne!(next, a);
    assert!(f.show()["current_commit_acceptance"].is_null());
    assert_eq!(f.show()["commit_acceptances"], bindings);
    f.reject(
        "task complete",
        completion_spec(&next),
        "completion blocked",
    );
    let p = passing_pair(&mut f, &next, 1);
    f.apply("task extend-review", extension(&p, &next, 1));
    assert_eq!(f.show()["schema_version"], 4);
    let db = rusqlite::Connection::open(f.record.join("state.sqlite3")).unwrap();
    let v: i64 = db
        .query_row("SELECT schema_version FROM state", [], |r| r.get(0))
        .unwrap();
    assert_eq!(v, 4);
    assert_eq!(f.complete(&next)["state"], "completed");
}

#[test]
fn acceptance_double_scan_rejects_concurrent_omitted_worktree_change() {
    use std::io::{BufRead, BufReader};
    let (mut f, a) = staged_review(true);
    git(&f.repo, &["commit", "-qm", "reviewed"]);
    let before = f.show();
    let input = f.file(accept_spec(&f, &a));
    let mut child = Command::new(env!("CARGO_BIN_EXE_agents-collab"))
        .args(["task", "accept-commit", "--json", "--record"])
        .arg(&f.record)
        .arg("--input")
        .arg(input)
        .args([
            "--key",
            "concurrent-accept",
            "--actor",
            "owner",
            "--expect",
            &f.rev.to_string(),
        ])
        .env("AGENTS_COLLAB_ACCEPT_COMMIT_PAUSE", "test")
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped())
        .spawn()
        .unwrap();
    let mut line = String::new();
    BufReader::new(child.stderr.take().unwrap())
        .read_line(&mut line)
        .unwrap();
    assert!(line.contains("accept-commit-scanned-test-gate"));
    fs::write(f.repo.join("deleted.txt"), "concurrent omitted change\n").unwrap();
    let out = child.wait_with_output().unwrap();
    assert!(!out.status.success());
    assert!(
        body(&out)["error"]["message"]
            .as_str()
            .unwrap()
            .contains("tracked working bytes")
    );
    assert_eq!(f.show(), before);
}

#[test]
fn acceptance_rejects_head_tree_mismatch_unstaged_only_evidence_and_filesystem_aliases() {
    for scenario in ["tree", "unstaged-only", "ignored", "hardlink"] {
        let (mut f, a) = if scenario == "tree" {
            staged_review(true)
        } else {
            let mut f = Fixture::new();
            f.create();
            f.apply("task activate", json!({"reason":"start"}));
            if scenario == "unstaged-only" {
                fs::write(f.repo.join("file.txt"), "unstaged evidence\n").unwrap();
            } else if scenario == "ignored" {
                fs::write(f.repo.join("ignored.txt"), "ignored evidence\n").unwrap();
            } else {
                fs::remove_file(f.repo.join("deleted.txt")).unwrap();
                fs::hard_link(f.repo.join("file.txt"), f.repo.join("deleted.txt")).unwrap();
                git(&f.repo, &["add", "deleted.txt"]);
            }
            let a = if scenario == "ignored" {
                f.apply("artifact freeze", json!({"paths":[".gitignore","deleted.txt","file.txt","ignored.txt"],"omissions":{},"acknowledged_sensitive":[],"quiescence":"writer stopped","atomic_required":false,"base":"HEAD"}))["artifact"].as_str().unwrap().to_owned()
            } else {
                f.freeze()
            };
            passing_pair(&mut f, &a, 0);
            (f, a)
        };
        let expected = if scenario == "tree" {
            let reviewed_index = f.inputs.join("reviewed-index");
            fs::copy(f.repo.join(".git/index"), &reviewed_index).unwrap();
            fs::write(f.repo.join("deleted.txt"), "unreviewed tree content\n").unwrap();
            git(&f.repo, &["add", "deleted.txt"]);
            git(&f.repo, &["commit", "-qm", "different tree"]);
            fs::copy(reviewed_index, f.repo.join(".git/index")).unwrap();
            fs::write(f.repo.join("deleted.txt"), "old\n").unwrap();
            "entire committed tree differs"
        } else {
            if scenario == "unstaged-only" {
                git(&f.repo, &["restore", "file.txt"]);
            }
            git(&f.repo, &["commit", "--allow-empty", "-qm", "descendant"]);
            match scenario {
                "unstaged-only" => "selected reviewed working bytes",
                "ignored" => "selected reviewed work was not staged",
                "hardlink" => "unsafe filesystem path alias",
                _ => unreachable!(),
            }
        };
        let before = f.show();
        f.reject("task accept-commit", accept_spec(&f, &a), expected);
        assert_eq!(before, f.show());
    }
}

const WRITER_PARTIAL_WORK: &str = r#"{"paths":[".gitignore","deleted.txt","file.txt"],"omissions":{},"acknowledged_sensitive":[],"quiescence":"original absent; source quiescent","atomic_required":false,"base":"HEAD"}"#;

fn ok_check(f: &Fixture) {
    assert_eq!(good(&check_record(f))["committed_status"], "verified");
}

fn writer_context_packet(f: &mut Fixture, artifact: &str) -> String {
    let mut spec = f.packet_spec(artifact, 0);
    spec["purpose"] = json!("writer_context");
    spec["neutral_initial"] = json!(false);
    f.apply("packet seal", spec)["packet"]
        .as_str()
        .unwrap()
        .to_string()
}

#[test]
fn original_deadline_binds_to_its_committed_launch_before_first_handoff() {
    let mut f = quota_fixture();
    f.create();
    f.apply("task activate", json!({"reason":"synthetic authorization"}));
    let a = f.freeze();
    let p = f.packet(&a, 0);
    f.prepare("review-a", "alpha", &p);
    // The launch intent commits its authoritative launch time and deadline.
    let launch = f.apply("assignment observe", f.receipt("review-a", "launching"));
    let launch_at = launch["launch_at"].as_u64().unwrap();
    let deadline = launch["deadline"].as_u64().unwrap();
    // The synthetic profile gives reviewers ten minutes.
    assert_eq!(deadline, launch_at + 600);
    let mut receipt = f.receipt("review-a", "interrupted");
    receipt["absence_established"] = json!(true);
    f.apply("assignment observe", receipt);
    ok_check(&f);
    let intact = cached_body(&f);
    let original: Value = serde_json::from_str(&intact).unwrap();
    assert!(original["schema_version"].as_u64().unwrap() < 9);
    assert_eq!(original["assignments"][0]["launch_at"], launch_at);
    assert_eq!(original["assignments"][0]["deadline"], deadline);
    // Before the first handoff, the cached original deadline drifts later,
    // alone or together with a matching cached launch time.
    let error = "cached launch time or deadline differs from its committed launch";
    let handoff = handoff_spec("review-a", "review-codex", &p, &a);
    let mut later = original.clone();
    later["assignments"][0]["deadline"] = json!(deadline + 3600);
    let mut shifted = later.clone();
    shifted["assignments"][0]["launch_at"] = json!(launch_at + 3600);
    for tampered in [later, shifted] {
        refuse_cached(
            &mut f,
            &tampered,
            error,
            "assignment handoff",
            handoff.clone(),
        );
    }
    // Intact control: the replacement inherits the committed deadline.
    save_body(&f, &intact);
    let result = f.apply("assignment handoff", handoff);
    assert_eq!(result["deadline"], deadline);
    assert_eq!(result["deadline_basis"], "committed-launch");
    assert!(result.get("handoff_at").is_none());
    assert_eq!(f.show()["assignments"][1]["deadline"], deadline);
    ok_check(&f);
    let relaunch = f.apply("assignment observe", f.receipt("review-codex", "launching"));
    assert_eq!(relaunch["deadline"], deadline);
    f.apply("assignment observe", f.receipt("review-codex", "completed"));
    ok_check(&f);
}

#[test]
fn older_launch_without_committed_deadline_caps_the_inherited_deadline() {
    let mut f = quota_fixture();
    f.create();
    f.apply("task activate", json!({"reason":"synthetic authorization"}));
    let a = f.freeze();
    let p = f.packet(&a, 0);
    f.prepare("review-a", "alpha", &p);
    interrupt_absent(&mut f, "review-a");
    // Rewrite the committed launch response to the shape older binaries
    // committed, without a launch time or deadline.
    let state: Value = serde_json::from_str(&cached_body(&f)).unwrap();
    let raw = state["assignments"][0]["observations"][0]["raw"].clone();
    let key = state["events"]
        .as_array()
        .unwrap()
        .iter()
        .find(|e| e["input_hash"] == raw)
        .unwrap()["operation"]
        .as_str()
        .unwrap()
        .to_string();
    let db = rusqlite::Connection::open(f.record.join("state.sqlite3")).unwrap();
    let response: String = db
        .query_row("SELECT response FROM operations WHERE key=?", [&key], |r| {
            r.get(0)
        })
        .unwrap();
    let mut older: Value = serde_json::from_str(&response).unwrap();
    assert!(older["result"]["launch_at"].is_u64());
    older["result"] = json!({"recorded": true});
    db.execute(
        "UPDATE operations SET response=? WHERE key=?",
        [serde_json::to_string(&older).unwrap(), key],
    )
    .unwrap();
    // The older record stays readable and verifiable.
    ok_check(&f);
    // Its cached deadline has no committed evidence. A later cached value is
    // not detectable, but it grants the replacement no time past the handoff.
    let mut cached: Value = serde_json::from_str(&cached_body(&f)).unwrap();
    let untrusted = cached["assignments"][0]["deadline"].as_u64().unwrap() + 1_000_000;
    cached["assignments"][0]["deadline"] = json!(untrusted);
    save_body(&f, &serde_json::to_string(&cached).unwrap());
    ok_check(&f);
    let result = f.apply(
        "assignment handoff",
        handoff_spec("review-a", "review-codex", &p, &a),
    );
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_secs();
    assert_eq!(result["deadline_basis"], "capped-at-handoff");
    let at = result["handoff_at"].as_u64().unwrap();
    let inherited = result["deadline"].as_u64().unwrap();
    assert!(inherited <= at && at <= now);
    let after = f.show();
    assert_eq!(after["assignments"][1]["deadline"], inherited);
    // The superseded original keeps its unverified cached value.
    assert_eq!(after["assignments"][0]["deadline"], untrusted);
    ok_check(&f);
    f.finish_invocation("review-codex");
    ok_check(&f);
}

#[test]
fn accepted_review_membership_binds_cached_reviews_before_handoff() {
    let mut f = quota_fixture();
    f.create();
    f.apply("task activate", json!({"reason":"synthetic authorization"}));
    let a = f.freeze();
    let p = f.packet(&a, 0);
    f.prepare("review-a", "alpha", &p);
    f.finish_invocation("review-a");
    f.review("review-a", &a, &p);
    ok_check(&f);
    let intact = cached_body(&f);
    let original: Value = serde_json::from_str(&intact).unwrap();
    assert!(original["schema_version"].as_u64().unwrap() < 9);
    let error = "cached reviews differ from their committed imports";
    let mut interrupted = f.receipt("review-a", "interrupted");
    interrupted["absence_established"] = json!(true);
    // A stale snapshot without the accepted review would let the live rules
    // record a new interruption, and then a handoff, for that reviewer.
    let mut omitted = original.clone();
    omitted["reviews"] = json!([]);
    omitted["findings"] = json!([]);
    // Membership moved to an assignment that has no accepted import.
    let mut moved = original.clone();
    moved["reviews"][0]["spec"]["assignment"] = json!("review-b");
    for tampered in [omitted, moved] {
        refuse_cached(
            &mut f,
            &tampered,
            error,
            "assignment observe",
            interrupted.clone(),
        );
    }
    // Intact controls: the accepted reviewer cannot be observed again or
    // handed off, and the remaining reviewer completes the task.
    save_body(&f, &intact);
    f.reject(
        "assignment observe",
        interrupted,
        "valid result already imported",
    );
    f.reject(
        "assignment handoff",
        handoff_spec("review-a", "review-codex", &p, &a),
        "only an interrupted",
    );
    f.prepare("review-b", "beta", &p);
    f.finish_invocation("review-b");
    f.review("review-b", &a, &p);
    ok_check(&f);
    assert_eq!(f.complete(&a)["state"], "completed");
    ok_check(&f);
}

#[test]
fn two_stage_history_binds_cached_stage_before_handoff() {
    let mut f = quota_fixture();
    f.create();
    f.apply("task activate", json!({"reason":"synthetic authorization"}));
    let a = f.freeze();
    let p1 = writer_context_packet(&mut f, &a);
    f.apply("assignment prepare", json!({"id":"write-a","packet":p1,"agent":"writer","role":"writer","editable_scope":["file.txt"],"output_destination":"write-a-result"}));
    interrupt_absent(&mut f, "write-a");
    // A second stage: a new artifact and its review packet.
    fs::write(f.repo.join("file.txt"), "partial writer output\n").unwrap();
    let b = f.freeze();
    let p2 = f.packet(&b, 0);
    ok_check(&f);
    let intact = cached_body(&f);
    let original: Value = serde_json::from_str(&intact).unwrap();
    assert_eq!(original["packets"].as_array().unwrap().len(), 2);
    assert_eq!(original["current_artifact"], b);
    let mut writer_handoff = handoff_spec("write-a", "write-codex", &p1, &a);
    writer_handoff["partial_work"] = serde_json::from_str(WRITER_PARTIAL_WORK).unwrap();
    let reversed = Value::Array(vec![
        original["packets"][1].clone(),
        original["packets"][0].clone(),
    ]);
    // Stale stage data that would let the live rules continue the first stage.
    let mut stale = original.clone();
    stale["current_artifact"] = json!(a);
    stale["packets"] = reversed.clone();
    refuse_cached(
        &mut f,
        &stale,
        "cached artifact stage differs from its committed freeze results",
        "assignment handoff",
        writer_handoff.clone(),
    );
    // Seal order alone changed.
    let mut reordered = original.clone();
    reordered["packets"] = reversed;
    refuse_cached(
        &mut f,
        &reordered,
        "cached packet differs from its sealed source or its committed seal order",
        "assignment handoff",
        writer_handoff.clone(),
    );
    // Intact control: the earlier stage cannot continue, the current one can.
    save_body(&f, &intact);
    f.reject(
        "assignment handoff",
        writer_handoff,
        "stale/mismatched handoff packet",
    );
    f.prepare("review-a", "alpha", &p2);
    interrupt_absent(&mut f, "review-a");
    let result = f.apply(
        "assignment handoff",
        handoff_spec("review-a", "review-codex", &p2, &b),
    );
    assert_eq!(result["packet"], p2);
    ok_check(&f);
}

#[test]
fn writer_handoff_snapshot_requires_every_registered_reference() {
    let mut f = quota_fixture();
    f.create();
    let a = f.freeze();
    let p = writer_context_packet(&mut f, &a);
    f.apply("assignment prepare", json!({"id":"write-a","packet":p,"agent":"writer","role":"writer","editable_scope":["file.txt"],"output_destination":"old-result"}));
    interrupt_absent(&mut f, "write-a");
    fs::write(f.repo.join("file.txt"), "unfinished partial changes\n").unwrap();
    let mut h = handoff_spec("write-a", "write-codex", &p, &a);
    h["partial_work"] = serde_json::from_str(WRITER_PARTIAL_WORK).unwrap();
    let preserved = f.apply("assignment handoff", h)["preserved_work"]
        .as_str()
        .unwrap()
        .to_string();
    ok_check(&f);
    let intact = cached_body(&f);
    let original: Value = serde_json::from_str(&intact).unwrap();
    let manifest: Value =
        serde_json::from_slice(&fs::read(f.record.join("objects").join(&preserved)).unwrap())
            .unwrap();
    let entry = |path: &str| {
        manifest["entries"]
            .as_array()
            .unwrap()
            .iter()
            .find(|e| e["path"] == path)
            .unwrap()["object"]
            .as_str()
            .unwrap()
            .to_string()
    };
    let partial = entry("file.txt");
    assert_eq!(original["objects"][&partial], "continuation/partial-source");
    // Identical bytes first registered by the freeze keep that kind and still
    // satisfy the preserved snapshot.
    assert_eq!(original["objects"][entry(".gitignore")], "artifact/source");
    // Remove one registered content reference; the genuine manifest object
    // and the committed handoff result stay available.
    let mut dropped = original.clone();
    dropped["objects"].as_object_mut().unwrap().remove(&partial);
    let launch = f.receipt("write-codex", "launching");
    refuse_cached(
        &mut f,
        &dropped,
        "retained writer continuation lacks a registered preserved snapshot object",
        "assignment observe",
        launch,
    );
    assert!(f.record.join("objects").join(&preserved).is_file());
    assert!(f.record.join("objects").join(&partial).is_file());
    save_body(&f, &intact);
    f.finish_invocation("write-codex");
    ok_check(&f);
}

fn freehand_recipe_fixture() -> Fixture {
    let f = Fixture::new();
    let mut profile: Value = serde_json::from_slice(&fs::read(&f.profile).unwrap()).unwrap();
    profile["agents"]["fh"] =
        json!({"model":"synthetic-freehand","transport":"freehand-cli","reasoning":"medium"});
    profile["routing"]["writer_recipes"] = json!({"chain":["writer","fh"],"skip":["fh","writer"]});
    fs::write(&f.profile, serde_json::to_vec(&profile).unwrap()).unwrap();
    f
}

fn recipe_task(f: &Fixture, name: &str, effort: &str, skipped: Value, reviewers: Value) -> Value {
    use sha2::Digest;
    let profile = fs::read(&f.profile).unwrap();
    let mut task = f.task();
    task["reviewers"] = reviewers;
    task["writer_recipe"] = json!({"name":name,"effort":effort,"unavailable":skipped,
        "profile_hash":hex::encode(sha2::Sha256::digest(&profile))});
    task
}

fn create_task(f: &mut Fixture, task: Value) -> Output {
    let input = f.file(task);
    execute(
        "task create",
        &f.record,
        Some(&input),
        Some("create"),
        Some(0),
        Some(&f.profile),
        None,
    )
}

#[test]
fn direct_create_enforces_freehand_recipe_effort_for_reachable_writers() {
    let error = "writer recipe effort must be one of";
    // A reachable FreeHand candidate refuses an effort FreeHand cannot take,
    // before anything is created.
    let mut f = freehand_recipe_fixture();
    let task = recipe_task(&f, "chain", "minimal", json!([]), json!(["alpha", "beta"]));
    let refused = create_task(&mut f, task);
    assert!(!refused.status.success());
    assert!(
        body(&refused)["error"]["message"]
            .as_str()
            .unwrap()
            .contains(error),
        "{}",
        body(&refused)
    );
    assert!(!f.record.exists());
    // Positive control: a FreeHand effort creates the writer-fenced record.
    let task = recipe_task(&f, "chain", "medium", json!([]), json!(["alpha", "beta"]));
    good(&create_task(&mut f, task));
    assert_eq!(f.show()["schema_version"], 9);
    ok_check(&f);

    // The FreeHand member is a fixed independent reviewer, which fallback
    // skips, so only the native writer is reachable.
    let mut f = freehand_recipe_fixture();
    let task = recipe_task(&f, "chain", "minimal", json!([]), json!(["alpha", "fh"]));
    good(&create_task(&mut f, task));
    let record = f.show();
    assert_eq!(record["schema_version"], 8);
    assert_eq!(record["spec"]["writer_recipe"]["effort"], "minimal");
    ok_check(&f);

    // The FreeHand member is in the initial unavailable prefix.
    let mut f = freehand_recipe_fixture();
    let skipped = json!([{"agent":"fh","reason":"Synthetic preflight unavailability"}]);
    let task = recipe_task(&f, "skip", "minimal", skipped, json!(["alpha", "beta"]));
    good(&create_task(&mut f, task));
    let record = f.show();
    assert_eq!(record["schema_version"], 1);
    assert_eq!(record["spec"]["writer"], "writer");
    ok_check(&f);
}

fn sha256(bytes: &[u8]) -> String {
    use sha2::Digest;
    hex::encode(sha2::Sha256::digest(bytes))
}

/// A format 9 record whose current writer candidate and reviewers are native.
/// A FreeHand member stays reachable later in the recipe, so ordinary commands
/// exercise the format 9 replay and no worker is launched. `quota` requests
/// the alpha reviewer through Claude CLI, which a handoff requires.
fn format9_fixture(quota: bool) -> Fixture {
    let mut f = freehand_recipe_fixture();
    if quota {
        let mut profile: Value = serde_json::from_slice(&fs::read(&f.profile).unwrap()).unwrap();
        profile["agents"]["alpha"]["transport"] = json!("claude-cli");
        fs::write(&f.profile, serde_json::to_vec(&profile).unwrap()).unwrap();
    }
    let task = recipe_task(&f, "chain", "medium", json!([]), json!(["alpha", "beta"]));
    let created = good(&create_task(&mut f, task));
    f.rev = created["revision"].as_u64().unwrap();
    assert_eq!(f.show()["schema_version"], 9);
    f
}

/// The same active task as a record before format 9 or as a format 9 record.
fn active_fixture(fenced: bool, quota: bool) -> Fixture {
    let mut f = if fenced {
        format9_fixture(quota)
    } else {
        let mut f = if quota {
            quota_fixture()
        } else {
            Fixture::new()
        };
        f.create();
        f
    };
    f.apply("task activate", json!({"reason":"synthetic authorization"}));
    assert_eq!(f.show()["schema_version"].as_u64().unwrap() >= 9, fenced);
    f
}

fn database(f: &Fixture) -> rusqlite::Connection {
    rusqlite::Connection::open(f.record.join("state.sqlite3")).unwrap()
}

/// Key of the operation that the latest `apply` committed.
fn last_key(f: &Fixture) -> String {
    format!("op{}", f.seq)
}

fn committed_response(f: &Fixture, key: &str) -> String {
    database(f)
        .query_row("SELECT response FROM operations WHERE key=?", [key], |r| {
            r.get(0)
        })
        .unwrap()
}

fn save_response(f: &Fixture, key: &str, response: &str) {
    database(f)
        .execute(
            "UPDATE operations SET response=? WHERE key=?",
            [response, key],
        )
        .unwrap();
}

#[test]
fn format9_shared_bytes_keep_committed_receipts_and_inputs_readable() {
    let mut f = active_fixture(true, false);
    // The fixture source holds the exact bytes that the host later records as
    // reviewer A's launch receipt. The registry keeps the kind of the first
    // registration, so the receipt stays registered as frozen source.
    let launch = f.receipt("A", "launching");
    let launch_bytes = serde_json::to_vec(&launch).unwrap();
    fs::write(f.repo.join("file.txt"), &launch_bytes).unwrap();
    let a = f.freeze();
    let p = f.packet(&a, 0);
    f.prepare("A", "alpha", &p);
    ok_check(&f);
    let committed = f.apply("assignment observe", launch);
    assert!(committed["launch_at"].is_u64());
    let shared = sha256(&launch_bytes);
    let record = f.show();
    assert_eq!(record["assignments"][0]["observations"][0]["raw"], shared);
    assert_eq!(record["objects"][&shared], "artifact/source");
    // The committed observation names those bytes as its receipt, so the
    // check and the following mutation accept the record.
    ok_check(&f);
    f.apply("assignment observe", f.receipt("A", "completed"));
    ok_check(&f);
    // A mistaken import of reviewer B's preparation input is retained as a
    // rejected result, which registers those bytes as a review original. The
    // preparation that follows commits the same bytes as its input.
    let prepare = json!({"id":"B","packet":p,"agent":"beta","role":"reviewer",
        "editable_scope":[],"output_destination":"private-result-B"});
    let prepare_id = sha256(&serde_json::to_vec(&prepare).unwrap());
    let imported = f.apply("review import", prepare.clone());
    assert_eq!(imported["validation"], "rejected");
    f.apply("assignment prepare", prepare);
    assert_eq!(f.show()["objects"][&prepare_id], "review/raw-original");
    ok_check(&f);
    // Control: a receipt with new bytes is registered under its usual kind.
    let launch_b = f.receipt("B", "launching");
    let launch_b_id = sha256(&serde_json::to_vec(&launch_b).unwrap());
    f.apply("assignment observe", launch_b);
    assert_eq!(f.show()["objects"][&launch_b_id], "invocation-receipt");
    ok_check(&f);
    f.apply("assignment observe", f.receipt("B", "completed"));
    f.review("A", &a, &p);
    f.review("B", &a, &p);
    ok_check(&f);
    assert_eq!(f.complete(&a)["state"], "completed");
    ok_check(&f);
}

#[test]
fn writer_advance_input_first_registered_by_a_rejected_import_stays_readable() {
    for fenced in [false, true] {
        let mut f = Fixture::new();
        let mut profile: Value = serde_json::from_slice(&fs::read(&f.profile).unwrap()).unwrap();
        profile["agents"]["fh"] =
            json!({"model":"synthetic-freehand","transport":"freehand-cli","reasoning":"medium"});
        // Only the fenced recipe keeps a FreeHand writer reachable.
        profile["routing"]["writer_recipes"] =
            json!({"relay":["writer","beta"],"fenced":["writer","beta","fh"]});
        fs::write(&f.profile, serde_json::to_vec(&profile).unwrap()).unwrap();
        let name = if fenced { "fenced" } else { "relay" };
        let task = recipe_task(&f, name, "medium", json!([]), json!(["alpha"]));
        let created = good(&create_task(&mut f, task));
        f.rev = created["revision"].as_u64().unwrap();
        assert_eq!(f.show()["schema_version"].as_u64().unwrap() >= 9, fenced);
        f.apply("task activate", json!({"reason":"synthetic authorization"}));
        // A mistaken import retains the advance request as a rejected result
        // before the advance commits the same bytes as its input.
        let unavailable = json!({"agent":"writer","reason":"Synthetic unavailability"});
        let id = sha256(&serde_json::to_vec(&unavailable).unwrap());
        let imported = f.apply("review import", unavailable.clone());
        assert_eq!(imported["validation"], "rejected");
        let advanced = f.apply("task advance-writer", unavailable);
        assert_eq!(advanced["execution_agent"], "beta");
        assert_eq!(f.show()["objects"][&id], "review/raw-original");
        ok_check(&f);
        f.apply("task block", json!({"reason":"synthetic stop"}));
        ok_check(&f);
    }
}

#[test]
fn accepted_import_disposition_cannot_carry_a_blocked_original() {
    let error = "verdict";
    for fenced in [false, true] {
        let mut f = active_fixture(fenced, false);
        let a = f.freeze();
        let p = f.packet(&a, 0);
        f.prepare("A", "alpha", &p);
        f.finish_invocation("A");
        // Live import records a blocked verdict as incomplete and moves the
        // reviewer to blocked.
        let mut blocked = f.review_spec("A", &a, &p);
        blocked["verdict"] = json!("blocked");
        let imported = f.apply("review import", blocked.clone());
        let key = last_key(&f);
        assert_eq!(imported["validation"], "incomplete");
        let original = imported["original"].as_str().unwrap().to_string();
        assert_eq!(f.show()["assignments"][0]["state"], "blocked");
        ok_check(&f);
        // Stored history only: the committed result classifies that retained
        // original as accepted, and the cached reviewer and review list
        // reflect the same classification. Normal commands cannot commit it.
        let response = committed_response(&f, &key);
        let cached = cached_body(&f);
        let mut accepted: Value = serde_json::from_str(&response).unwrap();
        let result = json!({"validation":"valid_structure_only","review":original});
        accepted["result"] = result;
        save_response(&f, &key, &serde_json::to_string(&accepted).unwrap());
        let mut state: Value = serde_json::from_str(&cached).unwrap();
        let at = state["created_at"].clone();
        let review = json!({"id":original,"at":at,"actor":"owner","spec":blocked});
        state["assignments"][0]["state"] = json!("completed");
        state["invalid_results"] = json!([]);
        state["reviews"] = json!([review]);
        let probe = f.receipt("A", "running");
        refuse_cached(&mut f, &state, error, "assignment observe", probe);
        save_response(&f, &key, &response);
        save_body(&f, &cached);
        ok_check(&f);
        // Controls: the incomplete import still permits reconciliation, and
        // pass and changes_required originals are accepted.
        f.apply("assignment observe", f.receipt("A", "running"));
        f.apply("assignment observe", f.receipt("A", "completed"));
        ok_check(&f);
        f.review("A", &a, &p);
        f.prepare("B", "beta", &p);
        f.finish_invocation("B");
        let mut changes = f.review_spec("B", &a, &p);
        changes["verdict"] = json!("changes_required");
        let imported = f.apply("review import", changes);
        assert_eq!(imported["validation"], "valid_structure_only");
        ok_check(&f);
        assert_eq!(f.show()["reviews"].as_array().unwrap().len(), 2);
    }
}

/// Workflow controls for the eligibility and verdict rules that live import
/// shares with retained replay. Only normal commands run, and the record must
/// verify after each committed disposition in both replay branches.
#[test]
fn review_dispositions_share_live_eligibility_and_verdict_rules() {
    let finding = |id: &str, material: bool| {
        json!({"id":id,"location":"file.txt","scenario":"Synthetic scenario",
            "evidence":"Synthetic reasoning","uncertainty":"Synthetic fixture",
            "material":material,"recommendation":"Synthetic recommendation"})
    };
    for fenced in [false, true] {
        let mut f = active_fixture(fenced, false);
        let a = f.freeze();
        let p = f.packet(&a, 0);
        f.prepare("A", "alpha", &p);
        f.finish_invocation("A");
        // A passing verdict cannot carry a material finding: the result is
        // rejected, adds no review and leaves the reviewer completed.
        let mut conflicting = f.review_spec("A", &a, &p);
        conflicting["findings"] = json!([finding("A-F1", true)]);
        let rejected = f.apply("review import", conflicting);
        assert_eq!(rejected["validation"], "rejected");
        assert!(
            rejected["reason"]
                .as_str()
                .unwrap()
                .contains("pass conflicts with material findings"),
            "{rejected}"
        );
        assert_eq!(f.show()["assignments"][0]["state"], "completed");
        ok_check(&f);
        // A legitimate incomplete review moves its eligible reviewer to
        // blocked, verifies, and permits reconciliation.
        let mut blocked = f.review_spec("A", &a, &p);
        blocked["verdict"] = json!("blocked");
        let incomplete = f.apply("review import", blocked.clone());
        assert_eq!(incomplete["validation"], "incomplete");
        assert_eq!(f.show()["assignments"][0]["state"], "blocked");
        ok_check(&f);
        f.apply("assignment observe", f.receipt("A", "running"));
        f.apply("assignment observe", f.receipt("A", "completed"));
        // A passing verdict may carry a finding that is not material.
        let mut pass = f.review_spec("A", &a, &p);
        pass["findings"] = json!([finding("A-F1", false)]);
        assert_eq!(
            f.apply("review import", pass)["validation"],
            "valid_structure_only"
        );
        ok_check(&f);
        // After the accepted review, a blocked result for the same assignment
        // is rejected rather than incomplete, and its reviewer stays completed.
        let late = f.apply("review import", blocked);
        assert_eq!(late["validation"], "rejected");
        assert!(
            late["reason"]
                .as_str()
                .unwrap()
                .contains("assignment already has valid review"),
            "{late}"
        );
        assert_eq!(f.show()["assignments"][0]["state"], "completed");
        ok_check(&f);
        // A changes-required verdict may carry a material finding.
        f.prepare("B", "beta", &p);
        f.finish_invocation("B");
        let mut changes = f.review_spec("B", &a, &p);
        changes["verdict"] = json!("changes_required");
        changes["findings"] = json!([finding("B-F1", true)]);
        assert_eq!(
            f.apply("review import", changes)["validation"],
            "valid_structure_only"
        );
        ok_check(&f);
        let record = f.show();
        assert_eq!(record["reviews"].as_array().unwrap().len(), 2);
        assert_eq!(record["reviews"][0]["spec"]["verdict"], "pass");
        assert_eq!(record["reviews"][1]["spec"]["verdict"], "changes_required");
        // The mutation that follows replays the same history and commits.
        f.apply("task block", json!({"reason":"synthetic stop"}));
        ok_check(&f);
    }
}

/// Workflow controls for the review rules that read the record at one
/// revision: verification objects must already be registered and finding
/// identities must be new. Only normal commands run. Each retained rejection
/// must agree with the record at its own revision, so an object registered
/// later neither invalidates an earlier rejection nor is needed by it, and the
/// record verifies after each disposition in both replay branches.
#[test]
fn review_evidence_registration_and_finding_ids_follow_their_revision() {
    let finding = |id: &str| {
        json!({"id":id,"location":"file.txt","scenario":"Synthetic scenario",
            "evidence":"Synthetic reasoning","uncertainty":"Synthetic fixture",
            "material":true,"recommendation":"Synthetic recommendation"})
    };
    let reason = |result: &Value, needle: &str| {
        assert_eq!(result["validation"], "rejected", "{result}");
        assert!(
            result["reason"].as_str().unwrap().contains(needle),
            "{result}"
        );
    };
    for fenced in [false, true] {
        let mut f = active_fixture(fenced, false);
        let a = f.freeze();
        let p = f.packet(&a, 0);
        f.prepare("A", "alpha", &p);
        f.finish_invocation("A");
        // A review that names bytes no operation has registered yet is
        // rejected and leaves its reviewer completed.
        let later = b"Synthetic bytes registered by a later revision";
        let mut early = f.review_spec("A", &a, &p);
        early["verdict"] = json!("changes_required");
        early["findings"] = json!([finding("A-F1")]);
        early["verification"][0]["object"] = json!(sha256(later));
        let rejected = f.apply("review import", early.clone());
        reason(&rejected, "evidence object not frozen");
        assert_eq!(f.show()["assignments"][0]["state"], "completed");
        let checked = good(&check_record(&f));
        assert_eq!(checked["committed_status"], "verified");
        assert!(checked.get("unconfirmed_legacy_rejections").is_none());
        // A mistaken import of those bytes registers them as a rejected
        // original. The legacy registry now contains the bytes but cannot
        // establish their presence at the earlier validation.
        assert_eq!(
            apply_bytes(&mut f, "review import", later)["validation"],
            "rejected"
        );
        let checked = good(&check_record(&f));
        assert_eq!(checked["committed_status"], "verified");
        if fenced {
            assert!(checked.get("unconfirmed_legacy_rejections").is_none());
        } else {
            assert_eq!(
                checked["unconfirmed_legacy_rejections"],
                json!([rejected["original"]])
            );
        }
        // The same review now names a registered object and is accepted.
        assert_eq!(
            f.apply("review import", early)["validation"],
            "valid_structure_only"
        );
        ok_check(&f);
        // A later review may not repeat the accepted finding identity.
        f.prepare("B", "beta", &p);
        f.finish_invocation("B");
        let mut repeated = f.review_spec("B", &a, &p);
        repeated["verdict"] = json!("changes_required");
        repeated["findings"] = json!([finding("A-F1")]);
        reason(
            &f.apply("review import", repeated.clone()),
            "duplicate finding identity",
        );
        assert_eq!(f.show()["assignments"][1]["state"], "completed");
        ok_check(&f);
        // Control: a distinct identity, with evidence that names the sealed
        // packet registered by an earlier revision, is accepted.
        repeated["findings"] = json!([finding("B-F1")]);
        repeated["verification"][0]["object"] = json!(p);
        assert_eq!(
            f.apply("review import", repeated)["validation"],
            "valid_structure_only"
        );
        ok_check(&f);
        assert_eq!(f.show()["reviews"].as_array().unwrap().len(), 2);
        // The mutation that follows replays the same history and commits.
        f.apply("task block", json!({"reason":"synthetic stop"}));
        ok_check(&f);
    }
}

/// Append one observation to stored history as a commit would retain it: the
/// receipt object and its registration, the cached assignment, the event and
/// the operation row with its request fingerprint. Live observe refuses an
/// observation after an accepted review, so only stored history carries one.
fn append_stored_observation(f: &mut Fixture, index: usize, receipt: &Value) {
    let raw = serde_json::to_vec(receipt).unwrap();
    let id = sha256(&raw);
    let path = f.record.join("objects").join(&id);
    fs::write(&path, raw).unwrap();
    fs::set_permissions(&path, fs::Permissions::from_mode(0o600)).unwrap();
    let mut state: Value = serde_json::from_str(&cached_body(f)).unwrap();
    let previous = state["revision"].as_u64().unwrap();
    let revision = previous + 1;
    let at = state["created_at"].clone();
    let status = state["state"].clone();
    let key = format!("stored-observation-{revision}");
    let observation = json!({"at":at,"receipt":receipt,"raw":id});
    let event = json!({"operation":key,"command":"assignment observe","actor":"owner","at":at,
        "previous_revision":previous,"revision":revision,"input_hash":id});
    state["objects"][&id] = json!("invocation-receipt");
    let assignment = &mut state["assignments"][index];
    assignment["state"] = receipt["state"].clone();
    assignment["observations"]
        .as_array_mut()
        .unwrap()
        .push(observation);
    state["events"].as_array_mut().unwrap().push(event);
    state["revision"] = json!(revision);
    // The same request fingerprint that the engine commits for this input.
    let request = json!({"command":"assignment observe","input":id,"actor":"owner",
        "expected":previous});
    let fingerprint = sha256(&serde_json::to_vec(&request).unwrap());
    let response = json!({"revision":revision,"state":status,"result":{"recorded":true}});
    let body = serde_json::to_string(&state).unwrap();
    let db = database(f);
    db.execute(
        "UPDATE state SET revision=?, body=?",
        rusqlite::params![revision as i64, body],
    )
    .unwrap();
    db.execute(
        "INSERT INTO operations VALUES(?,?,?,?)",
        rusqlite::params![key, fingerprint, response.to_string(), revision as i64],
    )
    .unwrap();
    f.rev = revision;
}

/// Remove the observation that `append_stored_observation` added last.
fn remove_stored_observation(f: &mut Fixture, intact: &str) {
    let db = database(f);
    db.execute("DELETE FROM operations WHERE revision=?", [f.rev as i64])
        .unwrap();
    f.rev -= 1;
    db.execute(
        "UPDATE state SET revision=?, body=?",
        rusqlite::params![f.rev as i64, intact],
    )
    .unwrap();
}

#[test]
fn stored_observation_after_an_accepted_review_is_refused() {
    let error = "retained observation follows an accepted review of its assignment";
    for fenced in [false, true] {
        let mut f = active_fixture(fenced, false);
        let a = f.freeze();
        let p = f.packet(&a, 0);
        f.prepare("A", "alpha", &p);
        f.finish_invocation("A");
        f.review("A", &a, &p);
        // Accepted control: the record verifies, live observe refuses a
        // reconciled interruption of the reviewed assignment, and the
        // following mutations proceed.
        ok_check(&f);
        let mut interrupted = f.receipt("A", "interrupted");
        interrupted["absence_established"] = json!(true);
        f.reject(
            "assignment observe",
            interrupted.clone(),
            "valid result already imported",
        );
        f.prepare("B", "beta", &p);
        f.finish_invocation("B");
        // Incomplete control: a blocked import adds no review, so the same
        // reconciled interruption of B records, verifies and can resume.
        let mut blocked = f.review_spec("B", &a, &p);
        blocked["verdict"] = json!("blocked");
        let imported = f.apply("review import", blocked);
        assert_eq!(imported["validation"], "incomplete");
        let mut reconciled = f.receipt("B", "interrupted");
        reconciled["absence_established"] = json!(true);
        f.apply("assignment observe", reconciled);
        ok_check(&f);
        f.apply("assignment observe", f.receipt("B", "running"));
        f.apply("assignment observe", f.receipt("B", "completed"));
        f.review("B", &a, &p);
        ok_check(&f);
        // Stored history only: the reconciled interruption of A is retained
        // after its accepted review, consistently with every cached field.
        // Live observe refuses this, so normal commands cannot commit it.
        let intact = cached_body(&f);
        append_stored_observation(&mut f, 0, &interrupted);
        assert_eq!(f.show()["assignments"][0]["state"], "interrupted");
        let refused = check_record(&f);
        assert!(!refused.status.success());
        let message = body(&refused)["error"]["message"].to_string();
        assert!(message.contains(error), "{message}");
        f.reject("task block", json!({"reason":"synthetic stop"}), error);
        assert_eq!(f.show()["revision"], f.rev);
        // Without that observation the same record verifies and completes.
        remove_stored_observation(&mut f, &intact);
        ok_check(&f);
        assert_eq!(f.complete(&a)["state"], "completed");
        ok_check(&f);
    }
}

/// Replace the committed result of one launch intent, require `task check`
/// and one mutation to refuse the record before anything commits, then
/// restore the genuine response.
fn refuse_launch_result(f: &mut Fixture, key: &str, result: Value, error: &str, probe: Value) {
    let intact = committed_response(f, key);
    let cached = cached_body(f);
    let mut response: Value = serde_json::from_str(&intact).unwrap();
    response["result"] = result;
    save_response(f, key, &serde_json::to_string(&response).unwrap());
    let state: Value = serde_json::from_str(&cached).unwrap();
    refuse_cached(f, &state, error, "assignment observe", probe);
    save_response(f, key, &intact);
    save_body(f, &cached);
}

#[test]
fn committed_launch_time_and_deadline_are_validated_as_a_pair() {
    let partial = "retained launch commits only one of its launch time and deadline";
    let bad_time = "retained launch has an invalid committed launch time";
    let bad_deadline = "retained launch has an invalid committed deadline";
    let derived = "committed launch deadline differs from its role bounds or inherited deadline";
    for fenced in [false, true] {
        let mut f = active_fixture(fenced, true);
        let a = f.freeze();
        let p = f.packet(&a, 0);
        f.prepare("review-a", "alpha", &p);
        let launch = f.apply("assignment observe", f.receipt("review-a", "launching"));
        let key = last_key(&f);
        let at = launch["launch_at"].as_u64().unwrap();
        let deadline = launch["deadline"].as_u64().unwrap();
        ok_check(&f);
        let mut interrupted = f.receipt("review-a", "interrupted");
        interrupted["absence_established"] = json!(true);
        // Stored history only: the committed launch keeps one field of the
        // pair, a malformed value, or a deadline its role bounds do not give.
        for (result, error) in [
            (json!({"recorded":true,"deadline":deadline}), partial),
            (json!({"recorded":true,"launch_at":at}), partial),
            (
                json!({"recorded":true,"launch_at":null,"deadline":deadline}),
                bad_time,
            ),
            (
                json!({"recorded":true,"launch_at":"soon","deadline":deadline}),
                bad_time,
            ),
            (
                json!({"recorded":true,"launch_at":at,"deadline":null}),
                bad_deadline,
            ),
            (
                json!({"recorded":true,"launch_at":at,"deadline":"later"}),
                bad_deadline,
            ),
            (
                json!({"recorded":true,"launch_at":at,"deadline":deadline + 1}),
                derived,
            ),
        ] {
            refuse_launch_result(&mut f, &key, result, error, interrupted.clone());
        }
        ok_check(&f);
        // Genuine older shape: the launch committed neither field. The record
        // stays readable, and its first handoff is capped at the handoff time.
        let mut older: Value = serde_json::from_str(&committed_response(&f, &key)).unwrap();
        older["result"] = json!({"recorded": true});
        save_response(&f, &key, &serde_json::to_string(&older).unwrap());
        ok_check(&f);
        f.apply("assignment observe", interrupted);
        ok_check(&f);
        let handoff = handoff_spec("review-a", "review-codex", &p, &a);
        let result = f.apply("assignment handoff", handoff);
        assert_eq!(result["deadline_basis"], "capped-at-handoff");
        let inherited = result["deadline"].as_u64().unwrap();
        assert!(inherited <= result["handoff_at"].as_u64().unwrap());
        ok_check(&f);
        // The replacement's launch commits its own launch time together with
        // the inherited deadline, and that pair is validated in the same way.
        let relaunch = f.apply("assignment observe", f.receipt("review-codex", "launching"));
        let key = last_key(&f);
        let at = relaunch["launch_at"].as_u64().unwrap();
        assert_eq!(relaunch["deadline"], inherited);
        ok_check(&f);
        let completed = f.receipt("review-codex", "completed");
        for (result, error) in [
            (json!({"recorded":true,"deadline":inherited}), partial),
            (json!({"recorded":true,"launch_at":at}), partial),
            (
                json!({"recorded":true,"launch_at":at,"deadline":inherited + 1}),
                derived,
            ),
        ] {
            refuse_launch_result(&mut f, &key, result, error, completed.clone());
        }
        ok_check(&f);
        f.apply("assignment observe", completed);
        ok_check(&f);
    }
}

/// An active task whose alpha reviewer is `agent`: a record before format 9,
/// or a format 9 record with a FreeHand writer reachable later in the recipe.
/// No worker is launched.
fn alpha_fixture(fenced: bool, agent: Value) -> Fixture {
    let mut f = if fenced {
        freehand_recipe_fixture()
    } else {
        Fixture::new()
    };
    let mut profile: Value = serde_json::from_slice(&fs::read(&f.profile).unwrap()).unwrap();
    profile["agents"]["alpha"] = agent;
    fs::write(&f.profile, serde_json::to_vec(&profile).unwrap()).unwrap();
    if fenced {
        let task = recipe_task(&f, "chain", "medium", json!([]), json!(["alpha", "beta"]));
        let created = good(&create_task(&mut f, task));
        f.rev = created["revision"].as_u64().unwrap();
    } else {
        f.create();
    }
    f.apply("task activate", json!({"reason":"synthetic authorization"}));
    assert_eq!(f.show()["schema_version"].as_u64().unwrap() >= 9, fenced);
    f
}

/// Apply one command whose input is these exact bytes.
fn apply_bytes(f: &mut Fixture, command: &str, bytes: &[u8]) -> Value {
    f.seq += 1;
    let path = f.inputs.join(format!("{}.raw", f.seq));
    fs::write(&path, bytes).unwrap();
    let key = format!("op{}", f.seq);
    let out = execute(
        command,
        &f.record,
        Some(&path),
        Some(&key),
        Some(f.rev),
        None,
        None,
    );
    let v = good(&out);
    f.rev = v["revision"].as_u64().unwrap();
    v["result"].clone()
}

const FREEHAND_MODEL: &str = "synthetic-freehand";

/// A FreeHand 0.1.5 reviewer stream of one fresh session whose terminal
/// summary is `summary`. Synthetic bytes; nothing launches FreeHand.
fn freehand_stream(session: &str, summary: &str) -> Vec<u8> {
    let path = format!("/state/sessions/{session}");
    let events = [
        json!({"type":"session","schema":1,"id":session,"path":path,"version":"0.1.5",
            "resumed":false}),
        json!({"type":"text","text":"Reviewing the frozen packet."}),
        json!({"type":"result","status":"done","summary":summary,"session":path,
            "model":FREEHAND_MODEL,"usage":{"tool_calls":0}}),
    ];
    let mut raw = Vec::new();
    for event in events {
        raw.extend(serde_json::to_vec(&event).unwrap());
        raw.push(b'\n');
    }
    raw
}

/// Record one receipt of FreeHand session `session`. A retry reconciles the
/// established absence of the previous session.
fn observe_session(f: &mut Fixture, id: &str, state: &str, session: &str, retry: bool) {
    let mut receipt = f.receipt(id, state);
    receipt["invocation"] = json!(session);
    receipt["absence_established"] = json!(retry);
    f.apply("assignment observe", receipt);
}

/// Create the private task `host/` directory, freeze and seal the stage,
/// prepare FreeHand reviewer `A` and record its completion by `session`.
fn completed_freehand_reviewer(f: &mut Fixture, session: &str) -> (String, String, PathBuf) {
    let host = f.record.parent().unwrap().join("host");
    fs::create_dir(&host).unwrap();
    fs::set_permissions(&host, fs::Permissions::from_mode(0o700)).unwrap();
    let a = f.freeze();
    let p = f.packet(&a, 0);
    let output = host.join("review-A.json");
    f.apply(
        "assignment prepare",
        json!({"id":"A","packet":p,"agent":"alpha","role":"reviewer","editable_scope":[],
            "output_destination":output}),
    );
    f.apply("assignment observe", f.receipt("A", "launching"));
    observe_session(f, "A", "completed", session, false);
    (a, p, output)
}

/// Write a terminal result and the stream of its session into task `host/`
/// and import them with the normal command.
fn import_freehand(f: &mut Fixture, output: &Path, session: &str, terminal: &str) -> Value {
    fs::write(output, terminal).unwrap();
    let events = output.with_file_name(format!("{session}.ndjson"));
    fs::write(&events, freehand_stream(session, terminal)).unwrap();
    f.apply(
        "review import-freehand",
        json!({"result":output,"events":events}),
    )
}

/// Workflow controls for retained FreeHand review imports in both replay
/// branches. Only normal commands run. Every disposition binds its evidence
/// to the registered stream and to the completed session of the reviewer that
/// owns the registered output, including when the stream and the evidence
/// bytes were first registered under another kind, and the record verifies
/// after each one.
#[test]
fn freehand_review_imports_bind_stream_and_owner_in_both_replay_branches() {
    const FIRST: &str = "20261209-181502-e6afda";
    const SECOND: &str = "20261209-181503-aaaaba";
    const THIRD: &str = "20261209-181504-bbbbcb";
    let agent = json!({"model":FREEHAND_MODEL,"transport":"freehand-cli","reasoning":"medium"});
    let unusable = "Synthetic terminal output that is not a review";
    for fenced in [false, true] {
        // A twin record yields the exact evidence bytes that the rejected
        // import below retains: the evidence of a result that is not a review
        // depends on the assignment, session, model and bytes alone.
        let mut twin = alpha_fixture(fenced, agent.clone());
        assert_eq!(twin.show()["schema_version"], if fenced { 9 } else { 8 });
        let (_, _, output) = completed_freehand_reviewer(&mut twin, FIRST);
        let rejected = import_freehand(&mut twin, &output, FIRST, unusable);
        assert_eq!(rejected["validation"], "rejected");
        let evidence_id = rejected["freehand_evidence_object"]
            .as_str()
            .unwrap()
            .to_string();
        let evidence_bytes = fs::read(twin.record.join("objects").join(&evidence_id)).unwrap();
        assert_eq!(
            twin.show()["objects"][&evidence_id],
            "review/freehand-evidence"
        );
        ok_check(&twin);

        // The frozen source of this record holds those evidence bytes, so the
        // registry keeps them as frozen source.
        let mut f = alpha_fixture(fenced, agent.clone());
        fs::write(f.repo.join("file.txt"), &evidence_bytes).unwrap();
        let (a, p, output) = completed_freehand_reviewer(&mut f, FIRST);
        assert_eq!(f.show()["objects"][&evidence_id], "artifact/source");
        // A mistaken plain import retains the stream bytes as a rejected
        // review result before the FreeHand import names them.
        let stream = freehand_stream(FIRST, unusable);
        let stream_id = sha256(&stream);
        let mistaken = apply_bytes(&mut f, "review import", &stream);
        assert_eq!(mistaken["validation"], "rejected");
        assert_eq!(f.show()["objects"][&stream_id], "review/raw-original");
        ok_check(&f);
        // A plain import cannot carry this reviewer's result.
        let before = f.show();
        f.reject(
            "review import",
            f.review_spec("A", &a, &p),
            "FreeHand review requires review import-freehand",
        );
        assert_eq!(f.show(), before);
        // Rejected: the output is not a review. Its evidence still binds the
        // owner of the registered output, its session and the stream object.
        let rejected = import_freehand(&mut f, &output, FIRST, unusable);
        assert_eq!(rejected["validation"], "rejected");
        assert_eq!(rejected["freehand_evidence_object"], evidence_id);
        let evidence = &rejected["freehand_evidence"];
        assert_eq!(evidence["assignment"], "A");
        assert_eq!(evidence["invocation"], FIRST);
        assert_eq!(evidence["events_object"], stream_id);
        assert_eq!(evidence["events_sha256"], stream_id);
        let record = f.show();
        assert_eq!(record["objects"][&evidence_id], "artifact/source");
        assert_eq!(record["objects"][&stream_id], "review/raw-original");
        assert_eq!(record["assignments"][0]["state"], "completed");
        ok_check(&f);
        // The rejected result fixed the stream of its session: another stream
        // for the same invocation is refused before anything commits.
        let replacement = "Synthetic replacement output";
        fs::write(&output, replacement).unwrap();
        let events = output.with_file_name("replacement.ndjson");
        fs::write(&events, freehand_stream(FIRST, replacement)).unwrap();
        f.reject(
            "review import-freehand",
            json!({"result":output,"events":events}),
            "already retained a different terminal stream",
        );
        ok_check(&f);
        // A reconciled new session returns an incomplete review, which moves
        // the reviewer to blocked.
        for state in ["running", "completed"] {
            observe_session(&mut f, "A", state, SECOND, true);
        }
        let mut blocked = f.review_spec("A", &a, &p);
        blocked["verdict"] = json!("blocked");
        let incomplete = import_freehand(&mut f, &output, SECOND, &blocked.to_string());
        assert_eq!(incomplete["validation"], "incomplete");
        assert_eq!(incomplete["freehand_evidence"]["invocation"], SECOND);
        assert_eq!(f.show()["assignments"][0]["state"], "blocked");
        ok_check(&f);
        // A further reconciled session returns the accepted review.
        for state in ["running", "completed"] {
            observe_session(&mut f, "A", state, THIRD, true);
        }
        let pass = f.review_spec("A", &a, &p).to_string();
        let accepted = import_freehand(&mut f, &output, THIRD, &pass);
        assert_eq!(accepted["validation"], "valid_structure_only");
        let evidence = &accepted["freehand_evidence"];
        assert_eq!(evidence["invocation"], THIRD);
        assert_eq!(evidence["events_object"], evidence["events_sha256"]);
        assert_eq!(evidence["review_sha256"], accepted["review"]);
        let record = f.show();
        let stream_object = evidence["events_object"].as_str().unwrap();
        assert_eq!(record["objects"][stream_object], "review/freehand-events");
        assert_eq!(record["reviews"].as_array().unwrap().len(), 1);
        ok_check(&f);
        // The mutation that follows replays the same history and commits.
        f.apply("task block", json!({"reason":"synthetic stop"}));
        ok_check(&f);
    }
}

/// A FreeHand review under finding identity replays in both replay branches,
/// with and without the short artifact and packet references: an incomplete
/// result leaves the record format alone, the accepted retry adds the identity
/// fence and its local finding ID is recorded under its qualified key.
#[test]
fn freehand_reviews_under_finding_identity_replay_in_both_branches() {
    const FIRST: &str = "20261209-181502-e6afda";
    const SECOND: &str = "20261209-181503-aaaaba";
    let agent = json!({"model":FREEHAND_MODEL,"transport":"freehand-cli","reasoning":"medium"});
    for (fenced, short) in [(false, false), (false, true), (true, false), (true, true)] {
        let mut f = alpha_fixture(fenced, agent.clone());
        let format = if fenced { 9 } else { 8 };
        let (a, p, output) = completed_freehand_reviewer(&mut f, FIRST);
        let mut review = f.review_spec("A", &a, &p);
        review["schema_version"] = json!(2);
        review["prior_refs"] = json!([]);
        if short {
            review["packet"] = json!(format!("packet-{}", &p[..16]));
            review["verification"][0]["object"] = json!("reviewed-artifact");
        }
        let import = |f: &mut Fixture, session: &str, terminal: &Value| {
            let terminal = terminal.to_string();
            fs::write(&output, &terminal).unwrap();
            let events = output.with_file_name(format!("{session}.ndjson"));
            fs::write(&events, freehand_stream(session, &terminal)).unwrap();
            f.apply(
                "review import-freehand",
                json!({"result":output,"events":events,"artifact_reference":short,
                    "packet_reference":short}),
            )
        };
        let mut blocked = review.clone();
        blocked["verdict"] = json!("blocked");
        let incomplete = import(&mut f, FIRST, &blocked);
        assert_eq!(incomplete["validation"], "incomplete");
        assert_eq!(incomplete["finding_identity"], 1);
        assert_eq!(f.show()["schema_version"], format);
        ok_check(&f);
        for state in ["running", "completed"] {
            observe_session(&mut f, "A", state, SECOND, true);
        }
        review["verdict"] = json!("changes_required");
        review["findings"] = json!([{"id":"F1","location":"file.txt:1","scenario":"Synthetic",
            "evidence":"Synthetic","uncertainty":"Low","material":true,
            "recommendation":"Synthetic"}]);
        let accepted = import(&mut f, SECOND, &review);
        assert_eq!(accepted["validation"], "valid_structure_only");
        let record = f.show();
        assert_eq!(record["schema_version"], format + 2);
        assert_eq!(record["reviews"][0]["spec"]["packet"], p);
        assert_eq!(record["reviews"][0]["spec"]["verification"][0]["object"], a);
        assert_eq!(record["findings"][0]["spec"]["id"], "F1");
        ok_check(&f);
        // The mutation that follows replays the same history and commits.
        f.apply("task block", json!({"reason":"synthetic stop"}));
        ok_check(&f);
    }
}

/// The access policy that opts a packet into chunked Antigravity review.
const AGY_CHUNK_POLICY: &str = "Experimental agy-chunks-v1; host controls dispatch and tool restrictions; report actual limits";

/// Workflow controls for the import command of an Antigravity reviewer in
/// both replay branches. A standalone ordinary review keeps the plain import
/// in every disposition and verifies. A chunk policy packet or a chunked
/// launch refuses the plain import before anything is retained.
#[test]
fn antigravity_import_command_follows_packet_and_launch_in_both_replay_branches() {
    let agent = json!({"model":"synthetic-a","transport":"antigravity-cli","reasoning":"inherit"});
    let chunk_only = "Antigravity chunked review requires review import-chunked";
    for fenced in [false, true] {
        // Ordinary packet and ordinary launch: a rejected, an incomplete and
        // an accepted plain import each verify.
        let mut f = alpha_fixture(fenced, agent.clone());
        let a = f.freeze();
        let p = f.packet(&a, 0);
        f.prepare("A", "alpha", &p);
        f.finish_invocation("A");
        assert_eq!(
            f.show()["assignments"][0]["requested"]["transport"],
            "antigravity-cli"
        );
        let mut unsupported = f.review_spec("A", &a, &p);
        unsupported["verdict"] = json!("approved");
        assert_eq!(
            f.apply("review import", unsupported)["validation"],
            "rejected"
        );
        ok_check(&f);
        let mut blocked = f.review_spec("A", &a, &p);
        blocked["verdict"] = json!("blocked");
        assert_eq!(
            f.apply("review import", blocked)["validation"],
            "incomplete"
        );
        ok_check(&f);
        f.apply("assignment observe", f.receipt("A", "running"));
        f.apply("assignment observe", f.receipt("A", "completed"));
        f.review("A", &a, &p);
        ok_check(&f);
        f.apply("task block", json!({"reason":"synthetic stop"}));
        ok_check(&f);

        // A reviewer that selected chunking at launch.
        let mut f = alpha_fixture(fenced, agent.clone());
        let a = f.freeze();
        let p = f.packet(&a, 0);
        f.prepare("A", "alpha", &p);
        let mut launch = f.receipt("A", "launching");
        launch["agy_chunks"] = json!(true);
        f.apply("assignment observe", launch);
        f.apply("assignment observe", f.receipt("A", "completed"));
        let before = f.show();
        f.reject("review import", f.review_spec("A", &a, &p), chunk_only);
        assert_eq!(f.show(), before);
        ok_check(&f);

        // A reviewer of a packet sealed with the chunk policy.
        let mut f = alpha_fixture(fenced, agent.clone());
        let a = f.freeze();
        let mut spec = f.packet_spec(&a, 0);
        spec["access_policy"] = json!(AGY_CHUNK_POLICY);
        let p = f.apply("packet seal", spec)["packet"]
            .as_str()
            .unwrap()
            .to_string();
        f.prepare("A", "alpha", &p);
        f.finish_invocation("A");
        let before = f.show();
        f.reject("review import", f.review_spec("A", &a, &p), chunk_only);
        assert_eq!(f.show(), before);
        ok_check(&f);
    }
}

/// Workflow controls for continuation reviews in both replay branches. A
/// review of a replacement names its completed invocation as its fresh
/// session; the incomplete and the accepted disposition each verify, and a
/// review that names another session is rejected and adds nothing.
#[test]
fn continuation_review_sessions_replay_in_both_dispositions_and_branches() {
    for fenced in [false, true] {
        let mut f = active_fixture(fenced, true);
        let a = f.freeze();
        let p = f.packet(&a, 0);
        f.prepare("review-a", "alpha", &p);
        interrupt_absent(&mut f, "review-a");
        f.apply(
            "assignment handoff",
            handoff_spec("review-a", "review-codex", &p, &a),
        );
        f.finish_invocation("review-codex");
        ok_check(&f);
        let named = json!("host-session-review-codex");
        let mut blocked = f.review_spec("review-codex", &a, &p);
        blocked["verdict"] = json!("blocked");
        // Either verdict with another session observation is rejected and
        // leaves the replacement completed.
        for review in [f.review_spec("review-codex", &a, &p), blocked.clone()] {
            let rejected = f.apply("review import", review);
            assert_eq!(rejected["validation"], "rejected");
            assert!(
                rejected["reason"]
                    .as_str()
                    .unwrap()
                    .contains("fresh_session must name the completed invocation"),
                "{rejected}"
            );
        }
        let record = f.show();
        assert_eq!(record["assignments"][1]["state"], "completed");
        assert_eq!(record["reviews"], json!([]));
        ok_check(&f);
        // An incomplete review that names the completed invocation moves the
        // replacement to blocked.
        blocked["fresh_session"] = named.clone();
        assert_eq!(
            f.apply("review import", blocked)["validation"],
            "incomplete"
        );
        assert_eq!(f.show()["assignments"][1]["state"], "blocked");
        ok_check(&f);
        // After reconciliation its accepted review names the same invocation.
        f.apply("assignment observe", f.receipt("review-codex", "running"));
        f.apply("assignment observe", f.receipt("review-codex", "completed"));
        let mut pass = f.review_spec("review-codex", &a, &p);
        pass["fresh_session"] = named;
        assert_eq!(
            f.apply("review import", pass)["validation"],
            "valid_structure_only"
        );
        ok_check(&f);
        // The mutation that follows replays the same history and commits.
        f.apply("task block", json!({"reason":"synthetic stop"}));
        ok_check(&f);
    }
}

/// Workflow controls for the review structure that live import shares with
/// retained replay, and for rejected plain originals, in both replay
/// branches. Only normal commands run. A review without verification evidence
/// is neither accepted nor recorded as incomplete, a rejected input is
/// retained as its exact request bytes, and the record verifies after each
/// committed disposition.
#[test]
fn review_structure_and_rejected_originals_replay_in_both_branches() {
    let no_evidence = "verification evidence required";
    for fenced in [false, true] {
        let mut f = active_fixture(fenced, false);
        let a = f.freeze();
        let p = f.packet(&a, 0);
        f.prepare("A", "alpha", &p);
        f.finish_invocation("A");
        // Either verdict without verification evidence is rejected: it adds
        // no review and leaves the reviewer completed.
        for verdict in ["pass", "blocked"] {
            let mut review = f.review_spec("A", &a, &p);
            review["verdict"] = json!(verdict);
            review["verification"] = json!([]);
            let rejected = f.apply("review import", review);
            assert_eq!(rejected["validation"], "rejected");
            assert!(
                rejected["reason"].as_str().unwrap().contains(no_evidence),
                "{rejected}"
            );
            let record = f.show();
            assert_eq!(record["assignments"][0]["state"], "completed");
            assert_eq!(record["reviews"], json!([]));
            ok_check(&f);
        }
        // A rejected input that is not JSON, or that names no prepared
        // assignment, is retained as its exact request bytes and verifies.
        let malformed = apply_bytes(&mut f, "review import", b"{broken");
        assert_eq!(malformed["validation"], "rejected");
        assert_eq!(malformed["original"], sha256(b"{broken"));
        ok_check(&f);
        let unknown = f.review_spec("Z", &a, &p);
        let unknown_id = sha256(&serde_json::to_vec(&unknown).unwrap());
        let rejected = f.apply("review import", unknown);
        assert_eq!(rejected["validation"], "rejected");
        assert_eq!(rejected["original"], unknown_id);
        ok_check(&f);
        // Controls: with verification evidence the blocked review is recorded
        // as incomplete and, after reconciliation, the pass is accepted.
        let mut blocked = f.review_spec("A", &a, &p);
        blocked["verdict"] = json!("blocked");
        let incomplete = f.apply("review import", blocked);
        assert_eq!(incomplete["validation"], "incomplete");
        assert_eq!(f.show()["assignments"][0]["state"], "blocked");
        ok_check(&f);
        f.apply("assignment observe", f.receipt("A", "running"));
        f.apply("assignment observe", f.receipt("A", "completed"));
        f.review("A", &a, &p);
        assert_eq!(f.show()["reviews"].as_array().unwrap().len(), 1);
        ok_check(&f);
        // The mutation that follows replays the same history and commits.
        f.apply("task block", json!({"reason":"synthetic stop"}));
        ok_check(&f);
    }
}
