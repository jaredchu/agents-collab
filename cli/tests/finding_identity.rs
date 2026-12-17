//! Finding identity across assignments and review rounds, through the normal
//! commands only: synthetic records, no model and no network. Every case runs
//! in a record before format 9 and in a format 9 record, and the record must
//! verify after each committed disposition.
use serde_json::{Value, json};
use std::{
    fs,
    path::{Path, PathBuf},
    process::{Command, Output},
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
    let out = Command::new("git")
        .arg("-C")
        .arg(repo)
        .args(["-c", "maintenance.auto=false", "-c", "gc.auto=0"])
        .args(args)
        .output()
        .unwrap();
    assert!(out.status.success(), "git {args:?}");
}

fn execute(f: &Fixture, command: &str, input: Option<&Path>, key: Option<&str>) -> Output {
    let mut c = Command::new(env!("CARGO_BIN_EXE_agents-collab"));
    c.args(command.split(' '))
        .arg("--json")
        .arg("--record")
        .arg(&f.record);
    if let Some(input) = input {
        c.arg("--input").arg(input);
    }
    if let Some(key) = key {
        c.args(["--key", key, "--actor", "owner", "--expect"])
            .arg(f.rev.to_string());
    }
    if command == "task create" {
        c.arg("--profile").arg(&f.profile);
    }
    c.output().unwrap()
}

fn body(out: &Output) -> Value {
    serde_json::from_slice(&out.stdout).unwrap_or_else(|_| panic!("bad output: {out:?}"))
}

fn sha256(bytes: &[u8]) -> String {
    use sha2::Digest;
    hex::encode(sha2::Sha256::digest(bytes))
}

impl Fixture {
    /// An active task with reviewers alpha and beta. `fenced` keeps a FreeHand
    /// writer reachable in the recipe, which makes the record format 9 without
    /// launching anything.
    fn active(fenced: bool) -> Self {
        let tmp = tempfile::tempdir().unwrap();
        let base = tmp.path().canonicalize().unwrap();
        let (repo, inputs, records) = (
            base.join("source"),
            base.join("inputs"),
            base.join("records"),
        );
        for dir in [&repo, &inputs, &records] {
            fs::create_dir(dir).unwrap();
        }
        git(&repo, &["init", "-q"]);
        fs::write(repo.join("file.txt"), "original\n").unwrap();
        git(&repo, &["add", "."]);
        git(
            &repo,
            &[
                "-c",
                "user.name=Synthetic",
                "-c",
                "user.email=synthetic@example.invalid",
                "commit",
                "-qm",
                "fixture",
            ],
        );
        let native =
            |model: &str| json!({"model":model,"transport":"codex-native","reasoning":"inherit"});
        let profile_value = json!({"version":1,"name":"Synthetic profile label",
            "agents":{"writer":native("synthetic-writer"),"alpha":native("synthetic-a"),
                "beta":native("synthetic-b"),
                "fh":{"model":"synthetic-freehand","transport":"freehand-cli","reasoning":"medium"}},
            "routing":{"small_writer":"current-session","substantial_writer":"writer",
                "writer_recipes":{"chain":["writer","fh"]}},
            "review":{"on_consequential_work":"single","candidates":["alpha","beta"],
                "prefer_different_model":true,"recipes":{"pair":["alpha","beta"]},
                "max_followup_rounds":1},
            "effort_check":"supported-control","access":"existing-authorized-access",
            "bounds":{"enforcement":"advisory","writer_minutes":30,"reviewer_minutes":10,
                "review_output_words":800},
            "records_root":records});
        let profile = inputs.join("profile.json");
        let profile_bytes = serde_json::to_vec(&profile_value).unwrap();
        fs::write(&profile, &profile_bytes).unwrap();
        let mut f = Self {
            _tmp: tmp,
            repo,
            record: records.join("synthetic/task/collaboration"),
            inputs,
            profile,
            rev: 0,
            seq: 0,
        };
        let mut task = json!({"schema_version":1,"project":"synthetic","task":"task",
            "repository":f.repo,
            "requirements":[{"id":"R1","kind":"requirement","text":"Preserve behavior.",
                "source":"synthetic ticket"}],
            "authority_boundaries":["Declarative synthetic authority only."],
            "writer":"writer","editable_scope":["file.txt"],"reviewers":["alpha","beta"],
            "required_checks":[],"required_approvals":[],"decision_authorities":["owner"]});
        if fenced {
            task["writer_recipe"] = json!({"name":"chain","effort":"medium","unavailable":[],
                "profile_hash":sha256(&profile_bytes)});
        }
        f.apply("task create", task);
        f.apply("task activate", json!({"reason":"synthetic authorization"}));
        assert_eq!(f.format() >= 9, fenced);
        f
    }

    fn file(&mut self, bytes: &[u8]) -> PathBuf {
        self.seq += 1;
        let path = self.inputs.join(format!("{}.json", self.seq));
        fs::write(&path, bytes).unwrap();
        path
    }

    /// Commit one operation and return its result.
    fn apply(&mut self, command: &str, input: Value) -> Value {
        let path = self.file(&serde_json::to_vec(&input).unwrap());
        let out = execute(self, command, Some(&path), Some(&format!("op{}", self.seq)));
        assert!(
            out.status.success(),
            "{command}: {}",
            String::from_utf8_lossy(&out.stdout)
        );
        let data = body(&out)["data"].clone();
        self.rev = data["revision"].as_u64().unwrap();
        self.check();
        data["result"].clone()
    }

    /// An operation that the engine refuses without committing anything.
    fn refuse(&mut self, command: &str, input: Value, needle: &str) {
        let path = self.file(&serde_json::to_vec(&input).unwrap());
        let out = execute(self, command, Some(&path), Some(&format!("no{}", self.seq)));
        assert!(!out.status.success());
        let message = body(&out)["error"]["message"].as_str().unwrap().to_owned();
        assert!(message.contains(needle), "{message}");
        assert_eq!(self.show()["revision"], self.rev);
    }

    fn show(&self) -> Value {
        let out = execute(self, "task show", None, None);
        assert!(out.status.success(), "{out:?}");
        body(&out)["data"].clone()
    }

    fn record(&self) -> Value {
        self.show()["record"].clone()
    }

    fn format(&self) -> u64 {
        self.record()["schema_version"].as_u64().unwrap()
    }

    /// `task check` verifies the committed history, including every retained
    /// review import, against the cached record.
    fn check(&self) -> Value {
        let out = execute(self, "task check", None, None);
        assert!(
            out.status.success(),
            "{}",
            String::from_utf8_lossy(&out.stdout)
        );
        let checked = body(&out)["data"].clone();
        assert_eq!(checked["committed_status"], "verified");
        checked
    }

    fn freeze(&mut self) -> String {
        let selection = json!({"paths":["file.txt"],"omissions":{},"acknowledged_sensitive":[],
            "quiescence":"synthetic writer stopped","atomic_required":false,"base":"HEAD"});
        self.apply("artifact freeze", selection)["artifact"]
            .as_str()
            .unwrap()
            .to_owned()
    }

    fn packet(&mut self, artifact: &str, round: u64) -> String {
        let spec = json!({"artifact":artifact,"round":round,
            "instructions":"Inspect the frozen bytes against every requirement.",
            "access_policy":"fresh host session; source read only; no sandbox claim",
            "coverage":{"R1":[artifact]},
            "evidence":[{"category":"source_claim","description":"Synthetic artifact",
                "object":artifact}],
            "neutral_initial":true});
        self.apply("packet seal", spec)["packet"]
            .as_str()
            .unwrap()
            .to_owned()
    }

    fn receipt(&self, id: &str, state: &str) -> Value {
        let invocation = match state {
            "launching" => Value::Null,
            _ => json!(format!("host-session-{id}")),
        };
        json!({"schema_version":1,"assignment":id,"state":state,"invocation":invocation,
            "process_start":null,"interface_model":null,"interface_effort":null,
            "observed_model":null,"observed_effort":null,
            "boundary_observations":"Synthetic offline host; no model ran.",
            "exit_code":if state == "completed" { json!(0) } else { Value::Null },
            "reason":"synthetic host receipt","reconciled":true,"absence_established":false})
    }

