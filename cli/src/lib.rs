#![cfg(unix)]
mod agy_review;
mod agy_writer;
mod finding_identity;
mod freehand_review;
mod grok_acp;
mod grok_writer;
mod profile;
mod snapshot;
mod storage;
pub mod subscription;
use anyhow::{Context, Result, bail, ensure};
/// Finding identity contract version that `backend capabilities` advertises.
pub use finding_identity::CAPABILITY as FINDING_IDENTITY;
use profile::Profile;
use rusqlite::{Connection, OptionalExtension, TransactionBehavior, params};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::{
    collections::{BTreeMap, BTreeSet},
    fs::{self, File},
    os::unix::fs::PermissionsExt,
    path::{Path, PathBuf},
    time::Duration,
};
use storage::*;

fn flag_is_off(value: &bool) -> bool {
    !value
}

pub struct Request {
    pub command: String,
    pub record: Option<PathBuf>,
    pub input: Option<PathBuf>,
    pub profile: Option<PathBuf>,
    pub key: Option<String>,
    pub expect: Option<u64>,
    pub actor: Option<String>,
}
#[derive(Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Requirement {
    id: String,
    text: String,
    source: String,
    kind: String,
}
#[derive(Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct UnavailableWriter {
    agent: String,
    reason: String,
}

#[derive(Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct WriterRecipeRun {
    name: String,
    effort: Option<String>,
    unavailable: Vec<UnavailableWriter>,
    profile_hash: String,
}

impl WriterRecipeRun {
    fn members<'a>(&self, profile: &'a Profile) -> Result<&'a [String]> {
        Ok(profile
            .routing
            .writer_recipes
            .get(&self.name)
            .context("unknown writer recipe")?)
    }

    fn selection(&self, profile: &Profile, agent: &str) -> Result<profile::Agent> {
        let mut selection = profile.agent(agent)?;
        if let Some(effort) = &self.effort {
            selection.reasoning = effort.clone();
        }
        Ok(selection)
    }

    fn advance<'a>(
        &self,
        profile: &'a Profile,
        reviewers: &[String],
        preflight_skipped: usize,
        unavailable: UnavailableWriter,
    ) -> Result<(Vec<UnavailableWriter>, Option<&'a str>)> {
        let members = self.members(profile)?;
        let current = self.unavailable.len() + preflight_skipped;
        ensure!(
            members.get(current) == Some(&unavailable.agent),
            "unavailable agent must be the current writer candidate"
        );
        nonempty(&unavailable.reason, "host preflight unavailability reason")?;
        let mut skipped = vec![unavailable];
        for candidate in members.iter().skip(current + 1) {
            if !reviewers.contains(candidate) {
                return Ok((skipped, Some(candidate.as_str())));
            }
            skipped.push(UnavailableWriter {
                agent: candidate.clone(),
                reason: "candidate is a fixed independent reviewer".into(),
            });
        }
        Ok((skipped, None))
    }
}
#[derive(Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct TaskSpec {
    schema_version: u64,
    project: String,
    task: String,
    repository: PathBuf,
    requirements: Vec<Requirement>,
    authority_boundaries: Vec<String>,
    writer: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    writer_recipe: Option<WriterRecipeRun>,
    editable_scope: Vec<String>,
    #[serde(default, skip_serializing_if = "flag_is_off")]
    agy_create_with_scratch: bool,
    reviewers: Vec<String>,
    #[serde(default, skip_serializing_if = "flag_is_off")]
    review_required: bool,
    required_checks: Vec<String>,
    required_approvals: Vec<String>,
    decision_authorities: Vec<String>,
}
#[derive(Clone, Serialize, Deserialize)]
struct Artifact {
    id: String,
    created_at: u64,
    actor: String,
    manifest: snapshot::Manifest,
}
#[derive(Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Evidence {
    category: String,
    description: String,
    object: String,
}
fn review_purpose() -> String {
    "review".into()
}
#[derive(Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct PacketSpec {
    #[serde(default = "review_purpose")]
    purpose: String,
    artifact: String,
    round: u64,
    instructions: String,
    access_policy: String,
    coverage: BTreeMap<String, Vec<String>>,
    evidence: Vec<Evidence>,
    neutral_initial: bool,
}
#[derive(Clone, Serialize, Deserialize)]
struct Packet {
    id: String,
    created_at: u64,
    actor: String,
    spec: PacketSpec,
}
#[derive(Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct AssignmentSpec {
    id: String,
    packet: String,
    agent: String,
    role: String,
    editable_scope: Vec<String>,
    output_destination: String,
}
#[derive(Clone, Serialize, Deserialize)]
struct Observation {
    at: u64,
    receipt: Receipt,
    raw: String,
    /// Verification object for a FreeHand writer completion, which binds this
    /// receipt to the retained result and stdout objects.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    freehand_evidence: Option<String>,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct FreeHandWriterCompletion {
    result: PathBuf,
    events: PathBuf,
    receipt: Receipt,
}
#[derive(Clone, Serialize, Deserialize)]
struct Assignment {
    spec: AssignmentSpec,
    created_at: u64,
    actor: String,
    requested: profile::Agent,
    state: String,
    launch_at: Option<u64>,
    deadline: Option<u64>,
    observations: Vec<Observation>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    continuation: Option<Continuation>,
}
#[derive(Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct HandoffSpec {
    assignment: String,
    replacement: String,
    packet: String,
    agent: String,
    // Only a missing frozen-profile identity may be explicitly selected locally.
    selection: Option<profile::Agent>,
    output_destination: String,
    decision: String,
    authority: String,
    decision_evidence: Vec<String>,
    reason: String,
    previous_invocation: String,
    timing: String,
    instructions: String,
    partial_work: Option<snapshot::Selection>,
}
#[derive(Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct ReviewExtensionSpec {
    packet: String,
    previous_limit: u64,
    new_limit: u64,
    authority: String,
    decision_evidence: Vec<String>,
    reason: String,
}
#[derive(Clone, Serialize, Deserialize)]
struct ReviewExtension {
    spec: ReviewExtensionSpec,
    at: u64,
    actor: String,
}
#[derive(Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct CommitAcceptanceSpec {
    artifact: String,
    commit: String,
    authority: String,
    decision_evidence: Vec<String>,
    reason: String,
}
#[derive(Clone, Serialize, Deserialize)]
struct CommitAcceptance {
    id: String,
    spec: CommitAcceptanceSpec,
    at: u64,
    actor: String,
    manifest: snapshot::Manifest,
}
#[derive(Clone, Serialize, Deserialize)]
struct Continuation {
    handoff: HandoffSpec,
    original_requested: profile::Agent,
    preserved_work: Option<String>,
}
#[derive(Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Receipt {
    schema_version: u64,
    assignment: String,
    state: String,
    invocation: Option<String>,
    process_start: Option<String>,
    interface_model: Option<String>,
    interface_effort: Option<String>,
    observed_model: Option<String>,
    observed_effort: Option<String>,
    boundary_observations: String,
    exit_code: Option<i64>,
    reason: String,
    reconciled: bool,
    absence_established: bool,
    #[serde(default, skip_serializing_if = "flag_is_off")]
    agy_chunks: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    grok_writer: Option<grok_writer::Completion>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    grok_resume: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    grok_proposal_retry: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    agy_launch_nonce: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    agy_resume: Option<agy_writer::Resume>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    agy_writer: Option<agy_writer::Completion>,
}
#[derive(Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct FindingSpec {
    id: String,
    location: String,
    scenario: String,
    evidence: String,
    uncertainty: String,
    material: bool,
    recommendation: String,
}
#[derive(Clone, Serialize, Deserialize)]
struct Finding {
    spec: FindingSpec,
    review: String,
    artifact: String,
    disposition: Option<Disposition>,
}
#[derive(Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct ReviewSpec {
    schema_version: u64,
    assignment: String,
    artifact: String,
    packet: String,
    verdict: String,
    verification: Vec<Evidence>,
    limits: String,
    findings: Vec<FindingSpec>,
    fresh_session: String,
    automatic_context: String,
    tool_boundary: String,
    /// Qualified keys of findings from accepted earlier reviews that this
    /// review refers to. Required, possibly empty, under finding identity
    /// (`schema_version` 2) and absent from a legacy review, whose recorded
    /// shape is unchanged. A present field is an array: an explicit null is
    /// not absence, so every engine refuses it under either contract.
    #[serde(
        default,
        deserialize_with = "finding_identity::present_array",
        skip_serializing_if = "Option::is_none"
    )]
    prior_refs: Option<Vec<String>>,
}
#[derive(Clone, Serialize, Deserialize)]
struct Review {
    id: String,
    at: u64,
    actor: String,
    spec: ReviewSpec,
}
#[derive(Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Disposition {
    finding: String,
    decision: String,
    reason: String,
    evidence: Vec<String>,
    authority: String,
    criterion_compatible: bool,
}
#[derive(Clone, Serialize, Deserialize)]
struct Attempt {
    object: String,
    assignment: Option<String>,
    at: u64,
    error: String,
}
#[derive(Clone, Serialize, Deserialize)]
struct Event {
    operation: String,
    command: String,
    actor: String,
    at: u64,
    previous_revision: u64,
    revision: u64,
    input_hash: String,
}
#[derive(Clone, Serialize, Deserialize)]
struct OptInCapture {
    artifact: String,
    writer_receipt: String,
    revision: u64,
}