    /// Prepare a reviewer on `packet` and record its completed invocation.
    fn reviewer(&mut self, id: &str, agent: &str, packet: &str) {
        let spec = json!({"id":id,"packet":packet,"agent":agent,"role":"reviewer",
            "editable_scope":[],"output_destination":format!("private-result-{id}")});
        self.apply("assignment prepare", spec);
        self.apply("assignment observe", self.receipt(id, "launching"));
        self.apply("assignment observe", self.receipt(id, "completed"));
    }

    fn import(&mut self, review: &Value) -> Value {
        self.apply("review import", review.clone())
    }

    fn accept(&mut self, review: &Value) -> String {
        let result = self.import(review);
        assert_eq!(result["validation"], "valid_structure_only", "{result}");
        result["review"].as_str().unwrap().to_owned()
    }

    fn reject(&mut self, review: &Value, needle: &str) -> String {
        let result = self.import(review);
        assert_eq!(result["validation"], "rejected", "{result}");
        let reason = result["reason"].as_str().unwrap();
        assert!(reason.contains(needle), "{reason}");
        result["original"].as_str().unwrap().to_owned()
    }

    fn resolve(&mut self, finding: &str, artifact: &str) -> Value {
        self.apply("finding resolve", disposition(finding, artifact))
    }

    fn keys(&self) -> Vec<String> {
        let listed = self.show()["finding_keys"].clone();
        let keys = listed.as_array().unwrap().iter();
        keys.map(|row| row["key"].as_str().unwrap().to_owned())
            .collect()
    }
}

fn disposition(finding: &str, artifact: &str) -> Value {
    json!({"finding":finding,"decision":"addressed","reason":"Synthetic repair",
        "evidence":[artifact],"authority":"owner","criterion_compatible":true})
}

fn finding(id: &str, material: bool) -> Value {
    json!({"id":id,"location":"file.txt","scenario":"Synthetic scenario",
        "evidence":"Synthetic reasoning","uncertainty":"Synthetic fixture",
        "material":material,"recommendation":"Synthetic recommendation"})
}

/// A review under finding identity: reviewer-local IDs and `prior_refs`.
fn review(id: &str, artifact: &str, packet: &str, ids: &[&str], refs: &[&str]) -> Value {
    let verdict = if ids.is_empty() {
        "pass"
    } else {
        "changes_required"
    };
    let findings: Vec<_> = ids.iter().map(|id| finding(id, true)).collect();
    json!({"schema_version":2,"assignment":id,"artifact":artifact,"packet":packet,
        "verdict":verdict,
        "verification":[{"category":"reviewer_opinion","description":"Synthetic inspection",
            "object":artifact}],
        "limits":"No model ran.","findings":findings,"fresh_session":"synthetic receipt",
        "automatic_context":"unknown; no real reviewer","tool_boundary":"synthetic only",
        "prior_refs":refs})
}

/// The same review under the legacy contract: no `prior_refs`.
fn legacy(id: &str, artifact: &str, packet: &str, ids: &[&str]) -> Value {
    let mut review = review(id, artifact, packet, ids, &[]);
    review["schema_version"] = json!(1);
    review.as_object_mut().unwrap().remove("prior_refs");
    review
}

/// Round zero with reviewers A and B on one packet, then a changed artifact
/// and the follow-up packet with reviewers C and D prepared and completed.
fn two_rounds(f: &mut Fixture, first: impl Fn(&str, &str, &str) -> Value) -> [String; 4] {
    let a0 = f.freeze();
    let p0 = f.packet(&a0, 0);
    f.reviewer("A", "alpha", &p0);
    f.reviewer("B", "beta", &p0);
    f.accept(&first("A", &a0, &p0));
    f.accept(&first("B", &a0, &p0));
    fs::write(f.repo.join("file.txt"), "repaired\n").unwrap();
    let a1 = f.freeze();
    let p1 = f.packet(&a1, 1);
    f.reviewer("C", "alpha", &p1);
    f.reviewer("D", "beta", &p1);
    [a0, p0, a1, p1]
}

#[test]
fn capability_is_versioned_and_read_only() {
    let out = Command::new(env!("CARGO_BIN_EXE_agents-collab"))
        .args(["backend", "capabilities", "--json"])
        .output()
        .unwrap();
    assert!(out.status.success());
    let data = body(&out)["data"].clone();
    assert_eq!(data["finding_identity"], 1);
    assert_eq!(data["writes"], false);
}

/// The reported collision under the legacy contract, kept as the baseline:
/// a second reviewer and a follow-up that reuse `F1` are rejected, the
/// rejection carries the upgrade instruction, and nothing accepted changes.
#[test]
fn legacy_contract_still_rejects_reused_ids_with_an_upgrade_instruction() {
    for fenced in [false, true] {
        let mut f = Fixture::active(fenced);
        let format = f.format();
        let a0 = f.freeze();
        let p0 = f.packet(&a0, 0);
        f.reviewer("A", "alpha", &p0);
        f.reviewer("B", "beta", &p0);
        let first = f.accept(&legacy("A", &a0, &p0, &["F1"]));
        let accepted = f.record();
        for _ in 0..2 {
            let reason = f.import(&legacy("B", &a0, &p0, &["F1"]))["reason"].clone();
            let reason = reason.as_str().unwrap();
            assert!(reason.contains("duplicate finding identity"), "{reason}");
            assert!(reason.contains("schema_version 2"), "{reason}");
            assert!(reason.contains("prior_refs"), "{reason}");
        }
        let after = f.record();
        for field in [
            "reviews",
            "findings",
            "assignments",
            "packets",
            "current_artifact",
        ] {
            assert_eq!(after[field], accepted[field], "{field}");
        }
        assert_eq!(after["invalid_results"].as_array().unwrap().len(), 2);
        // A legacy record keeps its format, bare blocker names and bare lookup.
        assert_eq!(f.format(), format);
        assert_eq!(f.keys(), ["A/F1"]);
        let blockers = f.show()["blockers"].to_string();
        assert!(
            blockers.contains("material finding F1 unresolved"),
            "{blockers}"
        );
        assert_eq!(f.resolve("F1", &a0)["finding"], "A/F1");
        assert_eq!(f.record()["reviews"][0]["id"], first);
        // The retained original is exactly the submitted legacy bytes.
        let original = fs::read(f.record.join("objects").join(&first)).unwrap();
        let submitted = serde_json::to_vec(&legacy("A", &a0, &p0, &["F1"])).unwrap();
        assert_eq!(original, submitted);
    }
}

#[test]
fn reused_local_ids_get_distinct_keys_and_exact_dispositions() {
    for fenced in [false, true] {
        let mut f = Fixture::active(fenced);
        let [a0, _, a1, p1] = two_rounds(&mut f, |id, artifact, packet| {
            review(id, artifact, packet, &["F1"], &[])
        });
        // The first accepted review under the contract fences the record and
        // keeps its replay rules.
        assert_eq!(f.format(), if fenced { 11 } else { 10 });
        // A follow-up cites an earlier F1 and reports a new local F1.
        f.accept(&review("C", &a1, &p1, &["F1"], &["A/F1"]));
        // A passing follow-up cites earlier findings and creates none.
        f.accept(&review("D", &a1, &p1, &[], &["A/F1", "B/F1"]));
        assert_eq!(f.keys(), ["A/F1", "B/F1", "C/F1"]);
        let record = f.record();
        assert_eq!(record["findings"].as_array().unwrap().len(), 3);
        assert_eq!(record["reviews"][2]["spec"]["prior_refs"], json!(["A/F1"]));
        assert_eq!(
            record["reviews"][3]["spec"]["prior_refs"],
            json!(["A/F1", "B/F1"])
        );
        assert_eq!(record["reviews"][3]["spec"]["findings"], json!([]));
        // Blockers name each finding by its key.
        let blockers = f.show()["blockers"].to_string();
        for key in ["A/F1", "B/F1", "C/F1"] {
            let needle = format!("material finding {key} unresolved");
            assert!(blockers.contains(&needle), "{blockers}");
        }
        // The bare ID is ambiguous and lists the keys to choose from.
        f.refuse(
            "finding resolve",
            disposition("F1", &a0),
            "ambiguous finding F1: 3 recorded findings share this id; name one qualified key: \
             A/F1, B/F1, C/F1",
        );
        f.refuse(
            "finding resolve",
            disposition("Z/F1", &a0),
            "unknown finding Z/F1",
        );
        f.refuse("finding resolve", disposition("F9", &a0), "unknown finding");
        f.refuse(
            "finding resolve",
            disposition("b/F1", &a0),
            "unknown finding b/F1",
        );
        f.refuse(
            "finding resolve",
            disposition("B/%461", &a0),
            "finding key must be",
        );
        // A qualified key selects exactly one finding.
        assert_eq!(f.resolve("B/F1", &a0)["finding"], "B/F1");
        let findings = f.record()["findings"].clone();
        assert!(findings[0]["disposition"].is_null());
        assert_eq!(findings[1]["disposition"]["finding"], "B/F1");
        assert!(findings[2]["disposition"].is_null());
        let decisions: Vec<_> = f.show()["finding_keys"]
            .as_array()
            .unwrap()
            .iter()
            .map(|row| row["decision"].clone())
            .collect();
        assert_eq!(decisions, [Value::Null, json!("addressed"), Value::Null]);
        // The next mutation replays the whole history and commits.
        f.apply("task block", json!({"reason":"synthetic stop"}));
    }
}