#[derive(Clone, Serialize, Deserialize)]
struct State {
    schema_version: u64,
    spec: TaskSpec,
    profile: Profile,
    profile_hash: String,
    created_at: u64,
    state: String,
    revision: u64,
    reason: String,
    artifacts: Vec<Artifact>,
    current_artifact: Option<String>,
    packets: Vec<Packet>,
    assignments: Vec<Assignment>,
    reviews: Vec<Review>,
    findings: Vec<Finding>,
    invalid_results: Vec<Attempt>,
    objects: BTreeMap<String, String>,
    events: Vec<Event>,
    completion: Option<Value>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    review_extensions: Vec<ReviewExtension>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    commit_acceptances: Vec<CommitAcceptance>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    current_commit_acceptance: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    opt_in_capture: Option<OptInCapture>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    writer_preflight_unavailable: Vec<UnavailableWriter>,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Lifecycle {
    reason: String,
}
#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Completion {
    artifact: String,
    criteria: BTreeMap<String, Vec<String>>,
    checks: BTreeMap<String, Vec<String>>,
    approvals: BTreeMap<String, Vec<String>>,
    reason: String,
}
fn nonempty(s: &str, label: &str) -> Result<()> {
    ensure!(!s.trim().is_empty(), "{label} must be nonempty");
    Ok(())
}
fn decode<T: serde::de::DeserializeOwned>(v: &Value) -> Result<T> {
    Ok(serde_json::from_value(v.clone())?)
}
fn register(s: &mut State, id: String, kind: &str) {
    s.objects.entry(id).or_insert_with(|| kind.into());
}
fn list_unique(v: &[String], label: &str) -> Result<()> {
    ensure!(
        v.iter().all(|x| !x.trim().is_empty())
            && v.iter().collect::<BTreeSet<_>>().len() == v.len(),
        "{label}: empty or duplicate value"
    );
    Ok(())
}
fn validate_task(t: &TaskSpec, p: &Profile) -> Result<()> {
    ensure!(t.schema_version == 1, "unsupported task schema");
    project_component(&t.project)?;
    component(&t.task)?;
    snapshot::repository(&t.repository)?;
    ensure!(
        !t.requirements.is_empty()
            && !t.authority_boundaries.is_empty()
            && !t.decision_authorities.is_empty(),
        "requirements, authority boundaries and decision authorities required"
    );
    let mut ids = BTreeSet::new();
    for r in &t.requirements {
        component(&r.id)?;
        ensure!(ids.insert(&r.id), "duplicate requirement");
        nonempty(&r.text, "requirement text")?;
        nonempty(&r.source, "requirement source")?;
        ensure!(
            ["requirement", "criterion", "safeguard"].contains(&r.kind.as_str()),
            "invalid requirement category"
        );
    }
    let writer = p.agent(&t.writer)?;
    if t.agy_create_with_scratch {
        ensure!(
            writer.transport == profile::AGY_WRITER
                && agy_writer::create_scope(&t.editable_scope)
                && t.required_checks.as_slice() == [agy_writer::SANDBOX_CHECK],
            "Agy creation requires one sandbox-safe path and exactly the sandbox-boundary check"
        );
        agy_writer::check_create_destination(&t.repository, &t.editable_scope[0])?;
    }
    ensure!(
        !profile::REVIEW_ONLY_TRANSPORTS.contains(&writer.transport.as_str()),
        "{} is available only for reviewers",
        writer.transport
    );
    if writer.transport == profile::GROK_WRITER {
        ensure!(
            !t.editable_scope.is_empty()
                && !t.required_checks.is_empty()
                && !t.reviewers.is_empty(),
            "Grok writer requires exact file scope, required checks and independent review"
        );
    }
    if writer.transport == profile::AGY_WRITER {
        ensure!(
            (t.editable_scope.len() == 1 || agy_writer::two_file_scope(&t.editable_scope))
                && t.required_checks
                    .iter()
                    .any(|name| name == agy_writer::SANDBOX_CHECK)
                && !t.reviewers.is_empty()
                && !t.review_required
                && t.writer_recipe.is_none(),
            "Agy writer requires one scoped file or two sandbox-safe scoped files, sandbox-boundary check and independent review"
        );
    }
    if let Some(recipe) = &t.writer_recipe {
        ensure!(!t.review_required, "opt-in route permits no writer recipe");
        if let Some(effort) = &recipe.effort {
            ensure!(
                profile::effort_name(effort)
                    && !["auto", "inherit", "interface-default"].contains(&effort.as_str()),
                "writer recipe effort must be a concrete level"
            );
        }
        let members = recipe.members(p)?;
        for (index, unavailable) in recipe.unavailable.iter().enumerate() {
            ensure!(
                members.get(index) == Some(&unavailable.agent),
                "unavailable writers must match the recipe prefix in order"
            );
            nonempty(&unavailable.reason, "writer unavailability reason")?;
        }
        ensure!(
            members.get(recipe.unavailable.len()) == Some(&t.writer),
            "registered writer must be the first candidate after the unavailable prefix"
        );
        // The same candidate rule as the Python helper: members after the
        // initial unavailable prefix, excluding fixed independent reviewers.
        // A reachable FreeHand writer receives the run effort as `--effort`.
        if let Some(effort) = &recipe.effort
            && freehand_writer_route(t, p, 0)?
        {
            ensure!(
                profile::FREEHAND_EFFORTS.contains(&effort.as_str()),
                "writer recipe effort must be one of {} when a freehand-cli writer can be selected",
                profile::FREEHAND_EFFORTS.join(", ")
            );
        }
    }
    list_unique(&t.editable_scope, "writer scope")?;
    for x in &t.editable_scope {
        relative(x)?;
    }
    list_unique(&t.reviewers, "reviewers")?;
    if t.review_required {
        ensure!(
            t.reviewers.len() == 1,
            "opt-in review requires exactly one configured reviewer"
        );
        ensure!(
            !t.editable_scope.is_empty(),
            "opt-in review requires editable scope"
        );
    }
    for n in &t.reviewers {
        let a = p.agent(n)?;
        ensure!(
            !matches!(
                a.transport.as_str(),
                "host" | profile::GROK_WRITER | profile::AGY_WRITER
            ) && n != &t.writer,
            "writer/host cannot be independent reviewer"
        );
    }
    if p.review.on_consequential_work == "single" {
        ensure!(
            !t.reviewers.is_empty(),
            "configured review requires reviewer"
        );
    }
    list_unique(&t.required_checks, "checks")?;
    list_unique(&t.required_approvals, "approvals")?;
    list_unique(&t.decision_authorities, "authorities")?;
    Ok(())
}
fn connection(root: &Path, create: bool) -> Result<Connection> {
    ensure!(root.is_absolute(), "record path must be absolute");
    no_links(root)?;
    outside_repository(root)?;
    ensure!(
        root.canonicalize()? == root,
        "record path must be canonical"
    );
    ensure!(root.is_dir(), "record directory unavailable");
    supported_storage(root)?;
    ensure!(
        fs::metadata(root)?.permissions().mode() & 0o077 == 0,
        "record directory must have private permissions (0700)"
    );
    // Resolve and check the project again on every open; no silently redirected records.
    let db = root.join("state.sqlite3");
    no_links(&db)?;
    ensure!(
        create || db.is_file(),
        "task database unavailable; no fallback"
    );
    let flags = rusqlite::OpenFlags::SQLITE_OPEN_READ_WRITE
        | if create {
            rusqlite::OpenFlags::SQLITE_OPEN_CREATE
        } else {
            rusqlite::OpenFlags::empty()
        };
    let c = Connection::open_with_flags(&db, flags)?;
    if !create {
        let version: i64 = c
            .query_row(
                "SELECT schema_version FROM state WHERE singleton=1",
                [],
                |r| r.get(0),
            )
            .context(
                "task missing or unsupported schema; preserve originals for explicit migration",
            )?;
        ensure!(
            matches!(version, 1..=4 | 6..=18),
            "unsupported schema; explicit migration required"
        );
    }
    fs::set_permissions(&db, fs::Permissions::from_mode(0o600))?;
    c.busy_timeout(Duration::from_secs(5))?;
    c.pragma_update(None, "foreign_keys", "ON")?;
    c.pragma_update(None, "journal_mode", "DELETE")?;
    c.pragma_update(None, "synchronous", "FULL")?;
    if create {
        c.execute_batch("CREATE TABLE IF NOT EXISTS state (singleton INTEGER PRIMARY KEY CHECK(singleton=1), schema_version INTEGER NOT NULL CHECK(schema_version IN (1,2,3,4,6,7,8,9,10,11,12,13,14,15,16,17,18)), revision INTEGER NOT NULL, body TEXT NOT NULL); CREATE TABLE IF NOT EXISTS operations (key TEXT PRIMARY KEY, fingerprint TEXT NOT NULL, response TEXT NOT NULL, revision INTEGER NOT NULL);")?;
    }
    Ok(c)
}
fn load(c: &Connection) -> Result<State> {
    let (version, revision, body): (i64, i64, String) = c
        .query_row(
            "SELECT schema_version, revision, body FROM state WHERE singleton=1",
            [],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
        )
        .context("task missing or unsupported schema; explicit migration required")?;
    ensure!(
        matches!(version, 1..=4 | 6..=18),
        "unsupported schema; explicit migration required"
    );
    let s: State = parse(body.as_bytes())?;
    ensure!(
        matches!(s.schema_version, 1..=4 | 6..=18) && s.schema_version == version as u64,
        "unsupported state schema"
    );
    ensure!(
        i64::try_from(s.revision)? == revision,
        "task revision differs from its committed state row"
    );
    Ok(s)
}
fn outside_repository(root: &Path) -> Result<()> {
    for p in root.ancestors() {
        ensure!(
            !p.join(".git").exists(),
            "records cannot be inside any Git repository/worktree"
        );
    }
    Ok(())
}
fn validate_root(root: &Path, s: &State) -> Result<()> {
    outside_repository(root)?;
    let actual = root.canonicalize()?;
    ensure!(actual == root, "record path must be canonical");
    ensure!(
        !overlap(&actual, &s.spec.repository),
        "record/repository overlap"
    );
    if let Ok(live) = s.spec.repository.canonicalize() {
        ensure!(
            !overlap(&actual, &live),
            "record/repository overlap through current source alias"
        );
    }
    ensure!(
        root.file_name().is_some_and(|x| x == "collaboration")
            && root
                .parent()
                .and_then(Path::file_name)
                .is_some_and(|x| x == s.spec.task.as_str())
            && root
                .parent()
                .and_then(Path::parent)
                .and_then(Path::file_name)
                .is_some_and(|x| x == s.spec.project.as_str()),
        "record layout mismatch"
    );
    Ok(())
}
fn live_source(s: &State) -> Value {
    match s.spec.repository.canonicalize() {
        Ok(p) => json!({"status":"available","path":p,"live_identity_verified":false}),
        Err(e) => {
            json!({"status":"unavailable","reason":e.to_string(),"frozen_records":"retained; completion and capture require the live source"})
        }
    }
}
fn latest_review_packet(s: &State) -> Option<&Packet> {
    s.packets.iter().rev().find(|p| p.spec.purpose == "review")
}
fn refs(s: &State, v: &[String]) -> Result<()> {
    ensure!(!v.is_empty(), "evidence references required");
    for id in v {
        ensure!(s.objects.contains_key(id), "unknown evidence object");
    }
    Ok(())
}
fn terminal(a: &Assignment) -> bool {
    terminal_state(&a.state)
}

fn terminal_state(state: &str) -> bool {
    matches!(
        state,
        "completed" | "interrupted" | "blocked" | "superseded"
    )
}

fn writer_in_flight(role: &str, state: &str) -> bool {
    role == "writer" && !terminal_state(state)
}

/// One writer may hold launch intent or later at a time. A new launch intent,
/// or a continuation prepared for an interrupted writer, requires every other
/// writer to be terminal; a prepared replacement counts as in flight. A
/// reconciled observation that returns a terminal writer to flight is refused
/// only while another writer is launching, running or unknown, so the original
/// writer may resume beside a replacement that is only prepared. That
/// replacement then cannot launch until the original stops. Live observations
/// and retained replay share this check; reconciliation to a terminal state is
/// never blocked.
fn check_single_writer<'a>(
    role: &str,
    from: &str,
    to: &str,
    mut others: impl Iterator<Item = (&'a str, &'a str)>,
    conflict: &str,
) -> Result<()> {
    if role != "writer" {
        return Ok(());
    }
    let new_slot = to == "launching" || to == "prepared";
    let returns_to_flight = terminal_state(from) && !terminal_state(to);
    if new_slot || returns_to_flight {
        ensure!(
            !others.any(|(other_role, other_state)| {
                let blocks = if new_slot {
                    !terminal_state(other_state)
                } else {
                    matches!(other_state, "launching" | "running" | "unknown")
                };
                other_role == "writer" && blocks
            }),
            "{conflict}"
        );
    }
    Ok(())
}
fn round_complete(s: &State, p: &Packet) -> bool {
    s.spec.reviewers.iter().all(|n| {
        s.reviews.iter().any(|r| {
            r.spec.packet == p.id
                && s.assignments
                    .iter()
                    .any(|a| a.spec.id == r.spec.assignment && a.spec.agent == *n)
        })
    })
}
fn completed_opt_in_writer(s: &State) -> Result<(&Assignment, &Observation)> {
    let mut writers = s.assignments.iter().filter(|a| a.spec.role == "writer");
    let writer = writers
        .next()
        .context("opt-in review requires a recorded writer")?;
    ensure!(
        writers.next().is_none() && writer.state == "completed",
        "opt-in review requires one completed writer"
    );
    let observation = writer
        .observations
        .last()
        .context("missing writer observation")?;
    Ok((writer, observation))
}

fn single_review_binding(s: &State, p: &PacketSpec) -> Result<Value> {
    let (writer, observation) = completed_opt_in_writer(s)?;
    let invocation = observation
        .receipt
        .invocation
        .as_deref()
        .context("missing writer invocation")?;
    let capture = s
        .opt_in_capture
        .as_ref()
        .context("opt-in review requires a capture after writer completion")?;
    ensure!(
        capture.artifact == p.artifact && capture.writer_receipt == observation.raw,
        "opt-in review requires the final artifact captured for this writer receipt"
    );
    Ok(json!({
        "writer_assignment": writer.spec.id,
        "writer_invocation": invocation,
        "writer_receipt": observation.raw,
        "capture_revision": capture.revision,
        "artifact": p.artifact
    }))
}