#[test]
fn finding_id_syntax_has_the_same_diagnostic_and_limits_in_both_schemas() {
    for fenced in [false, true] {
        for schema in [1, 2] {
            let mut f = Fixture::active(fenced);
            let artifact = f.freeze();
            let packet = f.packet(&artifact, 0);
            f.reviewer("A", "alpha", &packet);
            let submit = |ids: &[&str]| match schema {
                1 => legacy("A", &artifact, &packet, ids),
                _ => review("A", &artifact, &packet, ids, &[]),
            };
            for id in ["finding.1", "", "_first", "-first", "café", &"F".repeat(41)] {
                let input = submit(&[id]);
                let original = f.reject(
                    &input,
                    "invalid finding ID: use 1-40 ASCII characters, starting with a letter or digit; \
                     then use letters, digits, '_' or '-' (example: finding-1)",
                );
                let stored = fs::read(f.record.join("objects").join(original)).unwrap();
                assert_eq!(stored, serde_json::to_vec(&input).unwrap());
            }
            f.accept(&submit(&["0", "finding-1", "F_2", &"F".repeat(40)]));
        }
    }
}

#[test]
fn invalid_identity_is_rejected_and_an_authorized_retry_keeps_the_assignment() {
    for fenced in [false, true] {
        let mut f = Fixture::active(fenced);
        let [_, _, a1, p1] = two_rounds(&mut f, |id, artifact, packet| {
            review(id, artifact, packet, &["F1"], &[])
        });
        let accepted = f.record();
        let limit = f.show()["effective_review_limit"].clone();
        let mut reference_as_new = review("C", &a1, &p1, &[], &[]);
        reference_as_new["verdict"] = json!("changes_required");
        reference_as_new["findings"] = json!([finding("A/F1", true)]);
        let mut unreferenced = legacy("C", &a1, &p1, &[]);
        unreferenced["schema_version"] = json!(2);
        let mut legacy_refs = legacy("C", &a1, &p1, &[]);
        legacy_refs["prior_refs"] = json!(["A/F1"]);
        let cases = [
            // Duplicate local findings in one review.
            (
                review("C", &a1, &p1, &["F1", "F1"], &[]),
                "duplicate finding identity",
            ),
            // An unknown reference, and a key recorded only by another task.
            (
                review("C", &a1, &p1, &[], &["Z/F1"]),
                "unknown prior finding reference Z/F1",
            ),
            (
                review("C", &a1, &p1, &[], &["other-task-review/F1"]),
                "unknown prior finding reference other-task-review/F1",
            ),
            (
                review("C", &a1, &p1, &[], &["A/F2"]),
                "unknown prior finding reference A/F2",
            ),
            // A reference presented as a new finding under an earlier assignment.
            (reference_as_new, "never reported as new"),
            (
                review("C", &a1, &p1, &["F1"], &["C/F1"]),
                "names this review's own assignment",
            ),
            (
                review("C", &a1, &p1, &[], &["F1"]),
                "invalid prior finding reference",
            ),
            (
                review("C", &a1, &p1, &[], &["A/%461"]),
                "invalid prior finding reference",
            ),
            (
                review("C", &a1, &p1, &[], &["A/F1", "A/F1"]),
                "duplicate prior finding reference",
            ),
            (unreferenced, "schema_version 2 requires prior_refs"),
            (legacy_refs, "prior_refs requires review schema_version 2"),
        ];
        let mut originals = Vec::new();
        for (rejected, needle) in &cases {
            originals.push(f.reject(rejected, needle));
        }
        // A rejected import leaves accepted state unchanged and keeps its
        // original as evidence; the reviewer stays completed.
        let after = f.record();
        for field in [
            "reviews",
            "findings",
            "assignments",
            "packets",
            "current_artifact",
        ] {
            assert_eq!(after[field], accepted[field], "{field}");
        }
        let retained: Vec<_> = after["invalid_results"]
            .as_array()
            .unwrap()
            .iter()
            .map(|attempt| attempt["object"].as_str().unwrap().to_owned())
            .collect();
        assert_eq!(retained, originals);
        for ((rejected, _), original) in cases.iter().zip(&originals) {
            let stored = fs::read(f.record.join("objects").join(original)).unwrap();
            assert_eq!(stored, serde_json::to_vec(rejected).unwrap());
        }
        // The authorized retry reuses the assignment: same launch time,
        // deadline, packet round and review limit, and no new assignment.
        f.accept(&review("C", &a1, &p1, &["F1"], &["A/F1", "B/F1"]));
        let retried = f.record();
        assert_eq!(retried["assignments"], accepted["assignments"]);
        assert_eq!(retried["packets"], accepted["packets"]);
        assert_eq!(f.show()["effective_review_limit"], limit);
        assert_eq!(
            retried["invalid_results"].as_array().unwrap().len(),
            cases.len()
        );
        assert_eq!(f.keys(), ["A/F1", "B/F1", "C/F1"]);
        // A completed review cannot be replaced, by import or by a receipt.
        f.reject(
            &review("C", &a1, &p1, &[], &[]),
            "assignment already has valid review",
        );
        let rerun = f.receipt("C", "running");
        f.refuse("assignment observe", rerun, "valid result already imported");
        assert_eq!(f.record()["reviews"], retried["reviews"]);
        assert_eq!(f.record()["findings"], retried["findings"]);
    }
}

fn database(f: &Fixture) -> rusqlite::Connection {
    rusqlite::Connection::open(f.record.join("state.sqlite3")).unwrap()
}

/// The response that one applied operation committed.
fn committed(f: &Fixture, key: &str) -> Value {
    let response: String = database(f)
        .query_row("SELECT response FROM operations WHERE key=?", [key], |r| {
            r.get(0)
        })
        .unwrap();
    serde_json::from_str(&response).unwrap()
}

/// Rewrite the stored response of one operation, as stored history only.
fn commit(f: &Fixture, key: &str, response: &Value) {
    database(f)
        .execute(
            "UPDATE operations SET response=? WHERE key=?",
            [&response.to_string(), key],
        )
        .unwrap();
}

fn cached(f: &Fixture) -> Value {
    let body: String = database(f)
        .query_row("SELECT body FROM state", [], |r| r.get(0))
        .unwrap();
    serde_json::from_str(&body).unwrap()
}

/// Rewrite the cached state together with the record format it names.
fn cache(f: &Fixture, state: &Value) {
    let format = state["schema_version"].as_i64().unwrap();
    database(f)
        .execute(
            "UPDATE state SET body=?, schema_version=?",
            rusqlite::params![state.to_string(), format],
        )
        .unwrap();
}

fn check_refused(f: &Fixture, needle: &str) {
    let out = execute(f, "task check", None, None);
    assert!(!out.status.success());
    let message = body(&out)["error"]["message"].as_str().unwrap().to_owned();
    assert!(message.contains(needle), "{message}");
}

/// `task check` refuses the record while `key` holds `changed`, and verifies
/// it again once `original` is restored.
fn check_refused_with(f: &Fixture, key: &str, original: &Value, changed: &Value, needle: &str) {
    commit(f, key, changed);
    check_refused(f, needle);
    commit(f, key, original);
    f.check();
}

/// The stored history that an engine without finding identity leaves for a
/// review of assignment C it refused, rewritten from the `response` and
/// `state` of this engine's acceptance of that review, which reported no
/// finding: a rejected result with no identity agreement, the original kept
/// as an invalid attempt, no review and the record `format` from before.
fn refused_by_an_earlier_engine(
    response: &Value,
    state: &Value,
    object: &str,
    format: u64,
) -> (Value, Value) {
    const REASON: &str = "unknown field `prior_refs`";
    let mut foreign = response.clone();
    foreign["result"] = json!({"validation":"rejected","original":object,"reason":REASON});
    let mut unreviewed = state.clone();
    unreviewed["schema_version"] = json!(format);
    unreviewed["reviews"].as_array_mut().unwrap().pop();
    let attempts = unreviewed["invalid_results"].as_array_mut().unwrap();
    attempts.push(
        json!({"object":object,"assignment":"C","at":state["created_at"],
        "error":REASON}),
    );
    (foreign, unreviewed)
}

/// A record that began under the legacy contract keeps its originals, format
/// and replay until a review under finding identity is accepted, which may
/// cite a legacy finding by its derived key.
#[test]
fn legacy_reviews_replay_unchanged_beside_identity_reviews() {
    for fenced in [false, true] {
        let mut f = Fixture::active(fenced);
        let format = f.format();
        let ids = |id: &str| format!("{id}-F1");
        let [a0, p0, a1, p1] = two_rounds(&mut f, |id, artifact, packet| {
            legacy(id, artifact, packet, &[&ids(id)])
        });
        assert_eq!(f.format(), format);
        assert_eq!(f.keys(), ["A/A-F1", "B/B-F1"]);
        let before = f.record();
        // Legacy originals keep their exact bytes and cached shape.
        for (index, id) in ["A", "B"].into_iter().enumerate() {
            let object = before["reviews"][index]["id"].as_str().unwrap();
            let stored = fs::read(f.record.join("objects").join(object)).unwrap();
            let submitted = legacy(id, &a0, &p0, &[&ids(id)]);
            assert_eq!(stored, serde_json::to_vec(&submitted).unwrap());
            assert!(before["reviews"][index]["spec"].get("prior_refs").is_none());
        }
        // The legacy bare lookup still resolves while it is unique.
        assert_eq!(f.resolve("A-F1", &a0)["finding"], "A/A-F1");
        // A legacy follow-up may not repeat a recorded ID, as before.
        f.reject(
            &legacy("C", &a1, &p1, &["A-F1"]),
            "duplicate finding identity",
        );
        // The same follow-up under finding identity cites the legacy finding
        // and reports its own local F1; the record is fenced from here on.
        f.accept(&review("C", &a1, &p1, &["F1"], &["A/A-F1"]));
        assert_eq!(f.format(), if fenced { 11 } else { 10 });
        assert_eq!(f.keys(), ["A/A-F1", "B/B-F1", "C/F1"]);
        let after = f.record();
        assert_eq!(after["reviews"][0], before["reviews"][0]);
        assert_eq!(after["reviews"][1], before["reviews"][1]);
        // Legacy and qualified lookups both select one finding.
        assert_eq!(f.resolve("B-F1", &a0)["finding"], "B/B-F1");
        assert_eq!(f.resolve("C/F1", &a0)["finding"], "C/F1");
        f.accept(&review("D", &a1, &p1, &[], &["B/B-F1", "C/F1"]));
        f.apply("task block", json!({"reason":"synthetic stop"}));
    }
}

const CACHED_FINDINGS: &str = "cached findings differ from the findings of their accepted reviews";
const CACHED_DECISIONS: &str = "cached finding disposition differs from its retained decisions";

/// Stored history only: what replay refuses when the cache or a committed
/// result disagrees with an accepted review under the contract.
#[test]
fn replay_binds_identity_to_committed_imports() {
    for fenced in [false, true] {
        let mut f = Fixture::active(fenced);
        let [_, _, a1, p1] = two_rounds(&mut f, |id, artifact, packet| {
            review(id, artifact, packet, &["F1"], &[])
        });
        let format = f.format();
        let valid = review("C", &a1, &p1, &[], &["A/F1"]);
        let object = sha256(&serde_json::to_vec(&valid).unwrap());
        assert_eq!(f.accept(&valid), object);
        let key = format!("op{}", f.seq);
        let (response, state) = (committed(&f, &key), cached(&f));
        // The accepted reviews of A and B already fenced this record, and no
        // engine without finding identity can open it. A later rejection
        // without the identity agreement is therefore history that no
        // engine committed, although the review passes today's rules.
        assert_eq!(format, if fenced { 11 } else { 10 });
        let (foreign, unreviewed) =
            refused_by_an_earlier_engine(&response, &state, &object, format);
        commit(&f, &key, &foreign);
        cache(&f, &unreviewed);
        check_refused(&f, "follows the finding identity fence");
        // The same rejection with this engine's agreement contradicts the
        // rules that engine applied: the review passes every one of them.
        let mut contradicted = foreign.clone();
        contradicted["result"]["finding_identity"] = json!(1);
        commit(&f, &key, &contradicted);
        check_refused(&f, "retained rejected review passes live validation");
        // An accepted review under the contract needs that agreement.
        let mut unagreed = response.clone();
        unagreed["result"]
            .as_object_mut()
            .unwrap()
            .remove("finding_identity");
        commit(&f, &key, &unagreed);
        cache(&f, &state);
        check_refused(&f, "without the identity agreement");
        commit(&f, &key, &response);
        // Cached findings of a review under the contract are its original's.
        let mut renamed = state.clone();
        renamed["findings"][1]["spec"]["id"] = json!("F2");
        cache(&f, &renamed);
        check_refused(&f, CACHED_FINDINGS);
        let mut reworded = state.clone();
        reworded["findings"][1]["spec"]["material"] = json!(false);
        cache(&f, &reworded);
        check_refused(&f, CACHED_FINDINGS);
        let mut dropped = state.clone();
        dropped["findings"].as_array_mut().unwrap().remove(0);
        cache(&f, &dropped);
        check_refused(&f, CACHED_FINDINGS);
        // The cached prior references are the original's.
        let mut rewritten = state.clone();
        rewritten["reviews"][2]["spec"]["prior_refs"] = json!(["B/F1"]);
        cache(&f, &rewritten);
        check_refused(&f, "cached reviews differ");
        // The fence is part of the committed record.
        let mut unfenced = state.clone();
        unfenced["schema_version"] = json!(if fenced { 9 } else { 8 });
        cache(&f, &unfenced);
        check_refused(&f, "missing its compatibility fence");
        cache(&f, &state);
        f.check();
        f.apply("task block", json!({"reason":"synthetic stop"}));
    }
}