fn blockers(s: &State) -> Vec<String> {
    let mut b = Vec::new();
    let current = s.current_artifact.as_deref().unwrap_or("");
    if current.is_empty() {
        b.push("no frozen artifact".into());
    }
    if !s.spec.reviewers.is_empty() {
        match latest_review_packet(s) {
            Some(p) if p.spec.artifact == current && round_complete(s, p) => {
                if s.spec.review_required && single_review_binding(s, &p.spec).is_err() {
                    b.push("opt-in review is missing its completed writer binding".into());
                }
                for r in s.reviews.iter().filter(|r| r.spec.packet == p.id) {
                    if r.spec.verdict != "pass" {
                        b.push(format!("review {} did not approve current artifact", r.id));
                    }
                }
            }
            _ => b.push("required reviewers have not completed same current identity".into()),
        }
    }
    for a in &s.assignments {
        if !terminal(a) {
            b.push(format!(
                "assignment {} invocation {} requires reconciliation",
                a.spec.id, a.state
            ));
        } else if a.state == "blocked" || a.state == "interrupted" {
            b.push(format!(
                "assignment {} blocked; authorized continuation/result required",
                a.spec.id
            ));
        }
    }
    for f in &s.findings {
        if f.spec.material
            && f.disposition
                .as_ref()
                .is_none_or(|d| d.decision == "unresolved" || !d.criterion_compatible)
        {
            b.push(format!(
                "material finding {} unresolved/incompatible",
                finding_identity::label(s, f)
            ));
        }
        if f.spec.material
            && f.disposition
                .as_ref()
                .is_some_and(|d| d.decision == "addressed")
            && f.artifact == current
        {
            b.push(format!(
                "finding {} needs repaired artifact and follow-up review",
                finding_identity::label(s, f)
            ));
        }
    }
    if s.state == "blocked" || s.state == "cancelled" {
        b.push(format!("task is {}", s.state));
    }
    b
}
fn effective_review_limit(s: &State) -> u64 {
    if s.spec.review_required {
        return 0;
    }
    s.review_extensions
        .last()
        .map_or(s.profile.review.max_followup_rounds, |e| e.spec.new_limit)
}
fn extend_review(s: &mut State, input: &Value, actor: &str) -> Result<Value> {
    ensure!(
        !s.spec.review_required,
        "opt-in review permits one review round"
    );
    let extension: ReviewExtensionSpec = decode(input)?;
    ensure!(
        s.spec.decision_authorities.contains(&extension.authority) && actor == extension.authority,
        "declared decision authority/actor required; not authentication"
    );
    refs(s, &extension.decision_evidence)?;
    nonempty(&extension.reason, "review extension reason")?;
    let previous = effective_review_limit(s);
    ensure!(
        extension.previous_limit == previous,
        "stale previous review limit"
    );
    ensure!(
        previous.checked_add(1) == Some(extension.new_limit),
        "new review limit must be exactly previous + 1"
    );
    let packet = latest_review_packet(s).context("latest reviewed packet required")?;
    ensure!(
        extension.packet == packet.id,
        "stale latest reviewed packet"
    );
    ensure!(
        packet.spec.round == previous,
        "latest reviewed round must be at effective cap"
    );
    ensure!(
        round_complete(s, packet),
        "finish every required reviewer before extending review"
    );
    ensure!(
        s.assignments.iter().all(terminal),
        "nonterminal invocation blocks review extension"
    );
    s.review_extensions.push(ReviewExtension {
        spec: extension,
        at: now(),
        actor: actor.into(),
    });
    s.schema_version = s.schema_version.max(3);
    Ok(
        json!({"baseline_review_limit":s.profile.review.max_followup_rounds,
        "effective_review_limit":effective_review_limit(s), "amendment":s.review_extensions.last(),
        "authority_limit":"host declaration only; no review pass, implementation, release, waiver or policy approval"}),
    )
}
fn current_source(s: &State, artifact: &Artifact) -> Result<()> {
    if let Some(id) = &s.current_commit_acceptance {
        let binding = s
            .commit_acceptances
            .iter()
            .find(|b| &b.id == id)
            .context("missing commit acceptance binding")?;
        ensure!(
            binding.spec.artifact == artifact.id,
            "commit acceptance artifact mismatch"
        );
        let current =
            snapshot::accept_commit(&s.spec.repository, &artifact.manifest, &binding.spec.commit)?;
        ensure!(
            current == binding.manifest,
            "bound post-commit source identity changed"
        );
        Ok(())
    } else {
        snapshot::unchanged(&s.spec.repository, &artifact.manifest)
    }
}
fn check_bound_source(s: &State) -> Result<()> {
    if s.current_commit_acceptance.is_some() {
        let artifact = s
            .artifacts
            .iter()
            .find(|a| s.current_artifact.as_deref() == Some(&a.id))
            .context("missing bound artifact")?;
        current_source(s, artifact)?;
    }
    Ok(())
}
fn accept_commit(s: &mut State, root: &Path, input: &Value, actor: &str) -> Result<Value> {
    let spec: CommitAcceptanceSpec = decode(input)?;
    ensure!(
        ["active", "blocked"].contains(&s.state.as_str()),
        "only active/blocked task can accept commit"
    );
    ensure!(
        s.current_commit_acceptance.is_none(),
        "current artifact already has a commit acceptance"
    );
    ensure!(
        s.spec.decision_authorities.contains(&spec.authority) && actor == spec.authority,
        "declared decision authority/actor required; not authentication"
    );
    nonempty(&spec.reason, "commit acceptance reason")?;
    refs(s, &spec.decision_evidence)?;
    ensure!(
        s.current_artifact.as_deref() == Some(&spec.artifact),
        "commit acceptance artifact mismatch"
    );
    let gates: Vec<_> = blockers(s)
        .into_iter()
        .filter(|b| b != "task is blocked")
        .collect();
    ensure!(
        gates.is_empty(),
        "commit acceptance blocked: {}",
        gates.join("; ")
    );
    let artifact = s
        .artifacts
        .iter()
        .find(|a| a.id == spec.artifact)
        .context("missing frozen artifact")?;
    let manifest = snapshot::accept_commit(&s.spec.repository, &artifact.manifest, &spec.commit)?;
    // Retain the only new source object referenced by the post-commit manifest:
    // all selected content and index/base objects already belong to the artifact.
    let status = put(root, b"")?;
    ensure!(status == manifest.status, "accepted status must be clean");
    register(s, status, "task/accepted-clean-status");
    let at = now();
    let id = put(
        root,
        &encoded(&json!({"spec":spec,"at":at,"actor":actor,"manifest":manifest}))?,
    )?;
    register(s, id.clone(), "task/commit-acceptance");
    s.commit_acceptances.push(CommitAcceptance {
        id: id.clone(),
        spec,
        at,
        actor: actor.into(),
        manifest,
    });
    s.current_commit_acceptance = Some(id.clone());
    s.schema_version = s.schema_version.max(4);
    Ok(
        json!({"commit_acceptance":id,"binding":s.commit_acceptances.last(),
        "validation":"coordinated repeated source verification; declared authority only; no automatic activation or completion"}),
    )
}
fn next_permitted_operations(state: &str, review_required: bool) -> Vec<&'static str> {
    if matches!(state, "completed" | "cancelled") {
        return vec!["task show", "task export", "task check", "task reconcile"];
    }
    let mut operations = vec![
        "task show",
        "task check",
        "task reconcile",
        "artifact freeze",
        "packet preview",
        "packet seal",
        "assignment prepare",
        "assignment handoff",
        "assignment observe",
        "writer complete-freehand",
        "review import",
        "review import-chunked",
        "review import-freehand",
        "finding resolve",
        "task extend-review",
        "task accept-commit",
        "task block",
        "task activate",
        "task cancel",
        "task complete",
    ];
    if review_required {
        operations
            .retain(|operation| !matches!(*operation, "assignment handoff" | "task extend-review"));
    }
    operations
}

fn summary(s: &State, record_sha256: Option<&str>) -> Value {
    let mut operations = next_permitted_operations(&s.state, s.spec.review_required);
    if s.spec.writer_recipe.is_some() && before_writer_launch(s) {
        operations.push("task advance-writer");
    }
    let mut result = json!({"schema_version":1,"task":s.spec.task,"revision":s.revision,"state":s.state,"blockers":blockers(s),
        "next_permitted_operations":operations,
        "baseline_review_limit":s.profile.review.max_followup_rounds,"effective_review_limit":effective_review_limit(s),
        "review_extensions":s.review_extensions,"record":s,"live_source":live_source(s),
        "finding_keys":finding_identity::listing(s)});
    if let Some(digest) = record_sha256 {
        result["record"]["record_sha256"] = json!(digest);
    }
    result
}

fn packet_validate(s: &State, p: &PacketSpec) -> Result<()> {
    ensure!(
        s.current_artifact.as_deref() == Some(&p.artifact),
        "packet artifact is stale"
    );
    nonempty(&p.instructions, "instructions")?;
    nonempty(&p.access_policy, "access policy")?;
    ensure!(
        p.round <= effective_review_limit(s),
        "follow-up round cap reached"
    );
    ensure!(
        p.coverage.len() == s.spec.requirements.len(),
        "coverage must map every requirement/safeguard/criterion"
    );
    for r in &s.spec.requirements {
        refs(
            s,
            p.coverage
                .get(&r.id)
                .ok_or_else(|| anyhow::anyhow!("missing requirement coverage"))?,
        )?;
    }
    for e in &p.evidence {
        evidence(s, e)?;
    }
    ensure!(
        ["writer_context", "review"].contains(&p.purpose.as_str()),
        "unknown packet purpose"
    );
    let previous = latest_review_packet(s);
    if p.purpose == "writer_context" {
        if s.spec.review_required {
            ensure!(s.assignments.is_empty(), "opt-in route permits one writer");
        }
        match previous {
            None => ensure!(
                p.round == 0,
                "initial writer context precedes review round zero"
            ),
            Some(prev) => {
                ensure!(
                    round_complete(s, prev),
                    "finish every required reviewer before preparing repair writing"
                );
                ensure!(
                    p.round == prev.spec.round + 1,
                    "writer context must target next review round"
                );
            }
        }
    } else if p.round == 0 {
        if s.spec.review_required {
            single_review_binding(s, p)?;
        }
        ensure!(
            p.neutral_initial,
            "initial packet requires neutral-input declaration"
        );
        ensure!(
            previous.is_none(),
            "initial packet already sealed; immutable identity cannot be replaced"
        );
    } else {
        let prev = previous.context("initial review packet required")?;
        ensure!(p.round == prev.spec.round + 1, "rounds must be sequential");
        ensure!(
            round_complete(s, prev),
            "finish every required reviewer on same prior identity before repair/follow-up"
        );
        ensure!(
            prev.spec.artifact != p.artifact,
            "follow-up must name changed artifact"
        );
    }
    ensure!(
        s.assignments.iter().all(terminal),
        "active/unknown/prepared invocations block new packet"
    );
    Ok(())
}

fn packet_body(s: &State, packet: &PacketSpec) -> Result<Value> {
    let mut body = json!({
        "schema_version": 1,
        "requirements": s.spec.requirements,
        "authority_boundaries": s.spec.authority_boundaries,
        "packet": packet
    });
    if s.spec.review_required && packet.purpose == "review" {
        body["writer_binding"] = single_review_binding(s, packet)?;
    }
    Ok(body)
}
/// Shape of one evidence entry, read from the entry alone: a known category
/// and a nonempty description. Whether its object is frozen depends on the
/// record at one revision and is checked by `evidence`, or for a review by
/// `Citable`. Retained replay of a chunked import applies it to every
/// verification entry of the original, ordinary entries and position
/// witnesses alike, in every record format.
fn check_evidence_shape(e: &Evidence) -> Result<()> {
    ensure!(
        [
            "source_claim",
            "verified_observation",
            "interpretation",
            "reviewer_opinion",
            "unknown",
            "unavailable"
        ]
        .contains(&e.category.as_str()),
        "unknown evidence category"
    );
    nonempty(&e.description, "evidence description")
}
fn evidence(s: &State, e: &Evidence) -> Result<()> {
    check_evidence_shape(e)?;
    ensure!(
        s.objects.contains_key(&e.object),
        "evidence object not frozen"
    );
    Ok(())
}

/// The objects that one review may cite as verification evidence at its
/// revision. Live review validation and typed retained replay share this rule.
///
/// A record before format 9 keeps the cached registry rule, which its retained
/// replay does not re-derive, so its reviews keep their recorded semantics.
/// Replay of a rejection in such a record therefore treats a cited object that
/// the final registry holds but provenance did not register by that revision
/// as unresolved, not as absent, and preserves that rejection unconfirmed;
/// `task check` lists it in `unconfirmed_legacy_rejections`. An object that
/// an earlier accepted or incomplete import of any variant in that record
/// cited is known instead, when that import's exact original parses as the
/// current specification, passes `check_review_structure`, including
/// `check_evidence_shape` for every entry, and repeats no finding identity of
/// an earlier accepted review (`check_new_findings`); replay refuses a
/// successful current-specification original that repeats one. Live
/// validation applied this rule to that original before either disposition
/// (chunked prevalidation before the import registered anything, plain and
/// FreeHand validation after it registered only its own original and
/// transport objects), and registrations only insert. That membership is kept
/// apart from the provable set and never widens it. Independently of that
/// structure, every verification object of an accepted or incomplete chunked
/// original in such a record, as chunked replay parsed and verified the
/// entries, must still be in the final registry; that check teaches nothing.
/// A format 9 review, live or replayed, may cite only what committed
/// provenance registered by its revision, as typed replay derives it, and the
/// objects its own import registered before live validation ran. The final
/// registry is never read for it: that registry may also hold an object that
/// no committed result links, such as the transport evidence of a historical
/// incomplete chunked import, which replay cannot prove registered.
#[derive(Clone, Copy)]
pub(crate) enum Citable<'a> {
    /// The cached registry of a record before format 9.
    Cached(&'a BTreeMap<String, String>),
    /// Registrations derived from committed provenance by this revision, and
    /// what the pending import registered before validation.
    Provable {
        prior: &'a BTreeSet<String>,
        pending: &'a [&'a str],
    },
}

impl<'a> Citable<'a> {
    /// The rule for one review: proved registrations with this import's
    /// `pending` objects when required, otherwise the cached registry.
    pub(crate) fn at(
        prior: Option<&'a BTreeSet<String>>,
        cached: &'a BTreeMap<String, String>,
        pending: &'a [&'a str],
    ) -> Self {
        match prior {
            Some(prior) => Self::Provable { prior, pending },
            None => Self::Cached(cached),
        }
    }

    /// Every verification object of `r` is citable.
    pub(crate) fn check(self, r: &ReviewSpec) -> Result<()> {
        for e in &r.verification {
            let known = match self {
                Self::Cached(objects) => objects.contains_key(&e.object),
                Self::Provable { prior, pending } => {
                    prior.contains(&e.object) || pending.contains(&e.object.as_str())
                }
            };
            ensure!(known, "evidence object not frozen");
        }
        Ok(())
    }
}
fn validate_observation_transition(
    state: &str,
    launched: bool,
    previous_invocation: Option<&str>,
    r: &Receipt,
) -> Result<()> {
    ensure!(r.schema_version == 1, "unsupported receipt schema");
    nonempty(&r.reason, "receipt reason")?;
    nonempty(&r.boundary_observations, "boundary observations")?;
    ensure!(
        [
            "launching",
            "running",
            "completed",
            "interrupted",
            "blocked",
            "unknown"
        ]
        .contains(&r.state.as_str()),
        "invalid invocation state"
    );
    ensure!(
        state != "superseded",
        "superseded invocation cannot resume or produce a second result slot"
    );
    if r.state == "launching" {
        if r.agy_resume.is_some() {
            ensure!(
                launched
                    && state == "interrupted"
                    && r.reconciled
                    && r.absence_established
                    && r.invocation.is_none(),
                "Agy continuation requires a reconciled interrupted assignment and a new launch intent"
            );
            return Ok(());
        }
        ensure!(
            state == "prepared" && !launched,
            "no retry/duplicate launch: reconcile existing intent; no automatic redispatch"
        );
        ensure!(
            r.invocation.is_none(),
            "persist launch intent before attaching host invocation"
        );
    } else {
        ensure!(launched, "launch intent must be durably recorded first");
        if matches!(state, "unknown" | "blocked" | "interrupted") {
            ensure!(
                r.reconciled,
                "uncertain/interrupted invocation requires explicit host reconciliation"
            );
        }
        if matches!(r.state.as_str(), "running" | "completed") {
            ensure!(
                r.invocation.as_ref().is_some_and(|x| !x.trim().is_empty()),
                "session/invocation identity required; PID alone insufficient"
            );
        }
        if let Some(previous) = previous_invocation {
            ensure!(
                r.invocation.as_deref() == Some(previous) || r.absence_established && r.reconciled,
                "invocation identity mismatch without reconciled absence"
            );
        }
        if terminal_state(state) {
            ensure!(
                r.reconciled,
                "terminal observation cannot be replaced without reconciliation"
            );
        }
    }
    Ok(())
}

/// Advisory deadline of a first launch intent from the creation role bounds.
/// Live observation and replay of a committed launch share this derivation.
fn launch_deadline(profile: &Profile, role: &str, start: u64) -> Result<u64> {
    let minutes = if role == "writer" {
        profile.bounds.writer_minutes
    } else {
        profile.bounds.reviewer_minutes
    };
    start
        .checked_add(minutes.checked_mul(60).context("deadline overflow")?)
        .context("deadline overflow")
}

/// The original of a quota handoff: a launched writer or reviewer requested
/// through Claude CLI whose latest receipt is a reconciled interruption with
/// established absence, naming the handoff's previous invocation. Live handoff
/// and both replay paths apply this one rule.
fn check_interrupted_original(
    role: &str,
    launched: bool,
    state: &str,
    requested_transport: &str,
    latest: Option<&Receipt>,
    previous_invocation: &str,
) -> Result<()> {
    ensure!(
        ["writer", "reviewer"].contains(&role),
        "handoff original has an unknown assignment role"
    );
    ensure!(
        state == "interrupted" && launched,
        "only an interrupted incomplete assignment can be handed off"
    );
    ensure!(
        requested_transport == "claude-cli",
        "quota handoff requires a Claude collaborator; unavailable Codex lead checkpoints and stops"
    );
    let last = latest.context("host reconciliation required")?;
    ensure!(
        last.state == "interrupted" && last.reconciled && last.absence_established,
        "latest interruption must explicitly reconcile original invocation absence; unknown liveness fails closed"
    );
    ensure!(
        last.invocation.as_deref() == Some(previous_invocation),
        "original invocation identity mismatch"
    );
    Ok(())
}

/// Record one receipt. A launch intent returns its authoritative launch time
/// and deadline, which the committed response keeps for replay.
fn observe(s: &mut State, r: Receipt, raw: String) -> Result<Option<Value>> {
    let assignment_index = s
        .assignments
        .iter()
        .position(|a| a.spec.id == r.assignment)
        .ok_or_else(|| anyhow::anyhow!("unknown assignment"))?;
    let assignment = &s.assignments[assignment_index];
    ensure!(
        !r.agy_chunks
            || r.state == "launching"
                && assignment.spec.role == "reviewer"
                && assignment.requested.transport == profile::AGY_TRANSPORT,
        "automatic chunking must be recorded at launch for an Antigravity reviewer"
    );
    if s.assignments[assignment_index].spec.role == "writer"
        && matches!(r.state.as_str(), "running" | "completed")
        && let Some(effort) = s
            .spec
            .writer_recipe
            .as_ref()
            .and_then(|recipe| recipe.effort.as_ref())
    {
        ensure!(
            r.interface_effort.as_ref() == Some(effort),
            "writer recipe observation must record the accepted run effort"
        );
    }
    if s.spec.review_required {
        let assignment = &s.assignments[assignment_index];
        ensure!(
            assignment.state != "completed",
            "opt-in route cannot replace a completed invocation"
        );
        if let Some(invocation) = &r.invocation {
            let mut previous_invocations = assignment
                .observations
                .iter()
                .rev()
                .filter_map(|observation| observation.receipt.invocation.as_ref());
            let grok_retry = assignment.spec.role == "reviewer"
                && assignment.requested.transport == profile::GROK_TRANSPORT
                && assignment.state == "interrupted"
                && matches!(r.state.as_str(), "running" | "completed")
                && r.reconciled
                && r.absence_established;
            let same_or_fresh = previous_invocations.next().is_none_or(|previous| {
                previous == invocation
                    || grok_retry && !previous_invocations.any(|older| older == invocation)
            });
            let used_by_another_assignment =
                s.assignments.iter().enumerate().any(|(index, other)| {
                    index != assignment_index
                        && other.observations.iter().any(|observation| {
                            observation.receipt.invocation.as_ref() == Some(invocation)
                        })
                });
            ensure!(
                same_or_fresh && !used_by_another_assignment,
                "opt-in route requires stable, distinct writer and reviewer invocations"
            );
        }
    }
    // Preparation is historical: reconciliation may have reattached another
    // writer since then. Recheck immediately before persisting a new intent or
    // returning a terminal writer to flight, inside the caller's serialized
    // mutation transaction. Other observations of an existing worker remain
    // recordable even when they reveal conflicting work.
    check_single_writer(
        &assignment.spec.role,
        &assignment.state,
        &r.state,
        s.assignments
            .iter()
            .enumerate()
            .filter(|(index, _)| *index != assignment_index)
            .map(|(_, other)| (other.spec.role.as_str(), other.state.as_str())),
        "writer launch blocked: another writer is prepared/active/unknown; reconcile existing writers before new launch intent",
    )?;
    if let Some(invocation) = &r.invocation {
        // A continuation's invocation is distinct from every other assignment,
        // whichever side records it first. Repeated observations within the
        // same assignment are allowed; ordinary-only records keep their rules.
        ensure!(
            !s.assignments
                .iter()
                .enumerate()
                .any(|(i, other)| i != assignment_index
                    && (s.assignments[assignment_index].continuation.is_some()
                        || other.continuation.is_some())
                    && other
                        .observations
                        .iter()
                        .any(|o| o.receipt.invocation.as_ref() == Some(invocation))),
            "continuation requires a fresh session, distinct from writer and previous invocations"
        );
    }
    validate_observation_transition(
        &assignment.state,
        assignment.launch_at.is_some(),
        assignment
            .observations
            .iter()
            .rev()
            .find_map(|o| o.receipt.invocation.as_deref()),
        &r,
    )?;
    freehand_review::verify_writer_session(s, assignment, &r)?;
    let a = &mut s.assignments[assignment_index];
    ensure!(
        !s.reviews.iter().any(|v| v.spec.assignment == a.spec.id),
        "valid result already imported; no redispatch/rewrite"
    );
    let at = now();
    agy_writer::check_recovery_time(a, &a.observations, &r, at)?;
    grok_writer::check_retry_time(a, &r, at)?;
    let mut launch = None;
    if r.agy_resume.is_some() {
        launch = Some(json!({"resumed_at": at, "deadline": a.deadline}));
    } else if r.state == "launching" {
        ensure!(
            s.profile.bounds.enforcement != "required",
            "record-only CLI cannot validate a deadline supervisor; required timing blocks launch"
        );
        ensure!(
            s.profile.effort_check != "runtime-attestation",
            "record-only CLI cannot validate independent runtime effort attestation"
        );
        let start = at;
        a.launch_at = Some(start);
        if a.continuation.is_none() {
            a.deadline = Some(launch_deadline(&s.profile, &a.spec.role, start)?);
        }
        // A replacement keeps the deadline inherited from its committed
        // handoff; an original's deadline derives from the role bounds.
        launch = Some(json!({"launch_at": start, "deadline": a.deadline}));
    }
    a.state = r.state.clone();
    a.observations.push(Observation {
        at,
        receipt: r,
        raw,
        freehand_evidence: None,
    });
    Ok(launch)
}
/// Facts that decide whether a review may be recorded for its assignment at
/// one revision. Live review validation fills them from the cached record and
/// both retained replay branches fill them from committed history, so one rule
/// decides an accepted review and a blocked, incomplete one in every import
/// variant: a completed reviewer on the sealed packet the review names, that
/// packet's artifact still current, and no review already accepted for the
/// assignment.
struct ReviewEligibility<'a> {
    role: &'a str,
    state: &'a str,
    assignment_packet: &'a str,
    review_packet: &'a str,
    review_artifact: &'a str,
    /// Artifact of the sealed packet the review names, if that packet is sealed.
    sealed_artifact: Option<&'a str>,
    current_artifact: Option<&'a str>,
    /// Whether a review of this assignment was already accepted.
    accepted: bool,
}

impl ReviewEligibility<'_> {
    fn check(&self) -> Result<()> {
        ensure!(
            self.role == "reviewer" && self.state == "completed",
            "completed reviewer invocation required; exit success alone is insufficient"
        );
        ensure!(
            self.assignment_packet == self.review_packet,
            "review packet mismatch"
        );
        let sealed = self.sealed_artifact.context("unknown packet")?;
        ensure!(
            sealed == self.review_artifact && self.current_artifact == Some(self.review_artifact),
            "stale/mismatched artifact review refused"
        );
        ensure!(!self.accepted, "assignment already has valid review");
        Ok(())
    }
}

/// A passing review carries no material finding; a changes-required or
/// blocked review may. Live review validation, retained accepted reviews and
/// the cached review specifications share this check.
fn check_verdict_findings(verdict: &str, material_findings: bool) -> Result<()> {
    ensure!(
        verdict != "pass" || !material_findings,
        "pass conflicts with material findings"
    );
    Ok(())
}

/// One assignment as a review import reads it at a single revision. Live
/// import fills it from the cached assignment; both retained replay branches
/// fill it from the preparations, handoffs and receipts committed by that
/// revision. The transport, identity and session rules that read it therefore
/// have one implementation for a live import and its retained disposition.
struct ReviewTarget<'a> {
    id: &'a str,
    role: &'a str,
    state: &'a str,
    packet: &'a str,
    output_destination: &'a str,
    requested: &'a profile::Agent,
    /// Whether a handoff prepared this assignment as a continuation.
    continuation: bool,
    /// The latest retained receipt of this assignment.
    latest: Option<&'a Receipt>,
    /// Whether a retained receipt selected Antigravity chunking at launch.
    agy_chunks: bool,
}

impl<'a> ReviewTarget<'a> {
    fn cached(assignment: &'a Assignment) -> Self {
        Self {
            id: &assignment.spec.id,
            role: &assignment.spec.role,
            state: &assignment.state,
            packet: &assignment.spec.packet,
            output_destination: &assignment.spec.output_destination,
            requested: &assignment.requested,
            continuation: assignment.continuation.is_some(),
            latest: assignment.observations.last().map(|o| &o.receipt),
            agy_chunks: agy_review::selected_at_launch(assignment),
        }
    }

    fn freehand(&self) -> bool {
        self.requested.transport == profile::FREEHAND_TRANSPORT
    }

    /// Whether this assignment requires `review import-chunked`, given the
    /// access policy of its sealed packet. Replay derives the fact that live
    /// import takes from `agy_review::required`; a unit test keeps the two in
    /// agreement.
    fn chunked(&self, access_policy: &str) -> bool {
        self.requested.transport == profile::AGY_TRANSPORT
            && (access_policy == agy_review::POLICY || self.agy_chunks)
    }

    /// Invocation of the latest receipt, which names a completed reviewer's
    /// session.
    fn latest_invocation(&self) -> Option<&'a str> {
        self.latest
            .and_then(|receipt| receipt.invocation.as_deref())
    }
}

/// The import command a reviewer's transport and packet require. A chunked
/// Antigravity reviewer imports only through `review import-chunked` and a
/// FreeHand reviewer only through `review import-freehand`, and neither
/// command accepts any other reviewer. An ordinary Antigravity review, with
/// neither the chunk policy nor a chunked launch, keeps the plain import.
/// Live import applies this before anything is retained, so both retained
/// replay branches apply it to every committed disposition.
fn check_import_command(command: &str, chunked: bool, freehand: bool) -> Result<()> {
    match command {
        "review import-chunked" => ensure!(
            chunked,
            "chunked import requires an experimental Antigravity packet"
        ),
        "review import-freehand" => ensure!(
            freehand,
            "review import-freehand requires a FreeHand reviewer assignment"
        ),
        _ => {
            ensure!(
                !chunked,
                "Antigravity chunked review requires review import-chunked with complete transport evidence"
            );
            ensure!(
                !freehand,
                "FreeHand review requires review import-freehand with the exact terminal stream"
            );
        }
    }
    Ok(())
}

/// A continuation review names the completed invocation of its replacement as
/// its fresh session. Live review validation and both retained replay branches
/// share this rule for accepted and incomplete reviews. Reviews of ordinary
/// assignments keep whatever session observation they recorded.
fn check_continuation_session(
    continuation: bool,
    completed_invocation: Option<&str>,
    fresh_session: Option<&str>,
) -> Result<()> {
    ensure!(
        !continuation || (fresh_session.is_some() && completed_invocation == fresh_session),
        "continuation review fresh_session must name the completed invocation"
    );
    Ok(())
}

fn review_validate(
    s: &State,
    r: &ReviewSpec,
    citable: Citable<'_>,
    verified: &freehand_review::Verified,
) -> Result<()> {
    ensure!(
        matches!(r.schema_version, 1 | finding_identity::REVIEW_SCHEMA),
        "unsupported review schema"
    );
    let a = s
        .assignments
        .iter()
        .find(|a| a.spec.id == r.assignment)
        .ok_or_else(|| anyhow::anyhow!("unknown assignment"))?;
    ReviewEligibility {
        role: &a.spec.role,
        state: &a.state,
        assignment_packet: &a.spec.packet,
        review_packet: &r.packet,
        review_artifact: &r.artifact,
        sealed_artifact: s
            .packets
            .iter()
            .find(|p| p.id == r.packet)
            .map(|p| p.spec.artifact.as_str()),
        current_artifact: s.current_artifact.as_deref(),
        accepted: s.reviews.iter().any(|v| v.spec.assignment == r.assignment),
    }
    .check()?;
    // The structure the review alone decides, shared with retained replay of
    // current-format accepted and incomplete dispositions.
    check_review_structure(r)?;
    check_continuation_session(
        a.continuation.is_some(),
        ReviewTarget::cached(a).latest_invocation(),
        Some(r.fresh_session.as_str()),
    )?;
    // What the record at this revision decides: every verification object is
    // citable, no finding identity repeats an earlier review's and every
    // prior reference names a recorded finding. Retained replay applies these
    // rules from committed provenance at the import revision, to typed
    // accepted and incomplete reviews and to every rejection it must
    // confirm. The evidence shape was checked above. The recorded findings
    // are the ones that replay derived from the accepted originals, which
    // the cached findings were verified to equal before this mutation.
    citable.check(r)?;
    verified.new_findings(r)
}