/// An engine without finding identity wrote only before the fence. What it
/// left there keeps replaying: its rejection of a review that declares the
/// contract, its rejection of a review for an explicit null `prior_refs`,
/// and a disposition whose result names no key.
#[test]
fn history_from_an_engine_without_identity_replays_before_the_fence() {
    for fenced in [false, true] {
        let mut f = Fixture::active(fenced);
        let format = f.format();
        let [a0, _, a1, p1] = two_rounds(&mut f, |id, artifact, packet| {
            legacy(id, artifact, packet, &[&format!("{id}-F1")])
        });
        // A null `prior_refs` is a present field, never absence. This engine
        // refuses it under either contract, as an earlier engine refused the
        // unknown field, and that earlier rejection replays as one.
        for schema in [1, 2] {
            let mut null = legacy("C", &a1, &p1, &[]);
            null["schema_version"] = json!(schema);
            null["prior_refs"] = Value::Null;
            let object = f.reject(&null, "invalid type: null, expected a sequence");
            let key = format!("op{}", f.seq);
            let mut earlier = committed(&f, &key);
            earlier["result"] = json!({"validation":"rejected","original":object,
                "reason":"unknown field `prior_refs`"});
            commit(&f, &key, &earlier);
            f.check();
        }
        // The legacy lookup of an earlier engine committed no finding key.
        assert_eq!(f.resolve("A-F1", &a0)["finding"], "A/A-F1");
        let resolved = format!("op{}", f.seq);
        let named = committed(&f, &resolved);
        let mut bare = named.clone();
        bare["result"] = json!({"recorded":true});
        commit(&f, &resolved, &bare);
        f.check();
        assert_eq!(f.format(), format);
        // The first review under the contract that this engine accepts...
        let valid = review("C", &a1, &p1, &[], &["A/A-F1"]);
        let object = sha256(&serde_json::to_vec(&valid).unwrap());
        assert_eq!(f.accept(&valid), object);
        assert_eq!(f.format(), if fenced { 11 } else { 10 });
        let key = format!("op{}", f.seq);
        let (response, state) = (committed(&f, &key), cached(&f));
        // ...is one that an earlier engine, which still opens the unfenced
        // record, retains as rejected with no agreement. The review would
        // pass today's rules; its rejection still replays.
        let (foreign, unreviewed) =
            refused_by_an_earlier_engine(&response, &state, &object, format);
        commit(&f, &key, &foreign);
        cache(&f, &unreviewed);
        f.check();
        // With this engine's agreement the same rejection contradicts the
        // rules this engine applied.
        let mut contradicted = foreign.clone();
        contradicted["result"]["finding_identity"] = json!(1);
        commit(&f, &key, &contradicted);
        check_refused(&f, "retained rejected review passes live validation");
        // No engine accepted a review under the contract without agreeing.
        let mut unagreed = response.clone();
        unagreed["result"]
            .as_object_mut()
            .unwrap()
            .remove("finding_identity");
        commit(&f, &key, &unagreed);
        cache(&f, &state);
        check_refused(
            &f,
            "declares finding identity without the identity agreement",
        );
        commit(&f, &key, &response);
        f.check();
        // Past the fence only this engine resolves, and it names the key it
        // selected, for a bare lookup too.
        assert_eq!(f.resolve("B-F1", &a0)["finding"], "B/B-F1");
        let resolved = format!("op{}", f.seq);
        let named = committed(&f, &resolved);
        check_refused_with(
            &f,
            &resolved,
            &named,
            &bare,
            "follows the finding identity fence",
        );
        f.apply("task block", json!({"reason":"synthetic stop"}));
    }
}

/// The cached findings are the accepted originals' findings, and each cached
/// decision is the latest retained decision for exactly that finding, in a
/// legacy record and under finding identity.
#[test]
fn cached_findings_and_decisions_follow_retained_history() {
    for (fenced, identity) in [(false, false), (false, true), (true, false), (true, true)] {
        let mut f = Fixture::active(fenced);
        let local = |id: &str| {
            if identity {
                "F1".to_owned()
            } else {
                format!("{id}-F1")
            }
        };
        let [a0, _, a1, p1] = two_rounds(&mut f, |id, artifact, packet| {
            if identity {
                review(id, artifact, packet, &[&local(id)], &[])
            } else {
                legacy(id, artifact, packet, &[&local(id)])
            }
        });
        let first = format!("A/{}", local("A"));
        let second = format!("B/{}", local("B"));
        assert_eq!(f.keys(), [first.clone(), second.clone()]);
        // A cached ID that its original never reported derives a key that no
        // review recorded. The record is refused before any review can cite
        // that key, and nothing is committed.
        let state = cached(&f);
        let mut renamed = state.clone();
        renamed["findings"][0]["spec"]["id"] = json!("F2");
        cache(&f, &renamed);
        check_refused(&f, CACHED_FINDINGS);
        f.refuse(
            "review import",
            review("C", &a1, &p1, &[], &["A/F2"]),
            CACHED_FINDINGS,
        );
        let mut swapped = state.clone();
        swapped["findings"].as_array_mut().unwrap().swap(0, 1);
        cache(&f, &swapped);
        check_refused(&f, CACHED_FINDINGS);
        cache(&f, &state);
        f.check();
        // Resolve A's finding only. B's stays an unresolved blocker.
        assert_eq!(f.resolve(&first, &a0)["finding"], first);
        let resolved = format!("op{}", f.seq);
        let state = cached(&f);
        let decision = state["findings"][0]["disposition"].clone();
        assert_eq!(decision["finding"], first);
        assert!(state["findings"][1]["disposition"].is_null());
        let blocker = if identity { second.clone() } else { local("B") };
        let blockers = f.show()["blockers"].to_string();
        assert!(
            blockers.contains(&format!("material finding {blocker} unresolved")),
            "{blockers}"
        );
        // A's decision copied or moved onto B, dropped, or reworded.
        let mut copied = state.clone();
        copied["findings"][1]["disposition"] = decision.clone();
        let mut moved = copied.clone();
        moved["findings"][0]["disposition"] = Value::Null;
        let mut dropped = state.clone();
        dropped["findings"][0]["disposition"] = Value::Null;
        let mut reworded = state.clone();
        reworded["findings"][0]["disposition"]["decision"] = json!("rejected");
        for changed in [&copied, &moved, &dropped, &reworded] {
            cache(&f, changed);
            check_refused(&f, CACHED_DECISIONS);
            f.refuse(
                "task block",
                json!({"reason":"synthetic stop"}),
                CACHED_DECISIONS,
            );
        }
        cache(&f, &state);
        f.check();
        // The committed result names the finding the request selected.
        let named = committed(&f, &resolved);
        let mut other = named.clone();
        other["result"]["finding"] = json!(second);
        check_refused_with(&f, &resolved, &named, &other, "does not select the finding");
        let mut unknown = named.clone();
        unknown["result"]["finding"] = json!("Z/F1");
        check_refused_with(&f, &resolved, &named, &unknown, "names no finding");
        // A later decision for the same finding replaces the earlier one,
        // and B's finding still carries none.
        let mut later = disposition(&first, &a0);
        later["decision"] = json!("deferred");
        f.apply("finding resolve", later);
        let state = cached(&f);
        assert_eq!(state["findings"][0]["disposition"]["decision"], "deferred");
        assert!(state["findings"][1]["disposition"].is_null());
        let mut stale = state.clone();
        stale["findings"][0]["disposition"] = decision;
        cache(&f, &stale);
        check_refused(&f, CACHED_DECISIONS);
        cache(&f, &state);
        f.apply("task block", json!({"reason":"synthetic stop"}));
    }
}

/// Under finding identity the review and each verification and finding entry
/// are named objects. Derived deserialization also reads a positional array,
/// which the cache would then store as an object unlike its original. Each
/// positional form is refused at import, every refusal leaves the record
/// verifying and usable, and the authorized retry is accepted.
#[test]
fn positional_entries_are_refused_and_leave_the_record_usable() {
    for fenced in [false, true] {
        let mut f = Fixture::active(fenced);
        let a0 = f.freeze();
        let p0 = f.packet(&a0, 0);
        f.reviewer("A", "alpha", &p0);
        let before = f.record();
        let mut verification = review("A", &a0, &p0, &[], &[]);
        verification["verification"] = json!([["reviewer_opinion", "Inspected source", a0]]);
        let mut findings = review("A", &a0, &p0, &["F1"], &[]);
        findings["findings"] = json!([[
            "F1",
            "file.txt",
            "Synthetic scenario",
            "Synthetic reasoning",
            "Synthetic fixture",
            true,
            "Synthetic recommendation"
        ]]);
        let named = review("A", &a0, &p0, &[], &[]);
        let fields = [
            "schema_version",
            "assignment",
            "artifact",
            "packet",
            "verdict",
            "verification",
            "limits",
            "findings",
            "fresh_session",
            "automatic_context",
            "tool_boundary",
            "prior_refs",
        ];
        let whole = Value::Array(fields.iter().map(|field| named[*field].clone()).collect());
        for positional in [&verification, &findings, &whole] {
            // `reject` commits the refusal and `task check` verifies the record.
            f.reject(positional, "not a positional array");
        }
        let after = f.record();
        for field in ["reviews", "findings", "assignments", "current_artifact"] {
            assert_eq!(after[field], before[field], "{field}");
        }
        assert_eq!(after["invalid_results"].as_array().unwrap().len(), 3);
        assert_eq!(f.format(), before["schema_version"]);
        // The authorized retry with named entries is accepted and replays.
        f.accept(&review("A", &a0, &p0, &["F1"], &[]));
        assert_eq!(f.keys(), ["A/F1"]);
        f.apply("task block", json!({"reason":"synthetic stop"}));
    }
}

/// Stored history only: the committed rejection of `original`, a review of C
/// that reports no finding, rewritten as an acceptance that keeps the
/// identity agreement, with the cached review that acceptance adds.
fn accepted_instead(
    response: &Value,
    state: &Value,
    object: &str,
    original: &Value,
) -> (Value, Value) {
    let mut accepted = response.clone();
    accepted["result"] = json!({"validation":"valid_structure_only","review":object,
        "truth_and_authority":"not_attested","finding_identity":1});
    let mut reviewed = state.clone();
    let attempts = reviewed["invalid_results"].as_array_mut().unwrap();
    attempts.retain(|attempt| attempt["object"] != object);
    let mut spec = original.clone();
    if spec["prior_refs"].is_null() {
        spec.as_object_mut().unwrap().remove("prior_refs");
    }
    let cached_review = json!({"id":object,"at":state["created_at"],"actor":"owner","spec":spec});
    reviewed["reviews"]
        .as_array_mut()
        .unwrap()
        .push(cached_review);
    (accepted, reviewed)
}

/// An engine with finding identity parsed and structurally validated every
/// original it accepted, whatever its review schema. A legacy original that
/// those rules refuse, here for a `prior_refs` array or null, cannot replay
/// as accepted under that agreement in any record format. The genuine
/// rejections keep replaying, including an earlier engine's before the fence.
#[test]
fn judged_legacy_originals_replay_under_the_current_rules() {
    for (fenced, identity) in [(false, false), (false, true), (true, false), (true, true)] {
        let mut f = Fixture::active(fenced);
        let [_, _, a1, p1] = two_rounds(&mut f, |id, artifact, packet| {
            if identity {
                review(id, artifact, packet, &["F1"], &[])
            } else {
                legacy(id, artifact, packet, &[&format!("{id}-F1")])
            }
        });
        let cited = if identity { "A/F1" } else { "A/A-F1" };
        for (refs, needle) in [
            (
                json!([cited]),
                "prior_refs requires review schema_version 2",
            ),
            (Value::Null, "invalid type: null, expected a sequence"),
        ] {
            let mut invalid = legacy("C", &a1, &p1, &[]);
            invalid["prior_refs"] = refs;
            let object = f.reject(&invalid, needle);
            let key = format!("op{}", f.seq);
            let (response, state) = (committed(&f, &key), cached(&f));
            let (accepted, reviewed) = accepted_instead(&response, &state, &object, &invalid);
            commit(&f, &key, &accepted);
            cache(&f, &reviewed);
            check_refused(
                &f,
                if fenced {
                    needle
                } else {
                    "live review structure"
                },
            );
            f.refuse("task block", json!({"reason":"synthetic stop"}), "");
            // The genuine rejection replays.
            commit(&f, &key, &response);
            cache(&f, &state);
            f.check();
            // So does an earlier engine's rejection without the agreement,
            // which only an unfenced record can hold.
            let mut earlier = response.clone();
            earlier["result"] = json!({"validation":"rejected","original":object,
                "reason":"unknown field `prior_refs`"});
            commit(&f, &key, &earlier);
            if identity {
                check_refused(&f, "follows the finding identity fence");
            } else {
                f.check();
            }
            commit(&f, &key, &response);
            f.check();
        }
        f.accept(&review("C", &a1, &p1, &[], &[cited]));
        f.apply("task block", json!({"reason":"synthetic stop"}));
    }
}

/// The legacy review field order, as derived deserialization reads a
/// positional review.
const LEGACY_FIELDS: [&str; 11] = [
    "schema_version",
    "assignment",
    "artifact",
    "packet",
    "verdict",
    "verification",
    "limits",
    "findings",
    "fresh_session",
    "automatic_context",
    "tool_boundary",
];

/// One named object as the positional array derived deserialization reads.
fn positional(named: &Value, fields: &[&str]) -> Value {
    Value::Array(fields.iter().map(|field| named[*field].clone()).collect())
}

fn positional_finding(named: &Value) -> Value {
    positional(
        named,
        &[
            "id",
            "location",
            "scenario",
            "evidence",
            "uncertainty",
            "material",
            "recommendation",
        ],
    )
}

fn positional_evidence(named: &Value) -> Value {
    positional(named, &["category", "description", "object"])
}

/// The positional forms of one named legacy review: a positional finding,
/// a positional verification entry, and a whole positional review whose
/// entries are positional too.
fn positional_forms(named: &Value) -> [Value; 3] {
    let entries = |field: &str, convert: fn(&Value) -> Value| {
        Value::Array(
            named[field]
                .as_array()
                .unwrap()
                .iter()
                .map(convert)
                .collect(),
        )
    };
    let mut finding = named.clone();
    finding["findings"] = entries("findings", positional_finding);
    let mut verification = named.clone();
    verification["verification"] = entries("verification", positional_evidence);
    let mut inner = finding.clone();
    inner["verification"] = verification["verification"].clone();
    [finding, verification, positional(&inner, &LEGACY_FIELDS)]
}

/// A new legacy (schema 1) import is held to the same named-object rule as
/// one under finding identity, in every replay branch: a record before
/// format 9, format 9, and the fenced formats 10 and 11. Each positional
/// form is refused, the refusal leaves accepted state unchanged and the
/// record verifying, and the named retry is accepted and resolvable.
#[test]
fn new_legacy_positional_imports_are_refused_in_every_record_format() {
    for (fenced, identity) in [(false, false), (false, true), (true, false), (true, true)] {
        let mut f = Fixture::active(fenced);
        let [_, _, a1, p1] = two_rounds(&mut f, |id, artifact, packet| {
            if identity {
                review(id, artifact, packet, &["F1"], &[])
            } else {
                legacy(id, artifact, packet, &[&format!("{id}-F1")])
            }
        });
        let format = f.format();
        match (fenced, identity) {
            (false, false) => assert!(format < 9),
            (true, false) => assert_eq!(format, 9),
            (false, true) => assert_eq!(format, 10),
            (true, true) => assert_eq!(format, 11),
        }
        let before = f.record();
        // The reported case: a changes_required review with one finding
        // written as a positional array, no prior_refs and valid named
        // verification, from an eligible reviewer.
        let named = legacy("C", &a1, &p1, &["C-F1"]);
        for form in positional_forms(&named) {
            // `reject` commits the refusal and `task check` verifies the record.
            f.reject(&form, "not a positional array");
        }
        let after = f.record();
        for field in ["reviews", "findings", "assignments", "current_artifact"] {
            assert_eq!(after[field], before[field], "{field}");
        }
        let attempts = |state: &Value| state["invalid_results"].as_array().unwrap().len();
        assert_eq!(attempts(&after), attempts(&before) + 3);
        assert_eq!(f.format(), format);
        // The authorized retry with named objects is accepted and replays.
        f.accept(&named);
        assert_eq!(f.keys().last().unwrap(), "C/C-F1");
        assert_eq!(f.resolve("C/C-F1", &a1)["finding"], "C/C-F1");
        f.apply("task block", json!({"reason":"synthetic stop"}));
    }
}

/// Stored history only: this engine's committed rejection of `object`
/// rewritten as the acceptance that an engine without finding identity
/// committed for the same bytes: no identity agreement, no invalid attempt,
/// and the typed review and findings that engine cached from `spec`.
fn accepted_by_an_earlier_engine(
    response: &Value,
    state: &Value,
    object: &str,
    spec: &Value,
) -> (Value, Value) {
    let mut accepted = response.clone();
    accepted["result"] = json!({"validation":"valid_structure_only","review":object,
        "truth_and_authority":"not_attested"});
    let mut reviewed = state.clone();
    let attempts = reviewed["invalid_results"].as_array_mut().unwrap();
    attempts.retain(|attempt| attempt["object"] != object);
    let at = state["created_at"].clone();
    reviewed["reviews"]
        .as_array_mut()
        .unwrap()
        .push(json!({"id":object,"at":at,"actor":"owner","spec":spec}));
    let findings = reviewed["findings"].as_array_mut().unwrap();
    for finding in spec["findings"].as_array().unwrap() {
        findings.push(
            json!({"spec":finding,"review":object,"artifact":spec["artifact"],
            "disposition":null}),
        );
    }
    (accepted, reviewed)
}