/// The finding identity rule that reads the record: `local` reports a bare
/// finding ID and `recorded` a qualified key that an earlier accepted review
/// added to the record. An incomplete or rejected review adds none. A legacy
/// review (`schema_version` 1) repeats no recorded bare ID. A review under
/// finding identity names only recorded keys in `prior_refs` and derives new
/// keys from its own assignment; see `finding_identity::check_recorded`. Live
/// review validation applies this before either disposition, and retained
/// replay shares it for typed reviews, for every rejection it must confirm,
/// and for a current-specification original in a record before format 9
/// before that import can prove a citation.
fn check_new_findings(
    r: &ReviewSpec,
    local: impl Fn(&str) -> bool,
    recorded: impl Fn(&str) -> bool,
) -> Result<()> {
    finding_identity::check_recorded(r, local, recorded)
}

fn check_finding_ids(r: &ReviewSpec) -> Result<()> {
    let mut ids = BTreeSet::new();
    for finding in &r.findings {
        component(&finding.id).context(
            "invalid finding ID: use 1-40 ASCII characters, starting with a letter or digit; \
             then use letters, digits, '_' or '-' (example: finding-1)",
        )?;
        ensure!(ids.insert(&finding.id), "duplicate finding identity");
    }
    Ok(())
}

/// Structure of a current-format review that the review alone decides: a
/// supported schema and verdict, nonempty limit, session, context and tool
/// observations, at least one well-formed verification entry (which may be
/// explicitly unknown), well-formed findings with distinct identities, the
/// identity structure of its contract (`finding_identity::check_structure`:
/// no `prior_refs` in a legacy review; otherwise canonical, distinct prior
/// references to other assignments and reviewer-local finding IDs), and no
/// material finding under a passing verdict. Live review validation applies it
/// before a review is accepted or recorded as incomplete, and retained replay
/// applies it to both dispositions of every record whose originals parse as
/// the current specification. It reads no record state, so it gives the same
/// answer at every revision.
fn check_review_structure(r: &ReviewSpec) -> Result<()> {
    finding_identity::check_structure(r)?;
    ensure!(
        ["pass", "changes_required", "blocked"].contains(&r.verdict.as_str()),
        "invalid review verdict"
    );
    nonempty(&r.limits, "verification limits")?;
    nonempty(&r.fresh_session, "fresh-session observation")?;
    nonempty(&r.automatic_context, "automatic context observation")?;
    nonempty(&r.tool_boundary, "tool boundary observation")?;
    ensure!(
        !r.verification.is_empty(),
        "verification evidence required (may be explicitly unknown)"
    );
    for e in &r.verification {
        check_evidence_shape(e)?;
    }
    check_finding_ids(r)?;
    for f in &r.findings {
        for (v, label) in [
            (&f.location, "location/requirement"),
            (&f.scenario, "scenario"),
            (&f.evidence, "evidence/reasoning"),
            (&f.uncertainty, "uncertainty"),
            (&f.recommendation, "recommendation"),
        ] {
            nonempty(v, label)?;
        }
    }
    check_verdict_findings(&r.verdict, r.findings.iter().any(|f| f.material))
}
fn handoff(
    s: &mut State,
    root: &Path,
    input: &Value,
    actor: &str,
    verified: &freehand_review::Verified,
) -> Result<Value> {
    ensure!(
        !s.spec.review_required,
        "opt-in route permits no replacement invocation"
    );
    let h: HandoffSpec = decode(input)?;
    component(&h.replacement)?;
    ensure!(
        profile::name(&h.agent) && h.agent != "current-session",
        "explicit replacement agent identity required"
    );
    ensure!(
        h.decision == "continue_with_codex",
        "explicit owner choice continue_with_codex required; waiting retains interruption"
    );
    ensure!(
        s.spec.decision_authorities.contains(&h.authority) && actor == h.authority,
        "declared decision authority/actor required; not authentication"
    );
    refs(s, &h.decision_evidence)?;
    nonempty(&h.reason, "handoff reason")?;
    nonempty(&h.instructions, "continuation instructions")?;
    nonempty(&h.output_destination, "replacement output destination")?;
    nonempty(&h.previous_invocation, "original invocation identity")?;
    ensure!(
        h.timing == "preserve_deadline",
        "explicit preserve_deadline timing treatment required; no extension supported"
    );
    ensure!(
        !s.assignments.iter().any(|a| a.spec.id == h.replacement),
        "replacement identity already used"
    );
    let index = s
        .assignments
        .iter()
        .position(|a| a.spec.id == h.assignment)
        .context("unknown original assignment")?;
    let old = s.assignments[index].clone();
    ensure!(
        h.output_destination != old.spec.output_destination,
        "replacement needs a distinct output destination; preserve original partial outputs"
    );
    // Replay has bound the cached state, launch intent and receipts of every
    // assignment to retained history before this mutation runs.
    check_interrupted_original(
        &old.spec.role,
        old.launch_at.is_some(),
        &old.state,
        &old.requested.transport,
        old.observations.last().map(|o| &o.receipt),
        &h.previous_invocation,
    )?;
    ensure!(
        !s.reviews.iter().any(|r| r.spec.assignment == old.spec.id),
        "valid review cannot be replaced, regardless of verdict"
    );
    let cached_deadline = old.deadline.context("original timing required")?;
    ensure!(
        s.profile.bounds.enforcement != "required",
        "record-only engine cannot validate required timing supervisor"
    );
    // The inherited deadline comes from the original's committed launch. An
    // older binary recorded no launch time with that operation, so its cached
    // deadline has no committed evidence: the replacement then inherits no
    // time beyond this handoff, and the committed result records that basis.
    let (deadline, timing) = match verified.committed_deadline(&old.spec.id) {
        Some(committed) => {
            ensure!(
                cached_deadline == committed,
                "cached launch time or deadline differs from its committed launch"
            );
            (
                committed,
                json!({"deadline_basis": freehand_review::DEADLINE_FROM_LAUNCH}),
            )
        }
        None => {
            let at = now();
            (
                cached_deadline.min(at),
                json!({"deadline_basis": freehand_review::DEADLINE_CAPPED_AT_HANDOFF, "handoff_at": at}),
            )
        }
    };
    let packet = s
        .packets
        .iter()
        .find(|p| p.id == h.packet)
        .context("sealed handoff packet required")?;
    ensure!(
        old.spec.packet == h.packet && s.current_artifact.as_deref() == Some(&packet.spec.artifact),
        "stale/mismatched handoff packet"
    );
    ensure!(
        s.packets.last().is_some_and(|p| p.id == h.packet),
        "handoff must continue the current sealed stage"
    );
    let writer_recipe = s
        .spec
        .writer_recipe
        .as_ref()
        .filter(|_| old.spec.role == "writer");
    let requested = match (&h.selection, writer_recipe) {
        (selection, Some(recipe)) => {
            let actual = current_writer(s)?;
            let members = recipe.members(&s.profile)?;
            let index = members
                .iter()
                .position(|agent| agent == actual)
                .context("current writer is absent from frozen recipe")?;
            ensure!(
                selection.is_none() && members.get(index + 1) == Some(&h.agent),
                "writer recipe handoff requires the next frozen candidate"
            );
            ensure!(
                !s.spec.reviewers.contains(&h.agent),
                "writer fallback is a fixed independent reviewer"
            );
            recipe.selection(&s.profile, &h.agent)?
        }
        (Some(selection), None) => {
            ensure!(
                !s.profile.agents.contains_key(&h.agent),
                "task-local selection cannot redefine a frozen profile alias"
            );
            ensure!(
                !s.assignments.iter().any(|a| a
                    .continuation
                    .as_ref()
                    .is_some_and(|c| c.handoff.agent == h.agent)),
                "task-local execution identity already used; choose a distinct identity"
            );
            let mut validation = s.profile.clone();
            validation.agents.insert(h.agent.clone(), selection.clone());
            validation.validate()?;
            selection.clone()
        }
        (None, None) => s.profile.agent(&h.agent)?,
    };
    ensure!(
        requested.transport == "codex-native",
        "explicit available Codex model required; access is host-verified"
    );
    let preserved_work = if old.spec.role == "writer" {
        ensure!(
            s.assignments
                .iter()
                .enumerate()
                .all(|(i, a)| i == index || a.spec.role != "writer" || terminal(a)),
            "one writer at a time; reconcile other writers"
        );
        let selection = h
            .partial_work
            .as_ref()
            .context("writer continuation requires a snapshot of current partial work")?;
        let (id, manifest, objects) = snapshot::capture(&s.spec.repository, root, selection)?;
        for scope in &s.spec.editable_scope {
            // Capture validates complete Git inventory coverage. A directory
            // scope covers its children; a future path need not exist yet.
            ensure!(
                !manifest
                    .omissions
                    .keys()
                    .any(|path| path == scope || path.starts_with(&format!("{scope}/"))),
                "partial work snapshot cannot omit scoped inventory"
            );
            // Ignored files are outside Git inventory. An existing exact scope
            // must still be selected, even when Git would not list that input.
            match fs::symlink_metadata(s.spec.repository.join(scope)) {
                Ok(metadata) if !metadata.is_dir() => ensure!(
                    selection.paths.contains(scope),
                    "partial work snapshot must select existing exact scoped input"
                ),
                Ok(_) => {}
                Err(error)
                    if matches!(
                        error.kind(),
                        std::io::ErrorKind::NotFound | std::io::ErrorKind::NotADirectory
                    ) => {}
                Err(error) => return Err(error).context("cannot inspect exact writer scope"),
            }
        }
        for object in objects {
            register(s, object, "continuation/partial-source");
        }
        Some(id)
    } else {
        ensure!(
            h.partial_work.is_none(),
            "reviewer continuation receives neutral packet only, no writer partial work"
        );
        None
    };
    let mut spec = old.spec.clone();
    spec.id = h.replacement.clone();
    spec.output_destination = h.output_destination.clone();
    // spec.agent remains the logical required slot, not the execution identity.
    // requested and handoff.agent record the new execution without alias mutation.
    s.assignments[index].state = "superseded".into();
    s.assignments.push(Assignment {
        spec,
        created_at: now(),
        actor: actor.into(),
        requested,
        state: "prepared".into(),
        launch_at: None,
        deadline: Some(deadline),
        observations: Vec::new(),
        continuation: Some(Continuation {
            handoff: h.clone(),
            original_requested: old.requested,
            preserved_work: preserved_work.clone(),
        }),
    });
    s.schema_version = s.schema_version.max(2);
    let mut result = json!({"assignment": h.replacement, "logical_slot": old.spec.agent, "execution_agent": h.agent,
        "packet": h.packet, "deadline": deadline, "preserved_work": preserved_work,
        "dispatch": "not performed; host must use retained continuation instructions and fresh session"});
    if let (Some(fields), Value::Object(timing)) = (result.as_object_mut(), timing) {
        fields.extend(timing);
    }
    Ok(result)
}
fn current_writer(s: &State) -> Result<&str> {
    if let Some(continuation) = s
        .assignments
        .iter()
        .rev()
        .filter(|assignment| assignment.spec.role == "writer")
        .find_map(|assignment| assignment.continuation.as_ref())
    {
        return Ok(&continuation.handoff.agent);
    }
    match &s.spec.writer_recipe {
        Some(recipe) => recipe
            .members(&s.profile)?
            .get(recipe.unavailable.len() + s.writer_preflight_unavailable.len())
            .map(String::as_str)
            .context("writer recipe exhausted"),
        None => Ok(&s.spec.writer),
    }
}

fn advance_writer(s: &mut State, input: &Value, actor: &str) -> Result<Value> {
    let recipe = s
        .spec
        .writer_recipe
        .as_ref()
        .context("record has no writer recipe")?;
    ensure!(
        s.state == "active" && s.spec.decision_authorities.iter().any(|name| name == actor),
        "active task and declared decision authority required"
    );
    let unavailable: UnavailableWriter = decode(input)?;
    ensure!(
        before_writer_launch(s),
        "writer preflight fallback is available only before any launch intent or reviewer assignment"
    );
    let (skipped, next) = recipe.advance(
        &s.profile,
        &s.spec.reviewers,
        s.writer_preflight_unavailable.len(),
        unavailable,
    )?;
    let requested = next
        .map(|name| recipe.selection(&s.profile, name))
        .transpose()?;
    for assignment in &mut s.assignments {
        assignment.state = "superseded".into();
    }
    s.writer_preflight_unavailable.extend(skipped);
    if next.is_none() {
        s.state = "blocked".into();
        s.reason = "writer recipe exhausted before launch".into();
    }
    Ok(json!({"writer": s.spec.writer, "execution_agent": next,
              "requested": requested, "state": s.state}))
}

fn before_writer_launch(s: &State) -> bool {
    s.state == "active"
        && s.assignments.iter().all(|assignment| {
            assignment.spec.role == "writer"
                && matches!(assignment.state.as_str(), "prepared" | "superseded")
                && assignment.launch_at.is_none()
                && assignment.observations.is_empty()
        })
}
fn mutate(
    s: &mut State,
    root: &Path,
    command: &str,
    input: &Value,
    raw: &[u8],
    actor: &str,
    verified: &freehand_review::Verified,
) -> Result<Value> {
    match command {
        "task advance-writer" => advance_writer(s, input, actor),
        "task extend-review" => extend_review(s, input, actor),
        "task accept-commit" => accept_commit(s, root, input, actor),
        "artifact freeze" => {
            if let Some(p) = latest_review_packet(s) {
                ensure!(
                    round_complete(s, p),
                    "all required initial/current reviewers must finish before review-driven repair"
                );
                ensure!(
                    s.assignments.iter().all(terminal),
                    "reconcile active/unknown invocations before repair"
                );
                ensure!(
                    p.spec.round < effective_review_limit(s),
                    "round cap reached; changed artifact cannot receive required review"
                );
            }
            ensure!(
                s.assignments.iter().all(terminal),
                "reconcile active/unknown/prepared invocations before capture"
            );
            let writer_receipt = if s.spec.review_required && !s.assignments.is_empty() {
                Some(completed_opt_in_writer(s)?.1.raw.clone())
            } else {
                None
            };
            snapshot::repository(&s.spec.repository)?;
            let selection: snapshot::Selection = decode(input)?;
            let (id, manifest, objects) = snapshot::capture(&s.spec.repository, root, &selection)?;
            for id in objects {
                register(s, id, "artifact/source");
            }
            if !s.artifacts.iter().any(|a| a.id == id) {
                s.artifacts.push(Artifact {
                    id: id.clone(),
                    created_at: now(),
                    actor: actor.into(),
                    manifest,
                });
            }
            if s.current_artifact.as_deref() != Some(&id) {
                s.current_commit_acceptance = None;
            }
            s.current_artifact = Some(id.clone());
            if let Some(writer_receipt) = writer_receipt {
                s.opt_in_capture = Some(OptInCapture {
                    artifact: id.clone(),
                    writer_receipt,
                    revision: s.revision + 1,
                });
            }
            Ok(json!({"artifact":id}))
        }
        "packet seal" => {
            let spec: PacketSpec = decode(input)?;
            packet_validate(s, &spec)?;
            if spec.purpose == "review" {
                grok_writer::check_final_artifact(s, root)?;
                agy_writer::check_review_artifact(s, root, &spec, None)?;
            }
            // Freeze verbatim task requirements and boundaries together with the common body.
            let bytes = encoded(&packet_body(s, &spec)?)?;
            let id = put(root, &bytes)?;
            register(s, id.clone(), "packet/common-body");
            s.packets.push(Packet {
                id: id.clone(),
                created_at: now(),
                actor: actor.into(),
                spec,
            });
            Ok(json!({"packet":id}))
        }
        "assignment prepare" => {
            let spec: AssignmentSpec = decode(input)?;
            component(&spec.id)?;
            nonempty(&spec.output_destination, "recipient output destination")?;
            ensure!(
                !s.assignments.iter().any(|a| a.spec.id == spec.id),
                "assignment identity already used"
            );
            let p = s
                .packets
                .iter()
                .find(|p| p.id == spec.packet)
                .context("sealed packet required")?;
            ensure!(
                spec.packet == p.id && s.current_artifact.as_deref() == Some(&p.spec.artifact),
                "assignment must use current common sealed packet"
            );
            ensure!(
                ["writer", "reviewer"].contains(&spec.role.as_str()),
                "unknown assignment role"
            );
            if spec.role == "reviewer" {
                ensure!(
                    p.spec.purpose == "review"
                        && latest_review_packet(s).is_some_and(|latest| latest.id == p.id),
                    "reviewer requires the current review common packet"
                );
                ensure!(
                    s.spec.reviewers.contains(&spec.agent),
                    "reviewer not in fixed required set; replacement cannot reset rounds"
                );
                ensure!(
                    spec.editable_scope.is_empty(),
                    "reviewer must have empty source edit scope"
                );
            } else {
                ensure!(
                    p.spec.purpose == "writer_context",
                    "writer requires a writer_context packet, not a review round"
                );
                if s.spec.review_required {
                    ensure!(
                        !s.assignments.iter().any(|a| a.spec.role == "writer"),
                        "opt-in route permits one writer"
                    );
                }
                if let Some(review) = latest_review_packet(s) {
                    ensure!(
                        round_complete(s, review) && p.spec.round == review.spec.round + 1,
                        "all required reviews must finish before repair writing; old writer context cannot reset rounds"
                    );
                }
                ensure!(
                    spec.agent == s.spec.writer && spec.editable_scope == s.spec.editable_scope,
                    "only registered writer with exact scope permitted"
                );
                ensure!(
                    !s.assignments
                        .iter()
                        .any(|a| writer_in_flight(&a.spec.role, &a.state)),
                    "one active writer only"
                );
            }
            ensure!(
                !s.assignments.iter().any(|a| a.spec.packet == spec.packet
                    && a.spec.agent == spec.agent
                    && !(s.spec.writer_recipe.is_some()
                        && a.spec.role == "writer"
                        && a.state == "superseded"
                        && a.launch_at.is_none())),
                "reviewer/writer slot already prepared; reconcile it instead of duplicate"
            );
            let requested = match &s.spec.writer_recipe {
                Some(recipe) if spec.role == "writer" => {
                    recipe.selection(&s.profile, current_writer(s)?)?
                }
                _ => s.profile.agent(&spec.agent)?,
            };
            let id = spec.id.clone();
            s.assignments.push(Assignment {
                spec,
                created_at: now(),
                actor: actor.into(),
                requested,
                state: "prepared".into(),
                launch_at: None,
                deadline: None,
                observations: Vec::new(),
                continuation: None,
            });
            Ok(
                json!({"assignment":id,"state":"prepared","timing":s.profile.bounds.enforcement,"observed_effort":"unknown"}),
            )
        }
        "assignment handoff" => handoff(s, root, input, actor, verified),
        "assignment observe" | "writer launch-agy" | "writer complete-agy" => {
            let receipt: Receipt = decode(input)?;
            agy_writer::authorized(s, &receipt, command, actor)?;
            agy_writer::check_next(s, root, &receipt)?;
            grok_writer::check_next(s, root, &receipt)?;
            if receipt.grok_writer.is_some()
                || receipt.grok_resume.is_some()
                || receipt.grok_proposal_retry.is_some()
            {
                ensure!(
                    s.spec
                        .decision_authorities
                        .iter()
                        .any(|authority| authority == actor),
                    "Grok writer evidence requires a declared decision authority"
                );
            }
            let freehand_writer = s
                .assignments
                .iter()
                .any(|a| a.spec.id == receipt.assignment && freehand_review::selected_writer(a));
            ensure!(
                receipt.state != "completed" || !freehand_writer,
                "FreeHand writer completion requires writer complete-freehand with the exact terminal stream"
            );
            let id = put(root, raw)?;
            register(s, id.clone(), "invocation-receipt");
            let assignment = receipt.assignment.clone();
            let mut result = json!({"recorded":true});
            // A launch intent commits its authoritative launch time and
            // deadline with this operation; replay checks the cache against it.
            if let (Some(Value::Object(launch)), Some(fields)) =
                (observe(s, receipt, id)?, result.as_object_mut())
            {
                fields.extend(launch);
            }
            if command == "writer launch-agy" {
                let binding = agy_writer::launch_binding(s, root, &assignment)?;
                result["binding_sha256"] = json!(hash(&encoded(&binding)?));
                result["binding"] = binding;
            }
            Ok(result)
        }
        "writer complete-freehand" => complete_freehand_writer(s, root, input),
        "review import" | "review import-chunked" | "review import-freehand" => {
            // Transport evidence reported with every outcome of its import.
            let mut always = serde_json::Map::new();
            // Every disposition records that an engine with this finding
            // identity version judged the import. Replay reads it to tell a
            // review that an earlier engine refused for its schema alone
            // from one this contract judged.
            always.insert(
                finding_identity::JUDGED_FIELD.into(),
                json!(finding_identity::CAPABILITY),
            );
            let mut owner: Option<String> = None;
            let mut references = freehand_review::ReviewReferences::default();
            // A format 9 review may cite only what retained replay proves
            // registered by this revision, plus what this import registers
            // before its validation, exactly as typed replay derives them.
            // An import never moves a record into format 9: replay refused
            // any earlier record that would need the writer fence, and an
            // import changes no writer route, so this import replays in the
            // branch that produced `provable`. A FreeHand packet reference
            // also opts in to the strict citation rule in earlier formats.
            let mut provable = verified.registered(false);
            // Objects that a FreeHand import registers before validation.
            let mut transport: Vec<String> = Vec::new();
            let checked = if command == "review import-chunked" {
                let paths: agy_review::Import = decode(input)?;
                let terminal = agy_review::private_read(root, &paths.result)?;
                let review = freehand_review::parse_review(&terminal, &Default::default(), true)?;
                // Chunked prevalidation runs before this import registers
                // anything, so no newly registered object is citable.
                review_validate(s, &review, Citable::at(provable, &s.objects, &[]), verified)?;
                let assignment = s
                    .assignments
                    .iter()
                    .find(|a| a.spec.id == review.assignment)
                    .context("unknown assignment")?;
                let packet = s
                    .packets
                    .iter()
                    .find(|p| p.id == assignment.spec.packet)
                    .context("unknown packet")?;
                check_import_command(
                    command,
                    agy_review::required(assignment, packet),
                    freehand_review::selected(assignment),
                )?;
                let evidence =
                    agy_review::verify(root, &paths, &terminal, assignment, packet, &review)?;
                let evidence_id = put(root, &encoded(&evidence)?)?;
                register(s, evidence_id.clone(), "review/agy-chunk-evidence");
                // Both dispositions of a chunked import name the evidence they
                // registered, so replay can register it at this revision for
                // later reviews that cite it. Historical incomplete results
                // name none and keep that shape.
                always.insert("agy_chunk_evidence".into(), evidence);
                always.insert("agy_evidence_object".into(), json!(evidence_id));
                Some(terminal)
            } else if command == "review import-freehand" {
                let paths: freehand_review::Import = decode(input)?;
                provable = verified.registered(paths.packet_reference);
                let terminal = freehand_review::private_read(root, &paths.result)?;
                let events = freehand_review::private_read(root, &paths.events)?;
                // The reviewer is the owner of the registered output, whatever
                // the terminal output claims. Retained replay resolves the
                // same owner from the committed request and applies the same
                // command, stage and stream rules to every committed
                // disposition of this import.
                let targets = s
                    .assignments
                    .iter()
                    .map(ReviewTarget::cached)
                    .collect::<Vec<_>>();
                let reviewer = freehand_review::output_owner(&targets, &paths.result)?;
                references = paths.references(reviewer.packet);
                // A FreeHand transport is never a chunked Antigravity one, so
                // this command reads the FreeHand fact alone.
                check_import_command(command, false, reviewer.freehand())?;
                freehand_review::check_stage(
                    s.reviews.iter().any(|r| r.spec.assignment == reviewer.id),
                    s.packets
                        .iter()
                        .find(|p| p.id == reviewer.packet)
                        .map(|p| &p.spec),
                    s.current_artifact.as_deref(),
                )?;
                let mut evidence = freehand_review::verify(&paths, reviewer, &terminal, &events)?;
                // A retained terminal result fixes the stream for this invocation,
                // whether its review was accepted, incomplete or rejected. The
                // prior stream comes from the transport evidence that each
                // committed FreeHand import result names, which replay verified
                // in this transaction. The object registry is not consulted:
                // evidence bytes registered earlier for another purpose keep
                // that first kind. A reconciled retry can produce a result from
                // a new session.
                let invocation = evidence["invocation"]
                    .as_str()
                    .context("FreeHand completion lacks its session ID")?;
                ensure!(
                    verified
                        .freehand_review_stream(reviewer.id, invocation)
                        .is_none_or(|prior| evidence["events_sha256"] == prior),
                    "FreeHand invocation already retained a different terminal stream"
                );
                owner = Some(reviewer.id.to_owned());
                // Keep the exact accepted stream beside the original review bytes.
                let events_id = put(root, &events)?;
                register(s, events_id.clone(), "review/freehand-events");
                evidence["events_object"] = json!(events_id);
                // Retained replay requires the stored evidence to be exactly
                // these bytes, the encoding of the committed inline value.
                let evidence_id = put(root, &encoded(&evidence)?)?;
                register(s, evidence_id.clone(), "review/freehand-evidence");
                transport.push(events_id);
                transport.push(evidence_id.clone());
                always.insert("freehand_evidence".into(), evidence);
                always.insert("freehand_evidence_object".into(), json!(evidence_id));
                Some(terminal)
            } else {
                if let Some(assignment) = s
                    .assignments
                    .iter()
                    .find(|a| input["assignment"] == a.spec.id)
                {
                    let packet = s
                        .packets
                        .iter()
                        .find(|p| p.id == assignment.spec.packet)
                        .context("unknown packet")?;
                    check_import_command(
                        command,
                        agy_review::required(assignment, packet),
                        freehand_review::selected(assignment),
                    )?;
                }
                None
            };
            let raw = checked.as_deref().unwrap_or(raw);
            let id = put(root, raw)?;
            register(s, id.clone(), "review/raw-original");
            // What this import registered before the validation below, as
            // typed replay derives it: a plain import its original, and a
            // FreeHand import also its stream and transport evidence. A
            // chunked review keeps the rule of its prevalidation above, so
            // neither its original nor its chunk evidence is citable.
            let mut pending: Vec<&str> = transport.iter().map(String::as_str).collect();
            if command != "review import-chunked" {
                pending.push(&id);
            }
            let result = freehand_review::parse_review(raw, &references, true).and_then(|r| {
                if let Some(owner) = &owner {
                    ensure!(
                        &r.assignment == owner,
                        "review assignment does not match the registered FreeHand output destination"
                    );
                }
                review_validate(s, &r, Citable::at(provable, &s.objects, &pending), verified)?;
                Ok(r)
            });
            match result {
                Ok(spec) if spec.verdict == "blocked" => {
                    let error="review explicitly blocked/incomplete; reconcile existing assignment after restored access".to_string();
                    s.invalid_results.push(Attempt {
                        object: id.clone(),
                        assignment: Some(spec.assignment.clone()),
                        at: now(),
                        error: error.clone(),
                    });
                    s.assignments
                        .iter_mut()
                        .find(|a| a.spec.id == spec.assignment)
                        .unwrap()
                        .state = "blocked".into();
                    let mut result =
                        json!({"validation":"incomplete","original":id,"reason":error});
                    result.as_object_mut().unwrap().extend(always);
                    Ok(result)
                }
                Ok(spec) => {
                    for f in &spec.findings {
                        s.findings.push(Finding {
                            spec: f.clone(),
                            review: id.clone(),
                            artifact: spec.artifact.clone(),
                            disposition: None,
                        });
                    }
                    s.reviews.push(Review {
                        id: id.clone(),
                        at: now(),
                        actor: actor.into(),
                        spec,
                    });
                    let mut result = json!({"validation":"valid_structure_only","review":id,"truth_and_authority":"not_attested"});
                    result.as_object_mut().unwrap().extend(always);
                    Ok(result)
                }
                Err(e) => {
                    let assignment = owner.or_else(|| {
                        input
                            .get("assignment")
                            .and_then(Value::as_str)
                            .map(String::from)
                    });
                    let error = e.to_string();
                    s.invalid_results.push(Attempt {
                        object: id.clone(),
                        assignment,
                        at: now(),
                        error: error.clone(),
                    });
                    let mut result = json!({"validation":"rejected","original":id,"reason":error});
                    result.as_object_mut().unwrap().extend(always);
                    Ok(result)
                }
            }
        }
        "finding resolve" => {
            let d: Disposition = decode(input)?;
            nonempty(&d.reason, "disposition reason")?;
            refs(s, &d.evidence)?;
            ensure!(
                ["addressed", "rejected", "deferred", "unresolved"].contains(&d.decision.as_str()),
                "unknown disposition"
            );
            ensure!(
                s.spec.decision_authorities.contains(&d.authority) && actor == d.authority,
                "decision authority/actor is not declared; declaration is not independent authorization proof"
            );
            // A qualified key selects exactly one finding. A bare ID is the
            // legacy lookup, refused when more than one finding has it.
            let index = finding_identity::resolve(s, &d)?;
            let key = finding_identity::recorded_key(s, &s.findings[index]);
            s.findings[index].disposition = Some(d);
            Ok(json!({"recorded":true,"finding":key}))
        }
        "task activate" => {
            check_bound_source(s)?;
            let reason: Lifecycle = decode(input)?;
            nonempty(&reason.reason, "reason")?;
            ensure!(
                s.state == "prepared" || s.state == "blocked",
                "only prepared/blocked task can activate"
            );
            if s.spec.writer_recipe.is_some() {
                current_writer(s)?;
            }
            s.state = "active".into();
            s.reason = reason.reason;
            Ok(json!({"state":s.state}))
        }
        "task block" | "task cancel" => {
            let reason: Lifecycle = decode(input)?;
            nonempty(&reason.reason, "reason")?;
            s.state = if command == "task block" {
                "blocked"
            } else {
                "cancelled"
            }
            .into();
            s.reason = reason.reason;
            Ok(json!({"state":s.state}))
        }
        "task complete" => {
            let completion: Completion = decode(input)?;
            ensure!(s.state == "active", "only active task can complete");
            let b = blockers(s);
            ensure!(b.is_empty(), "completion blocked: {}", b.join("; "));
            grok_writer::check_final_artifact(s, root)?;
            agy_writer::check_final_artifact(s, root)?;
            ensure!(
                s.current_artifact.as_deref() == Some(&completion.artifact),
                "completion identity mismatch"
            );
            nonempty(&completion.reason, "completion reason")?;
            let criteria: Vec<_> = s
                .spec
                .requirements
                .iter()
                .filter(|r| r.kind == "criterion")
                .map(|r| r.id.clone())
                .collect();
            for (required, got) in [
                (&criteria, &completion.criteria),
                (&s.spec.required_checks, &completion.checks),
                (&s.spec.required_approvals, &completion.approvals),
            ] {
                ensure!(
                    required.len() == got.len() && required.iter().all(|r| got.contains_key(r)),
                    "completion requires exact criterion/check/approval evidence coverage"
                );
                for v in got.values() {
                    refs(s, v)?;
                }
            }
            let a = s
                .artifacts
                .iter()
                .find(|a| a.id == completion.artifact)
                .context("missing completion artifact")?;
            current_source(s, a)?;
            let v = serde_json::to_value(&completion)?;
            s.completion = Some(v.clone());
            s.state = "completed".into();
            Ok(
                json!({"state":"completed","evidence":v,"validation":"structural evidence only; truth and authority not attested"}),
            )
        }
        "task reconcile" => {
            check_bound_source(s)?;
            let reason: Lifecycle = decode(input)?;
            nonempty(&reason.reason, "reconciliation reason")?;
            for a in &mut s.assignments {
                if a.state == "launching" {
                    a.state = "unknown".into();
                }
            }
            let q = root.join("quarantine");
            dir(&q)?;
            let mut quarantined = Vec::new();
            for e in fs::read_dir(root.join("staging"))? {
                let e = e?;
                ensure!(
                    e.file_type()?.is_file(),
                    "unexpected staging entry; inspect manually"
                );
                let name = e.file_name();
                let dest = q.join(&name);
                ensure!(
                    !dest.exists(),
                    "quarantine destination already exists; preserve and inspect"
                );
                fs::rename(e.path(), &dest)?;
                quarantined.push(name.to_string_lossy().to_string());
            }
            File::open(&q)?.sync_all()?;
            File::open(root.join("staging"))?.sync_all()?;
            Ok(
                json!({"quarantined":quarantined,"reason":reason.reason,"note":"running observations are historical, not liveness; reconcile with authorized host; unreferenced objects retained"}),
            )
        }
        _ => bail!("unknown mutation command; see docs/cli.md"),
    }
}
/// Record one FreeHand writer completion atomically with the verified original
/// terminal summary and stdout stream.
fn complete_freehand_writer(s: &mut State, root: &Path, input: &Value) -> Result<Value> {
    let completion: FreeHandWriterCompletion = decode(input)?;
    let terminal = freehand_review::private_read(root, &completion.result)?;
    let events = freehand_review::private_read(root, &completion.events)?;
    let mut owners = s
        .assignments
        .iter()
        .filter(|a| Path::new(&a.spec.output_destination) == completion.result);
    let assignment = owners
        .next()
        .context("FreeHand writer completion requires a registered output destination")?;
    ensure!(
        owners.next().is_none(),
        "FreeHand result matches more than one registered output destination"
    );
    ensure!(
        completion.receipt.assignment == assignment.spec.id,
        "receipt assignment does not match the registered FreeHand output destination"
    );
    let packet = freehand_review::writer_packet(root, s, assignment)?;
    let receipt = &completion.receipt;
    freehand_review::verify_writer_session(s, assignment, receipt)?;
    let mut evidence = freehand_review::verify_writer(
        assignment,
        receipt,
        &packet.id,
        &packet.spec.artifact,
        &terminal,
        &events,
    )?;
    // A retained terminal result fixes the stream for this invocation.
    for (id, kind) in &s.objects {
        if kind == "writer/freehand-evidence" {
            let prior: Value = parse(&object(root, id)?)?;
            ensure!(
                prior["assignment"] != assignment.spec.id.as_str()
                    || prior["invocation"] != evidence["invocation"]
                    || prior["events_sha256"] == evidence["events_sha256"],
                "FreeHand invocation already retained a different terminal stream"
            );
        }
    }
    let index = s
        .assignments
        .iter()
        .position(|a| a.spec.id == completion.receipt.assignment)
        .context("unknown assignment")?;
    let receipt_id = put(root, &encoded(&input["receipt"])?)?;
    register(s, receipt_id.clone(), "invocation-receipt");
    observe(s, completion.receipt, receipt_id.clone())?;
    let result_id = put(root, &terminal)?;
    register(s, result_id.clone(), "writer/freehand-result");
    let events_id = put(root, &events)?;
    register(s, events_id.clone(), "writer/freehand-events");
    evidence["receipt_object"] = json!(receipt_id);
    evidence["result_object"] = json!(result_id);
    evidence["events_object"] = json!(events_id);
    let evidence_id = put(root, &encoded(&evidence)?)?;
    register(s, evidence_id.clone(), "writer/freehand-evidence");
    // The receipt, report and stream above may share bytes registered earlier
    // under another kind; replay reads them through this committed witness.
    // The witness kind itself is how replay and a later completion discover
    // every retained witness, so identical bytes first registered under
    // another kind are refused here, before anything commits.
    ensure!(
        s.objects
            .get(&evidence_id)
            .is_some_and(|kind| kind == "writer/freehand-evidence"),
        "FreeHand writer evidence bytes are already registered under another kind"
    );
    // observe() appended this receipt; bind it to the verification object.
    if let Some(observation) = s.assignments[index].observations.last_mut() {
        observation.freehand_evidence = Some(evidence_id.clone());
    }
    Ok(json!({"recorded":true,"freehand_writer_evidence":evidence,
              "freehand_writer_evidence_object":evidence_id,
              "validation":"structural transport evidence only; source changes and checks are host-verified"}))
}
/// A frozen route can still select FreeHand, either directly or through the
/// remaining recipe candidates after the initial and preflight skips. Fixed
/// independent reviewers are never candidates: fallback skips them and a
/// handoff refuses them, so they neither fence the record nor limit effort.
fn freehand_writer_route(
    task: &TaskSpec,
    profile: &Profile,
    preflight_skips: usize,
) -> Result<bool> {
    match &task.writer_recipe {
        Some(recipe) => {
            for name in recipe
                .members(profile)?
                .iter()
                .skip(recipe.unavailable.len() + preflight_skips)
                .filter(|name| !task.reviewers.contains(*name))
            {
                if profile.agent(name)?.transport == profile::FREEHAND_TRANSPORT {
                    return Ok(true);
                }
            }
            Ok(false)
        }
        None => Ok(profile.agent(&task.writer)?.transport == profile::FREEHAND_TRANSPORT),
    }
}