/// CLI 0.1.10 read a positional legacy review or entry as its typed
/// specification, accepted it and cached that. Such history, before the
/// fence and without the identity agreement, keeps replaying in a record
/// before format 9 and in format 9: its findings, keys and verdict rule are
/// read from the typed representation, a bare lookup selects the finding,
/// and a later import may not repeat its ID. The same history carrying the
/// identity agreement is refused, as this engine never accepted it.
#[test]
fn earlier_engine_positional_legacy_history_keeps_replaying() {
    for fenced in [false, true] {
        let mut f = Fixture::active(fenced);
        let format = f.format();
        let [_, _, a1, p1] = two_rounds(&mut f, |id, artifact, packet| {
            legacy(id, artifact, packet, &[&format!("{id}-F1")])
        });
        // C: changes_required with a positional material finding. D: a pass
        // whose whole review and entries are positional, with one finding
        // that is not material.
        let c = legacy("C", &a1, &p1, &["C-F1"]);
        let mut d = legacy("D", &a1, &p1, &[]);
        d["findings"] = json!([finding("D-F1", false)]);
        let [c_finding, _, _] = positional_forms(&c);
        let [_, _, d_whole] = positional_forms(&d);
        for (original, spec) in [(&c_finding, &c), (&d_whole, &d)] {
            let object = f.reject(original, "not a positional array");
            let key = format!("op{}", f.seq);
            let (response, state) = (committed(&f, &key), cached(&f));
            let (accepted, reviewed) =
                accepted_by_an_earlier_engine(&response, &state, &object, spec);
            commit(&f, &key, &accepted);
            cache(&f, &reviewed);
            f.check();
            // With this engine's agreement, the same acceptance contradicts
            // the named-object rule it applied.
            let mut judged = accepted.clone();
            judged["result"]["finding_identity"] = json!(1);
            let needle = if fenced {
                "not a positional array"
            } else {
                "live review structure"
            };
            check_refused_with(&f, &key, &accepted, &judged, needle);
            if spec["assignment"] == "C" {
                // The historical finding is recorded, so a later legacy
                // review may not repeat its ID.
                f.reject(
                    &legacy("D", &a1, &p1, &["C-F1"]),
                    "duplicate finding identity",
                );
            }
        }
        assert_eq!(f.format(), format);
        assert_eq!(f.keys(), ["A/A-F1", "B/B-F1", "C/C-F1", "D/D-F1"]);
        // The legacy bare lookup and the qualified key select them.
        assert_eq!(f.resolve("C-F1", &a1)["finding"], "C/C-F1");
        assert_eq!(f.resolve("D/D-F1", &a1)["finding"], "D/D-F1");
        // A cached finding that the typed original never reported is refused.
        let state = cached(&f);
        let mut renamed = state.clone();
        renamed["findings"][2]["spec"]["id"] = json!("C-F2");
        cache(&f, &renamed);
        check_refused(&f, CACHED_FINDINGS);
        cache(&f, &state);
        f.check();
        f.apply("task block", json!({"reason":"synthetic stop"}));
    }
}

const BLOCKED_REASON: &str =
    "review explicitly blocked/incomplete; reconcile existing assignment after restored access";

/// Stored history only: this engine's committed rejection of `object`, a
/// blocked review of C, rewritten as the incomplete disposition that an
/// engine without finding identity would commit: no identity agreement, C
/// blocked and the original kept as its invalid attempt.
fn blocked_by_an_earlier_engine(response: &Value, state: &Value, object: &str) -> (Value, Value) {
    let mut incomplete = response.clone();
    incomplete["result"] =
        json!({"validation":"incomplete","original":object,"reason":BLOCKED_REASON});
    let mut blocked = state.clone();
    for attempt in blocked["invalid_results"].as_array_mut().unwrap() {
        if attempt["object"] == object {
            attempt["error"] = json!(BLOCKED_REASON);
        }
    }
    for assignment in blocked["assignments"].as_array_mut().unwrap() {
        if assignment["spec"]["id"] == "C" {
            assignment["state"] = json!("blocked");
        }
    }
    (incomplete, blocked)
}

/// Every engine without finding identity read a review as the eleven legacy
/// fields and refused a `prior_refs` field, named or as a twelfth positional
/// element, before either disposition. Accepted or incomplete history without
/// the identity agreement that carries one, including the reported whole
/// positional review whose twelfth element is an empty array and which
/// repeats the recorded A-F1, is refused in a record before format 9 and in
/// format 9 rather than kept as an older shape that skips the duplicate bare
/// ID rule. The eleven-field positional review is refused for that duplicate.
/// The genuine rejections of both engines keep replaying.
#[test]
fn earlier_engine_history_never_carries_prior_refs() {
    for fenced in [false, true] {
        let mut f = Fixture::active(fenced);
        let format = f.format();
        let [_, _, a1, p1] = two_rounds(&mut f, |id, artifact, packet| {
            legacy(id, artifact, packet, &[&format!("{id}-F1")])
        });
        let repeated = legacy("C", &a1, &p1, &["A-F1"]);
        let mut blocked = legacy("C", &a1, &p1, &[]);
        blocked["verdict"] = json!("blocked");
        let twelve = |spec: &Value, refs: Value| {
            let [_, _, mut whole] = positional_forms(spec);
            whole.as_array_mut().unwrap().push(refs);
            whole
        };
        let named = |spec: &Value, refs: Value| {
            let mut named = spec.clone();
            named["prior_refs"] = refs;
            named
        };
        let entries = |spec: &Value| {
            let [_, verification, _] = positional_forms(spec);
            named(&verification, json!([]))
        };
        const CARRIES: &str = "carries prior_refs";
        const NULL: &str = "invalid type: null, expected a sequence";
        for spec in [&repeated, &blocked] {
            let [_, _, eleven] = positional_forms(spec);
            // (original, this engine's rejection, the replay refusal of an
            // earlier engine's disposition)
            let mut cases = vec![
                (twelve(spec, json!([])), "not a positional array", CARRIES),
                (
                    twelve(spec, json!(["A/A-F1"])),
                    "not a positional array",
                    CARRIES,
                ),
                (
                    named(spec, json!([])),
                    "prior_refs requires review schema_version 2",
                    CARRIES,
                ),
                // Format 9 parses its originals as the current specification,
                // which refuses the null first.
                (
                    named(spec, Value::Null),
                    NULL,
                    if fenced { NULL } else { CARRIES },
                ),
                (entries(spec), "not a positional array", CARRIES),
            ];
            if spec["verdict"] != "blocked" {
                // Without the twelfth element the duplicate rule refuses it.
                cases.push((
                    eleven,
                    "not a positional array",
                    "duplicate finding identity",
                ));
            }
            for (original, needle, refused) in cases {
                let object = f.reject(&original, needle);
                let key = format!("op{}", f.seq);
                let (response, state) = (committed(&f, &key), cached(&f));
                let (earlier, earlier_state) = if spec["verdict"] == "blocked" {
                    blocked_by_an_earlier_engine(&response, &state, &object)
                } else {
                    accepted_by_an_earlier_engine(&response, &state, &object, spec)
                };
                commit(&f, &key, &earlier);
                cache(&f, &earlier_state);
                check_refused(&f, refused);
                // The genuine rejection replays, and so does an earlier
                // engine's rejection of the same bytes.
                commit(&f, &key, &response);
                cache(&f, &state);
                f.check();
                let mut unknown = response.clone();
                unknown["result"] = json!({"validation":"rejected","original":object,
                    "reason":"unknown field `prior_refs`"});
                commit(&f, &key, &unknown);
                f.check();
                commit(&f, &key, &response);
                f.check();
            }
        }
        assert_eq!(f.format(), format);
        assert_eq!(f.keys(), ["A/A-F1", "B/B-F1"]);
        // The authorized named retry is accepted and resolvable.
        f.accept(&legacy("C", &a1, &p1, &["C-F1"]));
        assert_eq!(f.resolve("C-F1", &a1)["finding"], "C/C-F1");
        f.apply("task block", json!({"reason":"synthetic stop"}));
    }
}