fn freehand_writer_task(s: &State) -> Result<bool> {
    Ok(s.assignments.iter().any(freehand_review::selected_writer)
        || freehand_writer_route(&s.spec, &s.profile, s.writer_preflight_unavailable.len())?)
}
fn freehand_task(s: &State) -> bool {
    s.assignments.iter().any(freehand_review::selected)
        || s.spec.reviewers.iter().any(|name| {
            s.profile
                .agent(name)
                .is_ok_and(|agent| agent.transport == profile::FREEHAND_TRANSPORT)
        })
}
fn create(req: &Request, raw: &[u8], actor: &str, key: &str, expected: u64) -> Result<Value> {
    nonempty(key, "idempotency key")?;
    ensure!(expected == 0, "task create expects revision zero");
    let spec: TaskSpec = parse(raw)?;
    let profile_raw = read(
        req.profile
            .as_deref()
            .context("--profile required for task create")?,
        256 * 1024,
    )?;
    let profile: Profile = parse(&profile_raw)?;
    profile.require_active_transports()?;
    profile.validate()?;
    validate_task(&spec, &profile)?;
    if let Some(recipe) = &spec.writer_recipe {
        ensure!(
            recipe.profile_hash == hash(&profile_raw),
            "writer recipe profile changed after selection; check the current profile"
        );
    }
    let expanded = if let Some(t) = profile.records_root.strip_prefix("~/") {
        PathBuf::from(std::env::var_os("HOME").context("cannot expand owner home")?).join(t)
    } else {
        PathBuf::from(&profile.records_root)
    };
    // Require the configured volume/root to exist. Never create a missing volume or fallback.
    let base = expanded
        .canonicalize()
        .context("configured records root unavailable; create/verify it explicitly")?;
    ensure!(base.is_dir(), "records root not directory");
    supported_storage(&base)?;
    if let Some(home) = std::env::var_os("HOME")
        && let Ok(home) = PathBuf::from(home).canonicalize()
    {
        ensure!(
            base != home,
            "records root must not be the owner home directory"
        );
    }
    let root = base
        .join(&spec.project)
        .join(&spec.task)
        .join("collaboration");
    no_links(&root)?;
    outside_repository(&root)?;
    ensure!(
        !overlap(&root, &spec.repository),
        "record/repository overlap"
    );
    if let Some(p) = &req.record {
        ensure!(p == &root, "supplied record disagrees with profile layout");
    }
    for p in [
        base.join(&spec.project),
        base.join(&spec.project).join(&spec.task),
        root.clone(),
    ] {
        dir(&p)?;
    }
    for n in ["objects", "staging", "quarantine"] {
        dir(&root.join(n))?;
    }
    let mut c = connection(&root, true)?;
    let tx = c.transaction_with_behavior(TransactionBehavior::Immediate)?;
    let fingerprint = operation_fingerprint(
        &req.command,
        &hash(raw),
        actor,
        expected,
        Some(&hash(&profile_raw)),
    )?;
    if let Some((old, response)) = tx
        .query_row(
            "SELECT fingerprint,response FROM operations WHERE key=?",
            [key],
            |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)),
        )
        .optional()?
    {
        ensure!(
            old == fingerprint,
            "idempotency key conflicts with different request"
        );
        let existing = load(&tx)?;
        validate_root(&root, &existing)?;
        verify(&root, &existing.objects)?;
        return parse(response.as_bytes());
    }
    ensure!(
        tx.query_row("SELECT COUNT(*) FROM state", [], |r| r.get::<_, i64>(0))? == 0,
        "task already exists; preserve its records"
    );
    let mut s = State {
        schema_version: if spec.review_required { 6 } else { 1 },
        spec,
        profile,
        profile_hash: hash(&profile_raw),
        created_at: now(),
        state: "prepared".into(),
        revision: 1,
        reason: "created; host dispatch not started".into(),
        artifacts: vec![],
        current_artifact: None,
        packets: vec![],
        assignments: vec![],
        reviews: vec![],
        findings: vec![],
        invalid_results: vec![],
        objects: BTreeMap::new(),
        events: vec![],
        completion: None,
        review_extensions: vec![],
        commit_acceptances: vec![],
        current_commit_acceptance: None,
        opt_in_capture: None,
        writer_preflight_unavailable: vec![],
    };
    if freehand_task(&s) {
        // Older engines would accept a plain import for this reviewer.
        s.schema_version = s.schema_version.max(freehand_review::RECORD_FORMAT);
    }
    if freehand_writer_task(&s)? {
        // Reviewer-only engines would accept a bare writer completion.
        s.schema_version = s.schema_version.max(freehand_review::WRITER_RECORD_FORMAT);
    }
    if s.profile.agent(&s.spec.writer)?.transport == profile::GROK_WRITER {
        s.schema_version = grok_writer::RECORD_FORMAT;
    }
    if s.profile.agent(&s.spec.writer)?.transport == profile::AGY_WRITER {
        s.schema_version = if s.spec.agy_create_with_scratch {
            agy_writer::CREATE_RECORD_FORMAT
        } else if s.spec.editable_scope.len() == 2 {
            agy_writer::RECOVERY_RECORD_FORMAT
        } else {
            agy_writer::RECORD_FORMAT
        };
    }
    let id = put(&root, &profile_raw)?;
    register(&mut s, id, "profile/private-resolved-preferences");
    let id = put(&root, raw)?;
    register(&mut s, id, "task/spec-original");
    s.events.push(Event {
        operation: key.into(),
        command: req.command.clone(),
        actor: actor.into(),
        at: now(),
        previous_revision: 0,
        revision: 1,
        input_hash: hash(raw),
    });
    let response = json!({"record":root,"task":s.spec.task,"revision":1,"state":s.state,"blockers":blockers(&s)});
    freehand_review::verify_committed_transition(&s.events[0], None, &s.state, &response, None)?;
    tx.execute(
        "INSERT INTO state VALUES(1,?,1,?)",
        params![i64::try_from(s.schema_version)?, serde_json::to_string(&s)?],
    )?;
    tx.execute(
        "INSERT INTO operations VALUES(?,?,?,1)",
        params![key, fingerprint, serde_json::to_string(&response)?],
    )?;
    fault("before-commit")?;
    tx.commit()?;
    File::open(&root)?.sync_all()?;
    fault("after-commit")?;
    Ok(response)
}
fn operation_fingerprint(
    command: &str,
    input: &str,
    actor: &str,
    expected: u64,
    profile: Option<&str>,
) -> Result<String> {
    let request = match profile {
        Some(profile) => {
            json!({"command": command, "input": input, "profile": profile, "actor": actor, "expected": expected})
        }
        None => json!({"command": command, "input": input, "actor": actor, "expected": expected}),
    };
    Ok(hash(&encoded(&request)?))
}

pub fn run(req: Request) -> Result<Value> {
    let read_only = matches!(
        req.command.as_str(),
        "task show" | "task export" | "task check" | "packet show" | "packet preview"
    );
    let raw = match &req.input {
        Some(p) => read(p, 16 * 1024 * 1024)?,
        None => b"{}".to_vec(),
    };
    let input: Value = if req.command == "review import" {
        parse(&raw).unwrap_or(Value::Null)
    } else {
        parse(&raw)?
    };
    if req.command == "review agy-single-turn" {
        // Offline and record-free: validates a finished host-captured stream.
        ensure!(
            req.input.is_some()
                && req.record.is_none()
                && req.profile.is_none()
                && req.key.is_none()
                && req.expect.is_none()
                && req.actor.is_none(),
            "review agy-single-turn accepts only --input FILE and --json"
        );
        return agy_review::single_turn(&input);
    }
    if req.command == "task create" {
        let actor = req.actor.as_deref().context("--actor required")?;
        nonempty(actor, "actor")?;
        return create(
            &req,
            &raw,
            actor,
            req.key.as_deref().context("--key required")?,
            req.expect.context("--expect required")?,
        );
    }
    ensure!(
        req.profile.is_none(),
        "profile is fixed at creation; no implicit profile replacement"
    );
    let root = req.record.as_deref().context("--record required")?;
    let mut c = connection(root, false)?;
    if read_only {
        let snapshot = c.transaction()?;
        let s = load(&snapshot)?;
        validate_root(root, &s)?;
        verify(root, &s.objects)?;
        let record_sha256 = if matches!(req.command.as_str(), "task show" | "task check") {
            Some(hash(&encoded(&s)?))
        } else {
            None
        };
        return match req.command.as_str() {
            "task show" => Ok(summary(&s, record_sha256.as_deref())),
            "task check" => {
                let unconfirmed = freehand_review::verify_retained_writers(root, &s, &snapshot)?;
                let mut b = blockers(&s);
                if let Some(a) = s
                    .artifacts
                    .iter()
                    .find(|a| s.current_artifact.as_deref() == Some(&a.id))
                    && let Err(e) = current_source(&s, a)
                {
                    b.push(format!("live source verification: {e}"));
                }
                // Dispatch helpers require committed_status. It is set only
                // after the committed history and assignment lifecycle checks
                // above pass; older binaries omit it.
                let mut checked = json!({"revision":s.revision,"state":s.state,"integrity":"verified","committed_status":"verified","completion_blockers":b,"live_source":live_source(&s),"evidence_limit":"structure and hashes cannot attest truth, authority, runtime effort or worker liveness"});
                if let Some(digest) = record_sha256 {
                    checked["record_sha256"] = json!(digest);
                }
                // Older helpers render from a verified launch intent before probing a
                // provider. Keep the record readable while withholding dispatch proof.
                if s.state == "active"
                    && s.assignments.iter().any(|assignment| {
                        assignment.state == "launching"
                            && assignment.requested.transport == profile::RETIRED_CURSOR_TRANSPORT
                    })
                {
                    checked["integrity"] = json!("verified_read_only");
                    checked["historical_integrity"] = json!("verified");
                    checked["committed_status"] = json!("verified_read_only");
                    checked["dispatch_blocker"] = json!(profile::CURSOR_RETIREMENT);
                }
                // A record before format 9 may preserve a rejection that
                // replay could not confirm; report it and its limit. The
                // result shape is unchanged when there is none.
                freehand_review::report_unconfirmed_rejections(&mut checked, &unconfirmed);
                Ok(checked)
            }
            "task export" => {
                #[derive(Deserialize)]
                #[serde(deny_unknown_fields)]
                struct Export {
                    fields: Vec<String>,
                }
                let e: Export = decode(&input)?;
                list_unique(&e.fields, "export fields")?;
                ensure!(!e.fields.is_empty(), "explicit export selection required");
                let all = serde_json::to_value(&s)?;
                let mut out = serde_json::Map::new();
                for f in e.fields {
                    ensure!(
                        [
                            "spec",
                            "state",
                            "revision",
                            "artifacts",
                            "current_artifact",
                            "packets",
                            "assignments",
                            "reviews",
                            "findings",
                            "invalid_results",
                            "events",
                            "completion",
                            "review_extensions",
                            "commit_acceptances",
                            "current_commit_acceptance"
                        ]
                        .contains(&f.as_str()),
                        "export field not allowed; profile/raw storage exports unavailable"
                    );
                    out.insert(f.clone(), all[&f].clone());
                }
                Ok(
                    json!({"schema_version":1,"selected_private_records":out,"live_source":live_source(&s),"sanitization":"caller must inspect selected records before sharing; no automatic redaction"}),
                )
            }
            "packet show" => {
                #[derive(Deserialize)]
                #[serde(deny_unknown_fields)]
                struct Show {
                    packet: String,
                }
                let p: Show = decode(&input)?;
                ensure!(
                    s.packets.iter().any(|x| x.id == p.packet),
                    "unknown sealed packet"
                );
                Ok(
                    json!({"sealed_packet":parse::<Value>(&object(root,&p.packet)?)?,"live_source":live_source(&s)}),
                )
            }
            "packet preview" => {
                let p: PacketSpec = decode(&input)?;
                packet_validate(&s, &p)?;
                let mut body = packet_body(&s, &p)?;
                body["sealed"] = json!(false);
                Ok(body)
            }
            _ => unreachable!(),
        };
    }
    let actor = req.actor.as_deref().context("--actor required")?;
    nonempty(actor, "actor")?;
    let key = req.key.as_deref().context("--key required")?;
    nonempty(key, "idempotency key")?;
    let expected = req.expect.context("--expect required")?;
    let tx = c.transaction_with_behavior(TransactionBehavior::Immediate)?;
    let fingerprint = operation_fingerprint(&req.command, &hash(&raw), actor, expected, None)?;
    let mut s = load(&tx)?;
    validate_root(root, &s)?;
    verify(root, &s.objects)?;
    // Every mutation stores the cached status in its committed response.
    // Replay retained writers, recipe advances, stage, reviews, launch timing
    // and the committed lifecycle in this transaction first. Handoff reads the
    // committed launch deadlines, and the commit check the derived advances.
    let mut verified = freehand_review::replay_retained_writers(root, &s, &tx)?;
    if let Some((old, response)) = tx
        .query_row(
            "SELECT fingerprint,response FROM operations WHERE key=?",
            [key],
            |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)),
        )
        .optional()?
    {
        ensure!(
            old == fingerprint,
            "idempotency key conflicts with different request"
        );
        return parse(response.as_bytes());
    }
    ensure!(
        s.revision == expected,
        "stale revision: expected {expected}, current {}",
        s.revision
    );
    verify(root, &s.objects)?;
    ensure!(
        !matches!(s.state.as_str(), "completed" | "cancelled") || req.command == "task reconcile",
        "terminal task is immutable except reconciliation; no round reset"
    );
    s.profile.require_active_transports()?;
    let previous_state = s.state.clone();
    let result = mutate(&mut s, root, &req.command, &input, &raw, actor, &verified)?;
    // Fence chunked records from older engines, including existing prototype
    // records when they next commit an operation through this build.
    if s.packets
        .iter()
        .any(|packet| packet.spec.access_policy == agy_review::POLICY)
        || s.assignments.iter().any(agy_review::selected_at_launch)
    {
        s.schema_version = s.schema_version.max(agy_review::RECORD_FORMAT);
    }
    if freehand_task(&s) {
        s.schema_version = s.schema_version.max(freehand_review::RECORD_FORMAT);
    }
    let writer_fence = freehand_writer_task(&s)?;
    if writer_fence {
        s.schema_version = s.schema_version.max(freehand_review::WRITER_RECORD_FORMAT);
    }
    // An accepted review under finding identity records reviewer-local IDs,
    // which an older engine would read as task-wide ones and resolve to the
    // first match. Fence the record and keep its replay rules.
    if s.reviews
        .iter()
        .any(|review| review.spec.schema_version == finding_identity::REVIEW_SCHEMA)
    {
        s.schema_version = finding_identity::fence(s.schema_version, writer_fence);
    }
    let id = put(root, &raw)?;
    register(&mut s, id, "operation/input-original");
    s.revision += 1;
    s.events.push(Event {
        operation: key.into(),
        command: req.command.clone(),
        actor: actor.into(),
        at: now(),
        previous_revision: expected,
        revision: s.revision,
        input_hash: hash(&raw),
    });
    let response = json!({"revision":s.revision,"state":s.state,"result":result,"blockers":blockers(&s),"live_source":live_source(&s)});
    // Refuse a transition that task check would later reject, so a committed
    // record keeps its repair path. A writer advance must match the outcome
    // derived from the creation-anchored recipe, not its own result.
    let derived = if req.command == "task advance-writer" {
        Some(verified.advances.derive(&raw)?)
    } else {
        None
    };
    freehand_review::verify_committed_transition(
        s.events
            .last()
            .context("pending operation lacks its event")?,
        Some(previous_state.as_str()),
        &s.state,
        &response,
        derived.as_ref(),
    )?;
    let stored_version: i64 = tx.query_row(
        "SELECT schema_version FROM state WHERE singleton=1",
        [],
        |r| r.get(0),
    )?;
    ensure!(
        i64::try_from(s.schema_version)? >= stored_version,
        "record format cannot downgrade"
    );
    if i64::try_from(s.schema_version)? > stored_version {
        // Rebuild historical CHECK constraints transactionally. Keep the old
        // row intact until the final update; rollback preserves its marker/body.
        tx.execute_batch("ALTER TABLE state RENAME TO state_previous_format;
            CREATE TABLE state (singleton INTEGER PRIMARY KEY CHECK(singleton=1), schema_version INTEGER NOT NULL CHECK(schema_version IN (1,2,3,4,6,7,8,9,10,11,12,13,14,15,16,17,18)), revision INTEGER NOT NULL, body TEXT NOT NULL);
            INSERT INTO state SELECT * FROM state_previous_format;
            DROP TABLE state_previous_format;")?;
    }
    tx.execute(
        "UPDATE state SET schema_version=?,revision=?,body=? WHERE singleton=1 AND revision=?",
        params![
            i64::try_from(s.schema_version)?,
            i64::try_from(s.revision)?,
            serde_json::to_string(&s)?,
            i64::try_from(expected)?
        ],
    )?;
    tx.execute(
        "INSERT INTO operations VALUES(?,?,?,?)",
        params![
            key,
            fingerprint,
            serde_json::to_string(&response)?,
            i64::try_from(s.revision)?
        ],
    )?;
    fault("before-commit")?;
    tx.commit()?;
    fault("after-commit")?;
    Ok(response)
}

#[cfg(test)]
mod status_operations_tests {
    use super::next_permitted_operations;

    #[test]
    fn opt_in_hides_only_unavailable_operations() {
        for state in ["prepared", "active", "blocked"] {
            let mut ordinary = next_permitted_operations(state, false);
            assert!(ordinary.contains(&"assignment handoff"));
            assert!(ordinary.contains(&"task extend-review"));
            ordinary.retain(|operation| {
                !matches!(*operation, "assignment handoff" | "task extend-review")
            });
            assert_eq!(next_permitted_operations(state, true), ordinary);
        }
    }

    #[test]
    fn terminal_status_shows_only_terminal_operations() {
        let terminal = ["task show", "task export", "task check", "task reconcile"];
        for state in ["completed", "cancelled"] {
            assert_eq!(next_permitted_operations(state, false), terminal);
            assert_eq!(next_permitted_operations(state, true), terminal);
        }
    }
}