/// Stored history only: `original` is committed as this engine's rejection
/// (`needle`) of a review of C, then rewritten as the disposition that an
/// engine without finding identity would have committed for the verdict of
/// `spec`, its typed reading: accepted with `spec` cached, or incomplete with
/// C blocked. `task check` must refuse that history with `refused`. The
/// genuine rejection and an earlier engine's rejection of the same bytes
/// both keep replaying, and the record verifies as before.
fn earlier_disposition_is_refused(
    f: &mut Fixture,
    original: &Value,
    spec: &Value,
    needle: &str,
    refused: &str,
) {
    let object = f.reject(original, needle);
    let key = format!("op{}", f.seq);
    let (response, state) = (committed(f, &key), cached(f));
    let (earlier, earlier_state) = if spec["verdict"] == "blocked" {
        blocked_by_an_earlier_engine(&response, &state, &object)
    } else {
        accepted_by_an_earlier_engine(&response, &state, &object, spec)
    };
    commit(f, &key, &earlier);
    cache(f, &earlier_state);
    check_refused(f, refused);
    commit(f, &key, &response);
    cache(f, &state);
    f.check();
    let mut rejected = response.clone();
    rejected["result"] = json!({"validation":"rejected","original":object,
        "reason":"duplicate finding identity"});
    commit(f, &key, &rejected);
    f.check();
    commit(f, &key, &response);
    f.check();
}

/// Every engine without finding identity, back to the first, read a plain
/// review as the eleven legacy fields, named or positional, and applied the
/// whole review structure, distinct finding IDs within the review and
/// nonempty limits included, and then the task-wide bare ID rule, before it
/// accepted a review or recorded it as incomplete. None of those rules has
/// changed for a legacy review since. Accepted or incomplete history without
/// the identity agreement whose original that specification reads but those
/// rules refuse was therefore never committed. It is refused in a record
/// before format 9 and in format 9, rather than kept as an older shape that
/// skips the legacy ID rules. This includes the reported eleven-field
/// positional review that repeats one ID within itself and one already
/// accepted for A. Genuine rejections keep replaying, and so does an earlier
/// engine's valid positional acceptance.
#[test]
fn earlier_engine_history_keeps_the_legacy_review_rules() {
    const LOCAL: &str = "live review structure: duplicate finding identity";
    const LIMITS: &str = "verification limits must be nonempty";
    const TASK_WIDE: &str = "live record at its revision: duplicate finding identity";
    const POSITIONAL: &str = "not a positional array";
    for fenced in [false, true] {
        let mut f = Fixture::active(fenced);
        let format = f.format();
        let [_, _, a1, p1] = two_rounds(&mut f, |id, artifact, packet| {
            legacy(id, artifact, packet, &[&format!("{id}-F1")])
        });
        for verdict in ["changes_required", "blocked"] {
            let spec = |ids: &[&str], limits: &str| {
                let mut spec = legacy("C", &a1, &p1, ids);
                spec["verdict"] = json!(verdict);
                spec["limits"] = json!(limits);
                spec
            };
            let eleven = |spec: &Value| {
                let [_, _, whole] = positional_forms(spec);
                whole
            };
            let repeated = spec(&["A-F1", "A-F1"], "No model ran.");
            let local = spec(&["C-F1", "C-F1"], "No model ran.");
            let unlimited = spec(&["A-F1"], "");
            let blank = spec(&[], " ");
            let task_wide = spec(&["A-F1"], "No model ran.");
            // (original, its typed reading, this engine's rejection, the
            // replay refusal of an earlier engine's disposition)
            let cases = [
                (eleven(&repeated), &repeated, POSITIONAL, LOCAL),
                (
                    repeated.clone(),
                    &repeated,
                    "duplicate finding identity",
                    LOCAL,
                ),
                (eleven(&local), &local, POSITIONAL, LOCAL),
                (local.clone(), &local, "duplicate finding identity", LOCAL),
                (eleven(&unlimited), &unlimited, POSITIONAL, LIMITS),
                (unlimited.clone(), &unlimited, LIMITS, LIMITS),
                (blank.clone(), &blank, LIMITS, LIMITS),
                // Control: a valid structure, so the task-wide rule refuses.
                (eleven(&task_wide), &task_wide, POSITIONAL, TASK_WIDE),
                (
                    task_wide.clone(),
                    &task_wide,
                    "duplicate finding identity",
                    TASK_WIDE,
                ),
            ];
            for (original, typed, needle, refused) in &cases {
                earlier_disposition_is_refused(&mut f, original, typed, needle, refused);
            }
        }
        assert_eq!(f.format(), format);
        assert_eq!(f.keys(), ["A/A-F1", "B/B-F1"]);
        // Control: an earlier engine's acceptance of a valid eleven-field
        // positional review keeps replaying and records its finding.
        let valid = legacy("C", &a1, &p1, &["C-F1"]);
        let [_, _, whole] = positional_forms(&valid);
        let object = f.reject(&whole, POSITIONAL);
        let key = format!("op{}", f.seq);
        let (response, state) = (committed(&f, &key), cached(&f));
        let (accepted, reviewed) =
            accepted_by_an_earlier_engine(&response, &state, &object, &valid);
        commit(&f, &key, &accepted);
        cache(&f, &reviewed);
        f.check();
        assert_eq!(f.keys(), ["A/A-F1", "B/B-F1", "C/C-F1"]);
        assert_eq!(f.resolve("C-F1", &a1)["finding"], "C/C-F1");
        // The authorized named review of D is accepted and resolvable.
        f.accept(&legacy("D", &a1, &p1, &["D-F1"]));
        assert_eq!(f.resolve("D-F1", &a1)["finding"], "D/D-F1");
        assert_eq!(f.format(), format);
        f.apply("task block", json!({"reason":"synthetic stop"}));
    }
}

/// Every engine without finding identity refused any review schema other
/// than 1 before either disposition, and schema 2 is the identity contract
/// that needs the agreement. Accepted or incomplete history without the
/// agreement that names schema 0 or 3 is refused in a record before format 9
/// and in format 9, named or as an eleven-field positional review, and
/// whether or not the current specification reads the original. No schema
/// is reconstructed from it. Genuine rejections keep replaying.
#[test]
fn earlier_engine_history_needs_review_schema_1() {
    const SCHEMA: &str = "unsupported review schema";
    for fenced in [false, true] {
        let mut f = Fixture::active(fenced);
        let format = f.format();
        let [_, _, a1, p1] = two_rounds(&mut f, |id, artifact, packet| {
            legacy(id, artifact, packet, &[&format!("{id}-F1")])
        });
        for schema in [0, 3] {
            for verdict in ["changes_required", "blocked"] {
                let mut spec = legacy("C", &a1, &p1, &["C-F1"]);
                spec["schema_version"] = json!(schema);
                spec["verdict"] = json!(verdict);
                let [_, _, whole] = positional_forms(&spec);
                earlier_disposition_is_refused(&mut f, &spec, &spec, SCHEMA, SCHEMA);
                earlier_disposition_is_refused(
                    &mut f,
                    &whole,
                    &spec,
                    "not a positional array",
                    SCHEMA,
                );
                // A named original that the current specification cannot
                // read keeps its recorded shape before format 9, which still
                // names the unsupported schema. Format 9 reads it first.
                let mut unreadable = spec.clone();
                unreadable["schema_note"] = json!("Synthetic unknown field");
                let refused = if fenced { "unknown field" } else { SCHEMA };
                earlier_disposition_is_refused(
                    &mut f,
                    &unreadable,
                    &spec,
                    "unknown field",
                    refused,
                );
            }
        }
        assert_eq!(f.format(), format);
        assert_eq!(f.keys(), ["A/A-F1", "B/B-F1"]);
        f.accept(&legacy("C", &a1, &p1, &["C-F1"]));
        assert_eq!(f.resolve("C-F1", &a1)["finding"], "C/C-F1");
        f.apply("task block", json!({"reason":"synthetic stop"}));
    }
}
