//! Verification for the experimental FreeHand CLI reviewer and writer.
//!
//! The host launches one fresh headless `freehand --json -p -` process with
//! its existing authentication and retains stdout. This module only checks
//! host-supplied bytes: it launches nothing, manages no sandbox and reads no
//! credentials. A passing check is not filesystem isolation or provider
//! attestation. Reviewers must report no tool activity; writers may use
//! host-controlled tools, which FreeHand 0.1.5 reports as one `tool_start`
//! and one `tool_end` event per counted call, including rejected calls.
use crate::{
    Assignment, AssignmentSpec, Citable, Disposition, Event, Evidence, FreeHandWriterCompletion,
    HandoffSpec, Packet, PacketSpec, Receipt, Review, ReviewEligibility, ReviewSpec, ReviewTarget,
    State, TaskSpec, UnavailableWriter, agy_review, check_continuation_session,
    check_evidence_shape, check_finding_ids, check_import_command, check_interrupted_original,
    check_new_findings, check_review_structure, check_single_writer, check_verdict_findings,
    finding_identity, freehand_writer_route, freehand_writer_task, launch_deadline,
    operation_fingerprint, profile, storage::*, validate_observation_transition, writer_in_flight,
};
use anyhow::{Context, Result, ensure};
use rusqlite::Transaction;
use serde::Deserialize;
use serde_json::{Value, json};
use std::{
    collections::{BTreeMap, BTreeSet, VecDeque},
    fs,
    os::unix::fs::PermissionsExt,
    path::{Component, Path, PathBuf},
};

/// Record format that fences FreeHand tasks from engines without this check.
pub const RECORD_FORMAT: u64 = 8;
/// Record format that fences tasks where a FreeHand writer could become active
/// from reviewer-only engines, which would accept a bare writer completion.
pub const WRITER_RECORD_FORMAT: u64 = 9;
pub const SUPPORTED_VERSION: &str = "0.1.5";
pub const MODE: &str = "freehand-terminal-v1";
pub const WRITER_MODE: &str = "freehand-writer-terminal-v1";
const EVIDENCE_LIMIT: u64 = 8 * 1024 * 1024;
const EVENT_LIMIT: usize = 100_000;
const EVIDENCE_SCOPE: &str = "Offline check of host-supplied FreeHand 0.1.5 stdout events, the \
    terminal result bytes and the host-recorded exit code. It shows one fresh, unresumed session \
    reporting this exact model and zero tool calls. It is not filesystem isolation, sandboxing, \
    provider attestation, runtime effort evidence or authenticated delivery.";
const WRITER_EVIDENCE_SCOPE: &str = "Offline check of host-supplied FreeHand 0.1.5 stdout events, \
    the terminal summary bytes and the host-recorded exit code. It shows one fresh, unresumed \
    session reporting this exact model, balanced tool_start/tool_end events matching the reported \
    tool call count, and a report bound to this assignment, packet and artifact. It does not show \
    which files changed, that checks ran, filesystem isolation, sandboxing, provider attestation, \
    runtime effort or authenticated delivery; the host verifies source changes separately.";

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Import {
    pub result: PathBuf,
    pub events: PathBuf,
    #[serde(default)]
    pub artifact_reference: bool,
    #[serde(default)]
    pub packet_reference: bool,
}

#[derive(Default)]
pub(crate) struct ReviewReferences {
    artifact: bool,
    packet: Option<String>,
}

impl Import {
    pub(crate) fn references(&self, packet: &str) -> ReviewReferences {
        ReviewReferences {
            artifact: self.artifact_reference,
            packet: self.packet_reference.then(|| packet.to_owned()),
        }
    }
}

impl ReviewReferences {
    fn enabled(&self) -> bool {
        self.artifact || self.packet.is_some()
    }
}

/// Resolve explicitly enabled references. The packet token must match the
/// prefix of the packet owned by the registered output. The other identity
/// checks still run, and the raw terminal and stream are retained separately.
/// `named` applies the rule of an engine with finding identity, which live
/// import and the replay of every import that commits that agreement share:
/// a review of either schema uses named objects throughout
/// (`finding_identity::check_objects`). Replay of an earlier engine's import
/// passes `false` and reads a positional schema 1 review as that engine did.
/// A schema 2 review always requires named objects.
pub(crate) fn parse_review(
    raw: &[u8],
    references: &ReviewReferences,
    named: bool,
) -> Result<ReviewSpec> {
    let mut review: ReviewSpec = parse(raw)?;
    if named || review.schema_version == finding_identity::REVIEW_SCHEMA {
        finding_identity::check_objects(&parse(raw)?)?;
    }
    if let Some(packet) = references.packet.as_ref().filter(|packet| {
        packet
            .get(..16)
            .is_some_and(|prefix| review.packet.strip_prefix("packet-") == Some(prefix))
    }) {
        review.packet.clone_from(packet);
    }
    if references.artifact {
        for entry in &mut review.verification {
            if entry.object == "reviewed-artifact" {
                entry.object.clone_from(&review.artifact);
            }
        }
    }
    Ok(review)
}

/// The inputs with which one import's review is parsed (`parse_review`): its
/// enabled references and whether its engine required named objects.
#[derive(Clone, Copy)]
struct ReviewParse<'a> {
    references: &'a ReviewReferences,
    named: bool,
}

impl ReviewParse<'_> {
    fn parse(&self, raw: &[u8]) -> Result<ReviewSpec> {
        parse_review(raw, self.references, self.named)
    }
}

pub fn selected(assignment: &Assignment) -> bool {
    assignment.requested.transport == profile::FREEHAND_TRANSPORT
}

pub fn selected_writer(assignment: &Assignment) -> bool {
    selected(assignment) && assignment.spec.role == "writer"
}

/// Bounded read of a regular file inside this task's private `host/` folder.
pub fn private_read(root: &Path, path: &Path) -> Result<Vec<u8>> {
    let host = root
        .parent()
        .context("record has no task directory")?
        .join("host");
    let relative_path = path
        .strip_prefix(&host)
        .context("FreeHand evidence must be in task host/")?;
    relative(
        relative_path
            .to_str()
            .context("FreeHand evidence path must be UTF-8")?,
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

fn tool_marker(event: &Value) -> bool {
    let tool = |text: &str| text.to_ascii_lowercase().contains("tool");
    event["type"].as_str().is_some_and(tool)
        || event
            .as_object()
            .is_some_and(|fields| fields.keys().any(|key| tool(key)))
}

fn reported_tool_calls(event: &Value) -> Option<&Value> {
    event.get("usage").and_then(|usage| usage.get("tool_calls"))
}

fn tool_activity(event: &Value) -> bool {
    tool_marker(event) || reported_tool_calls(event).is_some_and(|calls| calls.as_u64() != Some(0))
}

pub struct Terminal {
    pub id: String,
    pub path: String,
    pub summary: String,
    pub events: usize,
    pub tool_calls: u64,
}

/// Validate a complete FreeHand 0.1.5 reviewer stream with no tool activity.
pub fn check_stream(raw: &[u8], model: &str) -> Result<Terminal> {
    check_role_stream(raw, model, false)
}

/// Validate a complete FreeHand 0.1.5 NDJSON stream. Errors never quote
/// event contents. Writers may report tool calls; reviewers may not.
fn check_role_stream(raw: &[u8], model: &str, writer: bool) -> Result<Terminal> {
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
    ensure!(
        !tool_activity(first),
        "FreeHand opening session reports unexpected tool activity"
    );
    let last = &events[events.len() - 1];
    let (mut starts, mut ends) = (0u64, 0u64);
    for event in &events[1..events.len() - 1] {
        ensure!(
            !matches!(event["type"].as_str(), Some("session" | "result")),
            "FreeHand stream contains another session or result"
        );
        if writer {
            // Count only the documented tool events; another tool event type
            // would make the reported call count unverifiable.
            match event["type"].as_str() {
                Some("tool_start") => starts += 1,
                Some("tool_end") => {
                    ends += 1;
                    ensure!(
                        ends <= starts,
                        "FreeHand writer tool_end precedes its tool_start"
                    );
                }
                _ => ensure!(
                    !tool_marker(event),
                    "FreeHand writer stream contains an unrecognized tool event or field"
                ),
            }
            ensure!(
                reported_tool_calls(event).is_none_or(|calls| calls.as_u64() == Some(starts)),
                "FreeHand writer intermediate tool count contradicts the observed tool calls"
            );
        } else {
            ensure!(
                !tool_activity(event),
                "FreeHand stream contains tool activity"
            );
        }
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
        !tool_marker(last),
        "FreeHand terminal result contains an unexpected tool field"
    );
    ensure!(
        last["session"] == path,
        "FreeHand result does not match the initial session"
    );
    ensure!(
        last["model"] == model,
        "FreeHand result does not report the exact requested model"
    );
    let tool_calls = last["usage"]["tool_calls"].as_u64();
    if writer {
        ensure!(
            tool_calls == Some(starts) && starts == ends,
            "FreeHand writer tool events do not match the reported tool call count"
        );
    } else {
        ensure!(
            tool_calls == Some(0),
            "FreeHand result reports tool calls or lacks tool usage"
        );
    }
    let summary = last["summary"]
        .as_str()
        .filter(|summary| !summary.trim().is_empty())
        .context("FreeHand result lacks a summary")?;
    Ok(Terminal {
        id: id.to_owned(),
        path: path.to_owned(),
        summary: summary.to_owned(),
        events: events.len(),
        tool_calls: starts,
    })
}

/// What a FreeHand review import requires of its reviewer's stage before the
/// stream is read, whatever the review outcome: no review already accepted
/// for the assignment, and a review packet sealed on the current artifact.
/// Live import checks this before anything is retained, so retained replay
/// applies it to accepted, incomplete and rejected dispositions alike.
pub fn check_stage(
    accepted: bool,
    packet: Option<&PacketSpec>,
    current_artifact: Option<&str>,
) -> Result<()> {
    ensure!(!accepted, "assignment already has valid review");
    let packet = packet.context("unknown packet")?;
    ensure!(
        packet.purpose == "review" && current_artifact == Some(packet.artifact.as_str()),
        "stale/mismatched artifact review refused"
    );
    Ok(())
}

/// Bind one completed FreeHand reviewer to its exact terminal result. Live
/// import reads the reviewer from the cached assignment that owns the
/// registered output; retained replay reads the same facts from committed
/// history at the import revision and requires the retained evidence to equal
/// this derivation.
pub fn verify(
    paths: &Import,
    reviewer: &ReviewTarget<'_>,
    terminal: &[u8],
    events: &[u8],
) -> Result<Value> {
    ensure!(
        reviewer.freehand() && reviewer.role == "reviewer",
        "review import-freehand requires a FreeHand reviewer assignment"
    );
    ensure!(
        paths.result == Path::new(reviewer.output_destination),
        "FreeHand import requires the registered output destination"
    );
    let receipt = reviewer
        .latest
        .context("FreeHand completion receipt missing")?;
    ensure!(
        reviewer.state == "completed"
            && receipt.state == "completed"
            && receipt.exit_code == Some(0),
        "completed FreeHand reviewer with observed exit code 0 required"
    );
    let invocation = receipt
        .invocation
        .as_deref()
        .context("FreeHand completion lacks its session ID")?;
    let stream = check_stream(events, &reviewer.requested.model)?;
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
        "assignment": reviewer.id,
        "invocation": invocation,
        "session_path": stream.path,
        "freehand_version": SUPPORTED_VERSION,
        "model": reviewer.requested.model,
        "interface_effort": receipt.interface_effort,
        "exit_code": 0,
        "tool_calls": 0,
        "event_count": stream.events,
        "events_sha256": hash(events),
        "review_sha256": hash(terminal),
        "evidence_limit": EVIDENCE_SCOPE
    }))
}

/// Exact identity lines that open a FreeHand writer's terminal report.
pub fn writer_header(assignment: &str, packet: &str, artifact: &str) -> String {
    format!("Assignment: {assignment}\nPacket-SHA256: {packet}\nArtifact-SHA256: {artifact}\n")
}

/// Bind one completing FreeHand writer to its exact terminal report. Tool use
/// is accepted when the stream accounts for it; a zero-tool report is still
/// structurally valid. The host verifies source changes separately.
pub fn verify_writer(
    assignment: &Assignment,
    receipt: &Receipt,
    packet: &str,
    artifact: &str,
    terminal: &[u8],
    events: &[u8],
) -> Result<Value> {
    ensure!(
        selected_writer(assignment),
        "writer complete-freehand requires a FreeHand writer assignment"
    );
    ensure!(
        receipt.assignment == assignment.spec.id,
        "FreeHand writer receipt belongs to a different assignment"
    );
    ensure!(
        receipt.state == "completed" && receipt.exit_code == Some(0),
        "FreeHand writer completion requires a completed receipt with exit code 0"
    );
    let invocation = receipt
        .invocation
        .as_deref()
        .filter(|id| !id.trim().is_empty())
        .context("FreeHand writer completion lacks its session ID")?;
    let stream = check_role_stream(events, &assignment.requested.model, true)?;
    ensure!(
        stream.id == invocation,
        "FreeHand session does not match the recorded invocation"
    );
    ensure!(
        stream.summary.as_bytes() == terminal,
        "FreeHand writer result bytes do not match the terminal result summary"
    );
    let header = writer_header(&assignment.spec.id, packet, artifact);
    let report = stream
        .summary
        .strip_prefix(&header)
        .context("FreeHand writer report lacks its exact assignment, packet and artifact lines")?;
    ensure!(
        !report.trim().is_empty(),
        "FreeHand writer report is empty after its identity lines"
    );
    Ok(json!({
        "mode": WRITER_MODE,
        "assignment": assignment.spec.id,
        "packet": packet,
        "artifact": artifact,
        "invocation": invocation,
        "session_path": stream.path,
        "freehand_version": SUPPORTED_VERSION,
        "model": assignment.requested.model,
        "interface_effort": receipt.interface_effort,
        "exit_code": 0,
        "tool_calls": stream.tool_calls,
        "event_count": stream.events,
        "events_sha256": hash(events),
        "result_sha256": hash(terminal),
        "evidence_limit": WRITER_EVIDENCE_SCOPE
    }))
}

/// Resolve a FreeHand writer's packet against the stored sealed bytes. The
/// sealed body must be registered, pass storage verification and carry
/// exactly the cached writer-context specification. The registry keeps the
/// kind first assigned to identical bytes, so the kind label is not compared:
/// replay binds the same packet to its committed seal, which permits a body
/// first registered under another kind.
pub fn writer_packet<'a>(
    root: &Path,
    state: &'a State,
    assignment: &Assignment,
) -> Result<&'a Packet> {
    let packet = state
        .packets
        .iter()
        .find(|p| p.id == assignment.spec.packet)
        .context("FreeHand writer has no retained packet")?;
    ensure!(
        state.objects.contains_key(&packet.id),
        "FreeHand writer has no registered sealed packet"
    );
    let sealed: Value = parse(&object(root, &packet.id)?)?;
    ensure!(
        packet.spec.purpose == "writer_context"
            && sealed["packet"] == serde_json::to_value(&packet.spec)?,
        "FreeHand writer packet differs from its sealed source"
    );
    let artifact = state
        .artifacts
        .iter()
        .find(|a| a.id == packet.spec.artifact)
        .filter(|a| state.objects.contains_key(&a.id))
        .context("FreeHand writer packet lacks a registered artifact")?;
    let manifest: crate::snapshot::Manifest = parse(&object(root, &artifact.id)?)?;
    ensure!(
        encoded(&manifest)? == encoded(&artifact.manifest)?,
        "FreeHand writer artifact differs from its frozen manifest"
    );
    Ok(packet)
}

/// A FreeHand session with a writer has one assignment owner within the task.
pub fn verify_writer_session(
    state: &State,
    assignment: &Assignment,
    receipt: &Receipt,
) -> Result<()> {
    if let Some(invocation) = &receipt.invocation {
        ensure!(
            !state.assignments.iter().any(|other| {
                other.spec.id != assignment.spec.id
                    && (selected_writer(assignment) || selected_writer(other))
                    && other
                        .observations
                        .iter()
                        .any(|o| o.receipt.invocation.as_ref() == Some(invocation))
            }),
            "FreeHand writer session is already bound to another assignment"
        );
    }
    Ok(())
}

struct PreparedAssignment {
    spec: AssignmentSpec,
    requested: profile::Agent,
    handoff: Option<HandoffSpec>,
    launched: bool,
    state: String,
    observations: Vec<String>,
    last_invocation: Option<String>,
    /// The latest retained receipt, which a handoff and a review import read.
    latest: Option<Receipt>,
    /// Whether a retained receipt selected Antigravity chunking at launch.
    agy_chunks: bool,
}

impl PreparedAssignment {
    fn new(spec: AssignmentSpec, requested: profile::Agent, handoff: Option<HandoffSpec>) -> Self {
        Self {
            spec,
            requested,
            handoff,
            launched: false,
            state: "prepared".into(),
            observations: Vec::new(),
            last_invocation: None,
            latest: None,
            agy_chunks: false,
        }
    }

    fn observe(&mut self, receipt: Receipt, raw: String) -> Result<()> {
        validate_observation_transition(
            &self.state,
            self.launched,
            self.last_invocation.as_deref(),
            &receipt,
        )?;
        self.launched = true;
        self.state = receipt.state.clone();
        if receipt.invocation.is_some() {
            self.last_invocation = receipt.invocation.clone();
        }
        self.agy_chunks |= receipt.agy_chunks;
        self.latest = Some(receipt);
        self.observations.push(raw);
        Ok(())
    }

    /// This assignment as a review import reads it at the current revision.
    fn review_target(&self) -> ReviewTarget<'_> {
        ReviewTarget {
            id: &self.spec.id,
            role: &self.spec.role,
            state: &self.state,
            packet: &self.spec.packet,
            output_destination: &self.spec.output_destination,
            requested: &self.requested,
            continuation: self.handoff.is_some(),
            latest: self.latest.as_ref(),
            agy_chunks: self.agy_chunks,
        }
    }
}

/// Live writer fallback is available only while the task is active and every
/// assignment is a writer that is prepared or superseded without launch
/// intent. Both replay paths track that window through the same events.
#[derive(Default)]
struct PreflightWindow {
    active: bool,
    closed: bool,
}

impl PreflightWindow {
    /// Track the committed status changes that open or close fallback.
    fn status(&mut self, command: &str) {
        match command {
            "task activate" => self.active = true,
            "task block" | "task cancel" | "task complete" => self.active = false,
            _ => {}
        }
    }

    /// Launch intent, any later receipt, a handoff or reviewer preparation
    /// closes fallback for the rest of the task.
    fn close(&mut self) {
        self.closed = true;
    }

    fn check_advance(&self) -> Result<()> {
        ensure!(
            self.active && !self.closed,
            "retained writer fallback is only allowed before launch intent or reviewer preparation"
        );
        Ok(())
    }
}

/// Deadline basis of a handoff from an original whose committed launch
/// recorded its launch time and deadline.
pub const DEADLINE_FROM_LAUNCH: &str = "committed-launch";
/// Deadline basis of a handoff from an original launched by an older binary,
/// which recorded no launch time with that operation. The replacement inherits
/// no time beyond the handoff.
pub const DEADLINE_CAPPED_AT_HANDOFF: &str = "capped-at-handoff";
const STAGE_ERROR: &str = "cached artifact stage differs from its committed freeze results";
const PACKET_ERROR: &str =
    "cached packet differs from its sealed source or its committed seal order";
const LAUNCH_ERROR: &str = "cached launch time or deadline differs from its committed launch";
const REVIEWS_ERROR: &str = "cached reviews differ from their committed imports";
const CHUNK_REQUEST_ERROR: &str =
    "retained review import-chunked request is not a chunked import request";
const ABSENT_CITATION_ERROR: &str = "retained review cites an object that the final registry \
    lacks, although its import passed the cached registry citation check";

/// Stage, launch timing and accepted reviews derived in history order from
/// committed results and retained objects. Live handoff, preparation, review
/// import and dispatch read these fields from the cache, so the cache must
/// match them before any check or mutation is accepted.
#[derive(Default)]
struct CommittedRecord {
    /// Frozen artifacts in first-freeze order and the latest freeze.
    artifacts: Vec<String>,
    current_artifact: Option<String>,
    /// Sealed packets in seal order with their exact sealed specification.
    packets: Vec<(String, PacketSpec)>,
    /// Assignment ID -> launch time and deadline committed with its launch
    /// intent. Launches by older binaries recorded neither and are absent.
    launches: BTreeMap<String, (u64, u64)>,
    /// Accepted reviews in import order: review object and retained original.
    reviews: Vec<(String, Value)>,
    /// Review objects accepted for a continuation replacement. Each original
    /// was verified to name the replacement's completed invocation as its
    /// fresh session, which the cached review must keep.
    continuation_reviews: BTreeSet<String>,
    /// (Assignment ID, invocation) -> digest of the terminal stream that a
    /// committed FreeHand review import verified, whatever its review outcome.
    streams: BTreeMap<(String, String), String>,
    /// Objects registered by the operations replayed so far, derived from
    /// committed provenance alone: the creation profile, each retained event
    /// input, and the objects each committed result names, such as a frozen
    /// manifest and its references, a sealed packet, a preserved snapshot,
    /// review originals and transport evidence. The final registry is never
    /// read here, since it also holds every later registration and any
    /// object that no committed result links. Live review validation with
    /// strict citations reads this set through `Verified::registered`.
    registered: BTreeSet<String>,
    /// Objects that, in a record before format 9, the verification entries of
    /// a successful (accepted or incomplete) plain, FreeHand or chunked
    /// import's exact retained original cite, when that original parses as
    /// the current review specification and passes the live review
    /// structure, including the evidence shape of every entry, and repeats no
    /// finding identity that an accepted review recorded before that import
    /// (an original that repeats one is refused, as live validation refused
    /// it before either disposition). Live import of
    /// every such variant applied the cached registry citation check to that
    /// original before either disposition: a chunked import before it
    /// registered anything, and a plain or FreeHand import after it registered
    /// only its own original and transport objects. Each cited object was
    /// therefore registered at that import's revision, even when the
    /// operation that registered it left no committed link. Registry writes
    /// only insert, so the object stays registered at every later revision
    /// and the final registry must hold it. Only objects that committed
    /// provenance and the import itself do not already register are added,
    /// and only after the import's transport, eligibility and disposition
    /// replay, never from the final registry alone or a failed import. An
    /// older original that the current specification cannot read, or that
    /// fails the live structure, proves nothing. Read only by
    /// `registration`, for a later legacy rejection; it is not a provenance
    /// registration, so it never joins `registered` and a format 9 record
    /// never adds to it.
    legacy_cited: BTreeSet<String>,
    /// Finding identities of the accepted reviews, read from each retained
    /// original as live import added them to the record's findings.
    findings: BTreeSet<String>,
    /// Qualified keys of the same findings, each derived from the assignment
    /// its accepted original names and the finding's local ID. A review under
    /// finding identity may name only these in `prior_refs`, and a retained
    /// disposition by qualified key must name one.
    finding_keys: BTreeSet<String>,
    /// The same findings in record order, each with the latest retained
    /// decision that selected it. The cached findings must be exactly these:
    /// live import, disposition lookup and completion blockers read them.
    recorded: Vec<RecordedFinding>,
    /// Review objects of accepted originals that declare finding identity
    /// and whose import committed that agreement. The cached review and
    /// findings of each must equal its original, so a qualified key selects
    /// what the reviewer reported. The first one fences the record from
    /// every engine without finding identity.
    identity_reviews: BTreeSet<String>,
    /// Originals of retained rejections, in a record before format 9, that
    /// replay preserved without confirming: every rule replay can decide
    /// passes, and at least one cited object has unresolved registration
    /// (see `Registration`): neither committed provenance nor an earlier
    /// successful citation established it by the rejection's revision. Live import may have refused such a review for
    /// that citation or accepted it; the record does not retain which. This
    /// list is the explicit limit of rejection verification for that format.
    /// A format 9 record never adds to it.
    unresolved_rejections: Vec<String>,
}

/// One finding that an accepted review added to the record, read from its
/// retained original as live import appended it to the cached findings.
struct RecordedFinding {
    /// Review object whose accepted original reported the finding.
    review: String,
    /// Its ID as that original wrote it: task-wide under the legacy
    /// contract, local to the review under finding identity.
    local: String,
    /// Its qualified key, derived from the assignment the original names.
    key: Option<String>,
    /// The whole finding, for an original under finding identity.
    reported: Option<Value>,
    /// The latest retained decision that selected this finding.
    decision: Option<Value>,
}

/// Whether one object that a retained rejection in a record before format 9
/// cites was registered when its import ran. Live import of those formats
/// read the cached registry, which keeps no registration revision. Registry
/// writes only insert, so an object absent from the final registry was absent
/// at every earlier revision; presence in the final registry does not prove
/// presence at an earlier import. For the same reason, an object that the
/// citation check of an earlier successful import proved registered stays
/// registered at every later revision.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Registration {
    /// Committed provenance registered it by this revision, this import
    /// registered it before live validation ran, or the citation check of an
    /// earlier successful import in the same record proved it registered
    /// (`CommittedRecord::legacy_cited`).
    Known,
    /// The final registry lacks it, so live import could not cite it.
    Absent,
    /// The final registry holds it, but neither committed provenance nor an
    /// earlier successful citation established it by this revision.
    /// A historical incomplete chunked import, for example, registered its
    /// transport evidence without naming it, so the object may have been
    /// registered then or only by a later operation.
    Unresolved,
}

/// How replay accounted for one retained rejected review.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Rejection {
    /// A live validation rule refused the review at its revision: a rule
    /// that reads no registration, or a citation that was not registered.
    Confirmed,
    /// Every rule that replay can decide passes, and the only open question
    /// is an unresolved citation in a record before format 9. The rejection
    /// is preserved but not confirmed.
    Unresolved,
}

/// Whether a retained review original carries a material finding. Historical
/// originals keep their recorded shape, so only the finding list is read. A
/// finding counts as material unless it records `"material": false`, and a
/// finding list of any unexpected shape counts as material.
fn material_findings(review: &Value) -> bool {
    match &review["findings"] {
        Value::Null => false,
        Value::Array(findings) => findings.iter().any(|finding| finding["material"] != false),
        _ => true,
    }
}

/// Bind one cached review to its committed import. A format 9 record caches
/// the complete normalized original. An earlier record compares the fields
/// that decide eligibility, so its originals keep their recorded shapes; that
/// comparison leaves the cached finding list unbound. The cached
/// specification of every format must therefore satisfy the live verdict rule
/// itself, as its retained original does: a cached pass carries no material
/// finding.
///
/// The original of a `continuation` review was verified to name its
/// replacement's completed invocation as its fresh session. An earlier record
/// therefore also compares that field for a continuation review, so the cache
/// cannot name another session. An ordinary historical review keeps whatever
/// session observation its original recorded, including none, and its cached
/// session stays unbound.
fn check_cached_review(
    cached: &Review,
    id: &str,
    original: &Value,
    full: bool,
    continuation: bool,
) -> Result<()> {
    let spec = serde_json::to_value(&cached.spec)?;
    let same = if full {
        spec == *original
    } else {
        ["assignment", "artifact", "packet", "verdict"]
            .into_iter()
            .all(|field| spec[field] == original[field])
    };
    ensure!(cached.id == id && same, REVIEWS_ERROR);
    ensure!(
        full || !continuation
            || (original["fresh_session"].is_string()
                && spec["fresh_session"] == original["fresh_session"]),
        "cached continuation review fresh_session differs from its verified original"
    );
    check_verdict_findings(
        &cached.spec.verdict,
        cached.spec.findings.iter().any(|finding| finding.material),
    )
    .map_err(|e| anyhow::anyhow!("cached review differs from the live verdict rule: {e}"))
}

/// Registered objects of one record, read through exact committed references.
struct Retained<'a> {
    root: &'a Path,
    objects: &'a BTreeMap<String, String>,
}

impl Retained<'_> {
    /// Bytes of an object that a committed reference names. The object must be
    /// registered and its stored bytes must hash to its ID. The registry kind
    /// is not compared: a digest keeps the kind of its first registration, so
    /// identical bytes registered earlier for another purpose stay readable.
    fn read(&self, id: &str, missing: &'static str) -> Result<Vec<u8>> {
        ensure!(self.objects.contains_key(id), missing);
        object(self.root, id)
    }
}

/// One committed review import: its command, its exact retained request and
/// the result its operation committed.
struct CommittedImport<'a> {
    command: &'a str,
    request: &'a [u8],
    result: &'a Value,
}

/// What one committed review import recorded for its result. Live import
/// commits exactly these three dispositions, so replay decodes the committed
/// value exhaustively and reads nothing from a result that names any other.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum ImportOutcome {
    /// A valid review joined the accepted reviews.
    Accepted,
    /// A valid blocked review moved its reviewer to blocked.
    Incomplete,
    /// The result was retained as an invalid attempt and changed nothing else.
    Rejected,
}

impl ImportOutcome {
    /// Decode the disposition a committed import result records, for its
    /// command. A missing or unknown disposition is refused. So is a rejected
    /// chunked import: live `review import-chunked` validates the review and
    /// its transport before it retains anything and fails without committing
    /// otherwise, so it commits only an accepted or an incomplete review. A
    /// plain or FreeHand import retains a rejected result.
    fn decode(command: &str, result: &Value) -> Result<Self> {
        let outcome = match &result["validation"] {
            Value::String(validation) => match validation.as_str() {
                "valid_structure_only" => Self::Accepted,
                "incomplete" => Self::Incomplete,
                "rejected" => Self::Rejected,
                _ => anyhow::bail!("retained {command} records an unknown review disposition"),
            },
            _ => anyhow::bail!("retained {command} lacks its review disposition"),
        };
        ensure!(
            command != "review import-chunked" || outcome != Self::Rejected,
            "retained review import-chunked records a rejected disposition, which a chunked \
             import never commits"
        );
        Ok(outcome)
    }

    /// The result field that names the retained original, and the error for
    /// a result that lacks it. Every import variant commits its original: an
    /// accepted review as `review`, an incomplete or rejected one as
    /// `original`.
    fn original(self) -> (&'static str, &'static str) {
        match self {
            Self::Accepted => ("review", "retained accepted review lacks its result object"),
            Self::Incomplete => (
                "original",
                "retained blocked review lacks its result object",
            ),
            Self::Rejected => (
                "original",
                "retained rejected review lacks its result object",
            ),
        }
    }
}

/// Transport evidence of one committed FreeHand review import, verified
/// against its exact stored bytes, its stream and its reviewer.
struct FreeHandTransport {
    /// Registered evidence object, the exact bytes live import encoded.
    evidence: String,
    /// Registered terminal stream object, named by the stream digest.
    events: String,
    /// The completed session that the stream records.
    invocation: String,
}

/// What chunked replay verified for one accepted or incomplete chunked import.
struct ChunkedReplay {
    /// Every verification entry of the retained original, parsed in the
    /// current entry shape and held to the live evidence shape, position
    /// witnesses included.
    verification: Vec<Evidence>,
    /// The transport evidence object the result names, verified against its
    /// exact stored bytes; a historical incomplete result names none.
    evidence: Option<String>,
}

/// The retained original of an accepted or incomplete import.
struct RetainedReview<'a> {
    /// Object ID of the original, which names an accepted review.
    id: &'a str,
    /// The assignment the original names.
    assignment: String,
    /// The original in its recorded shape, or normalized when typed.
    original: Value,
    /// The original as the current specification, for a format 9 record.
    spec: Option<ReviewSpec>,
}

fn target<'t, 'a>(targets: &'t [ReviewTarget<'a>], id: &str) -> Option<&'t ReviewTarget<'a>> {
    targets.iter().find(|target| target.id == id)
}

/// The one assignment whose registered output destination is the imported
/// result path. Live FreeHand import resolves its reviewer this way before it
/// reads anything the terminal output claims, and retained replay resolves the
/// same owner from the committed request and the assignments prepared by that
/// revision.
pub fn output_owner<'t, 'a>(
    targets: &'t [ReviewTarget<'a>],
    result: &Path,
) -> Result<&'t ReviewTarget<'a>> {
    let mut owners = targets
        .iter()
        .filter(|target| Path::new(target.output_destination) == result);
    let owner = owners
        .next()
        .context("FreeHand import requires a registered output destination")?;
    ensure!(
        owners.next().is_none(),
        "FreeHand result matches more than one registered output destination"
    );
    Ok(owner)
}

/// FreeHand review evidence without its scope note. The note is descriptive
/// wording that an engine revision may reword; every field that the stream,
/// the receipt or the terminal result decides is compared.
fn measured(evidence: &Value) -> Value {
    let mut measured = evidence.clone();
    if let Some(fields) = measured.as_object_mut() {
        fields.remove("evidence_limit");
    }
    measured
}

impl CommittedRecord {
    /// Record one object as registered from this revision on.
    fn register(&mut self, id: &str) {
        self.registered.insert(id.to_owned());
    }

    /// A captured snapshot registers its manifest and every object that the
    /// manifest references. A manifest that cannot be read registers only
    /// its own ID here; the stage and handoff checks report that defect.
    fn register_snapshot(&mut self, root: &Path, id: &str) {
        self.register(id);
        if let Ok(manifest) =
            object(root, id).and_then(|raw| parse::<crate::snapshot::Manifest>(&raw))
        {
            let references = manifest.references();
            self.registered
                .extend(references.into_iter().map(str::to_owned));
        }
    }

    /// Objects that a committed FreeHand writer completion or commit
    /// acceptance names in its result. Other checks bind those references;
    /// an unreadable result registers nothing here, so the committed history
    /// check reports it.
    fn register_result(&mut self, snapshot: &Transaction<'_>, event: &Event) {
        let Ok(result) = committed_result(snapshot, event) else {
            return;
        };
        let evidence = &result["freehand_writer_evidence"];
        let named = match event.command.as_str() {
            "writer complete-freehand" => vec![
                &result["freehand_writer_evidence_object"],
                &evidence["receipt_object"],
                &evidence["result_object"],
                &evidence["events_object"],
            ],
            "task accept-commit" => vec![
                &result["commit_acceptance"],
                &result["binding"]["manifest"]["status"],
            ],
            _ => Vec::new(),
        };
        for id in named.into_iter().filter_map(Value::as_str) {
            self.register(id);
        }
    }

    fn freeze(&mut self, root: &Path, snapshot: &Transaction<'_>, event: &Event) -> Result<()> {
        let result = committed_result(snapshot, event)?;
        let id = result["artifact"]
            .as_str()
            .context("retained artifact freeze lacks its committed artifact")?
            .to_owned();
        self.register_snapshot(root, &id);
        if !self.artifacts.contains(&id) {
            self.artifacts.push(id.clone());
        }
        self.current_artifact = Some(id);
        Ok(())
    }

    /// The committed packet must be a registered, hash-verified sealed body
    /// whose specification is exactly the retained request. The kind label is
    /// not compared, so historical registrations stay readable.
    fn seal(
        &mut self,
        root: &Path,
        state: &State,
        snapshot: &Transaction<'_>,
        event: &Event,
        request: &[u8],
    ) -> Result<()> {
        let result = committed_result(snapshot, event)?;
        let id = result["packet"]
            .as_str()
            .context("retained packet seal lacks its committed packet")?
            .to_owned();
        ensure!(
            state.objects.contains_key(&id),
            "retained packet seal lacks its registered sealed body"
        );
        let requested: PacketSpec = parse(request)?;
        let mut body: Value = parse(&object(root, &id)?)?;
        let sealed: PacketSpec = serde_json::from_value(body["packet"].take())
            .context("sealed packet body lacks its specification")?;
        ensure!(
            encoded(&sealed)? == encoded(&requested)?,
            "retained packet seal differs from its sealed specification"
        );
        crate::agy_writer::check_review_artifact(state, root, &sealed, Some(event.revision))?;
        self.register(&id);
        self.packets.push((id, sealed));
        Ok(())
    }

    /// Launch time and deadline committed with a launch intent. An original's
    /// deadline derives from the creation role bounds; a replacement retains
    /// the deadline inherited through its committed handoff. The two fields
    /// are committed as a pair: a response with only one of them is neither
    /// the current shape nor the one older binaries committed.
    fn launch(
        &mut self,
        snapshot: &Transaction<'_>,
        event: &Event,
        profile: &profile::Profile,
        spec: &AssignmentSpec,
        inherited: Option<u64>,
    ) -> Result<()> {
        let result = committed_result(snapshot, event)?;
        let (at, deadline) = match (result.get("launch_at"), result.get("deadline")) {
            // Older binaries committed neither field; the cached values stay
            // readable but are not trusted as exact.
            (None, None) => return Ok(()),
            // A present field is validated even when its value is malformed.
            (Some(at), Some(deadline)) => (
                at.as_u64()
                    .context("retained launch has an invalid committed launch time")?,
                deadline
                    .as_u64()
                    .context("retained launch has an invalid committed deadline")?,
            ),
            _ => anyhow::bail!("retained launch commits only one of its launch time and deadline"),
        };
        let derived = match inherited {
            Some(inherited) => inherited,
            None => launch_deadline(profile, &spec.role, at)?,
        };
        ensure!(
            deadline == derived,
            "committed launch deadline differs from its role bounds or inherited deadline"
        );
        ensure!(
            self.launches
                .insert(spec.id.clone(), (at, deadline))
                .is_none(),
            "retained assignment records a second committed launch"
        );
        Ok(())
    }

    /// A retained handoff continues the sealed stage at its revision, never
    /// replaces an accepted review, and inherits the original's committed
    /// deadline when its launch recorded one.
    fn handoff(&self, handoff: &HandoffSpec, binding: &CommittedHandoff) -> Result<()> {
        let (latest, spec) = self
            .packets
            .last()
            .context("retained continuation precedes every sealed packet")?;
        ensure!(
            *latest == handoff.packet
                && self.current_artifact.as_deref() == Some(spec.artifact.as_str()),
            "retained continuation differs from the sealed stage at its revision"
        );
        ensure!(
            !self.accepted(&handoff.assignment),
            "retained continuation replaces an accepted review"
        );
        match (
            self.launches.get(&handoff.assignment),
            binding.basis.as_deref(),
        ) {
            // An older binary may have handed off an original launched by this
            // one; its committed deadline must still equal the exact deadline.
            (Some((_, deadline)), None | Some(DEADLINE_FROM_LAUNCH)) => ensure!(
                binding.deadline == *deadline,
                "retained handoff deadline differs from its original's committed launch"
            ),
            (None, Some(DEADLINE_CAPPED_AT_HANDOFF)) => ensure!(
                binding.handoff_at.is_some_and(|at| binding.deadline <= at),
                "retained handoff deadline exceeds its committed handoff time"
            ),
            // A genuine committed handoff by an older binary keeps its result.
            (None, None) => {}
            _ => anyhow::bail!(
                "retained handoff deadline basis differs from its original's committed launch"
            ),
        }
        Ok(())
    }

    /// Whether a review was accepted for this assignment by this revision.
    fn accepted(&self, assignment: &str) -> bool {
        self.reviews
            .iter()
            .any(|(_, review)| review["assignment"] == assignment)
    }

    /// Live observe refuses every receipt for an assignment whose valid review
    /// was already imported, including a reconciled one. Both replay paths
    /// apply that rule to each retained observation, with the reviews
    /// accepted by the observation's revision.
    fn observation(&self, assignment: &str) -> Result<()> {
        ensure!(
            !self.accepted(assignment),
            "retained observation follows an accepted review of its assignment; \
             valid result already imported"
        );
        Ok(())
    }

    /// The live eligibility rule for one retained review at this revision,
    /// whether its import accepted it or recorded it as incomplete. The
    /// target is the reviewer the review names, as replayed up to this
    /// revision. A continuation review must also name that reviewer's
    /// completed invocation as its fresh session, as live validation requires
    /// before either disposition.
    fn eligible(&self, review: &Value, target: Option<&ReviewTarget<'_>>) -> Result<()> {
        let field = |name: &str| {
            review[name]
                .as_str()
                .with_context(|| format!("review lacks its {name}"))
        };
        let target = target.context("unknown assignment")?;
        let review_packet = field("packet")?;
        ReviewEligibility {
            role: target.role,
            state: target.state,
            assignment_packet: target.packet,
            review_packet,
            review_artifact: field("artifact")?,
            sealed_artifact: self
                .packets
                .iter()
                .find(|(id, _)| id.as_str() == review_packet)
                .map(|(_, spec)| spec.artifact.as_str()),
            current_artifact: self.current_artifact.as_deref(),
            accepted: self.accepted(field("assignment")?),
        }
        .check()?;
        // Only a continuation review's session observation is read, so
        // historical originals of ordinary assignments keep their shape.
        check_continuation_session(
            target.continuation,
            target.latest_invocation(),
            review["fresh_session"].as_str(),
        )
    }

    /// Accept one valid review if live import would have accepted it at this
    /// revision: a passing or changes-required verdict, a completed reviewer on
    /// the current packet's artifact, no earlier accepted review for the
    /// assignment, a continuation review that names its completed invocation,
    /// and no material finding under a passing verdict.
    fn accept_review(
        &mut self,
        id: &str,
        review: Value,
        assignment: Option<&ReviewTarget<'_>>,
    ) -> Result<()> {
        // Live import of every variant records a blocked verdict as
        // incomplete: it adds no review and moves its reviewer to blocked. An
        // accepted disposition therefore never carries a blocked original.
        // Checked before the review list or any reviewer state changes.
        let verdict = review["verdict"].as_str().unwrap_or_default();
        ensure!(
            verdict == "pass" || verdict == "changes_required",
            "accepted review requires a review verdict of pass or changes_required"
        );
        self.eligible(&review, assignment).map_err(|e| {
            anyhow::anyhow!("retained accepted review was not eligible at its revision: {e}")
        })?;
        // The retained original decides the verdict rule that live validation
        // applied before accepting it.
        check_verdict_findings(verdict, material_findings(&review)).map_err(|e| {
            anyhow::anyhow!("retained accepted review differs from the live verdict rule: {e}")
        })?;
        // Eligibility verified that a continuation review names its
        // replacement's completed invocation; the cached review keeps it.
        if assignment.is_some_and(|target| target.continuation) {
            self.continuation_reviews.insert(id.to_owned());
        }
        // Live import adds every finding of an accepted review to the
        // record, and later reviews may not repeat those identities.
        let identity = finding_identity::declared(&review);
        if let Value::Array(findings) = &review["findings"] {
            for finding in findings {
                let Some(local) = finding["id"].as_str() else {
                    continue;
                };
                self.findings.insert(local.to_owned());
                // The engine derives each key from the reviewing assignment.
                let key = review["assignment"]
                    .as_str()
                    .map(|assignment| finding_identity::key(assignment, local));
                self.finding_keys.extend(key.clone());
                self.recorded.push(RecordedFinding {
                    review: id.to_owned(),
                    local: local.to_owned(),
                    key,
                    reported: identity.then(|| finding.clone()),
                    decision: None,
                });
            }
        }
        if identity {
            self.identity_reviews.insert(id.to_owned());
        }
        self.reviews.push((id.to_owned(), review));
        Ok(())
    }

    /// Replay one retained disposition onto the finding live resolution
    /// selected at its revision, from the findings accepted by then. The
    /// latest decision of each finding is what the cache must carry, so a
    /// decision cannot move or be copied to another finding.
    ///
    /// An engine with finding identity commits the qualified key it
    /// selected. The request must agree with it as live resolution required:
    /// a qualified lookup is that key, and a bare ID is the ID of that
    /// finding and of no other recorded one. Every earlier engine committed
    /// no key and took the first finding whose ID equals the lookup, slash
    /// or not; its IDs were unique across the task. That historical lookup
    /// replays unchanged, and only before the first accepted review under
    /// finding identity, since no such engine can open the fenced record.
    fn disposition(&mut self, request: &[u8], result: &Value) -> Result<()> {
        const UNKNOWN: &str = "retained disposition names no finding that an accepted review \
            recorded by its revision";
        let decision: Disposition = parse(request)?;
        let lookup = decision.finding.as_str();
        let selected = match result["finding"].as_str() {
            Some(key) => {
                let index = self
                    .recorded
                    .iter()
                    .position(|finding| finding.key.as_deref() == Some(key))
                    .context(UNKNOWN)?;
                let agrees = if finding_identity::qualified(lookup) {
                    lookup == key
                } else {
                    let same = self.recorded.iter().filter(|f| f.local == lookup);
                    self.recorded[index].local == lookup && same.count() == 1
                };
                ensure!(
                    agrees,
                    "retained disposition request does not select the finding its result names"
                );
                index
            }
            None => {
                ensure!(
                    self.identity_reviews.is_empty(),
                    "retained disposition follows the finding identity fence without the \
                     finding key its result commits"
                );
                self.recorded
                    .iter()
                    .position(|finding| finding.local == lookup)
                    .context(UNKNOWN)?
            }
        };
        self.recorded[selected].decision = Some(serde_json::to_value(&decision)?);
        Ok(())
    }

    /// The part of live review validation that reads the record at one
    /// revision: every verification object is registered, and no finding
    /// repeats the identity of a finding of an earlier accepted review.
    /// `pending` names what the import itself registered before live
    /// validation ran. Registration comes from committed provenance up to
    /// this revision, never from the final registry. Live validation of a
    /// format 9 review applies the same `Citable` rule to the registrations
    /// this replay derived for the whole history. A rejection in an earlier
    /// record is checked through `registration` instead.
    fn recorded(&self, spec: &ReviewSpec, pending: &[&str]) -> Result<()> {
        Citable::Provable {
            prior: &self.registered,
            pending,
        }
        .check(spec)?;
        self.new_findings(spec)
    }

    /// The live finding identity rule at this revision, shared with live
    /// validation (`check_new_findings`): no finding of `spec` repeats an
    /// identity that an accepted review added before this import. Incomplete
    /// and rejected imports add none, and the import being replayed has not
    /// added its own yet. Under finding identity the same call requires every
    /// prior reference to name a key recorded before this import.
    fn new_findings(&self, spec: &ReviewSpec) -> Result<()> {
        check_new_findings(
            spec,
            |id| self.findings.contains(id),
            |key| self.finding_keys.contains(key),
        )
    }

    /// How a cited object stood when a legacy import ran, from committed
    /// provenance by this revision, this import's pending objects, the
    /// citations that earlier successful imports proved and the final
    /// registry. Only records before format 9 ask: a format 9 review cites
    /// exactly what provenance proves, live and in replay.
    fn registration(
        &self,
        object: &str,
        pending: &[&str],
        history: &BTreeMap<String, String>,
    ) -> Registration {
        if self.registered.contains(object)
            || pending.contains(&object)
            || self.legacy_cited.contains(object)
        {
            Registration::Known
        } else if !history.contains_key(object) {
            Registration::Absent
        } else {
            Registration::Unresolved
        }
    }

    /// The membership that one successful import in a record before format
    /// 9 proves, read from `spec`, its exact retained original as the current
    /// review specification after the live review structure has passed. Live
    /// import applied the cached registry citation check to every
    /// verification entry before either disposition, with `pending` already
    /// registered. Returns the cited objects that neither committed
    /// provenance, `pending` nor an earlier proof establishes. Registry
    /// writes only insert, so a cited object that the final registry lacks
    /// contradicts the check that import passed and refuses it. Nothing
    /// changes here: the caller records the result only once the whole
    /// import has replayed.
    fn legacy_citations(
        &self,
        spec: &ReviewSpec,
        pending: &[&str],
        history: &BTreeMap<String, String>,
    ) -> Result<Vec<String>> {
        let mut proven = Vec::new();
        for evidence in &spec.verification {
            match self.registration(&evidence.object, pending, history) {
                Registration::Known => {}
                Registration::Absent => anyhow::bail!(ABSENT_CITATION_ERROR),
                Registration::Unresolved => proven.push(evidence.object.clone()),
            }
        }
        Ok(proven)
    }

    /// A retained rejection must agree with a live validation refusal at its
    /// revision. Live import retains the original, then parses it as the
    /// current review specification, requires a FreeHand review to name the
    /// owner of its registered output, and applies the eligibility,
    /// structure, continuation session, registration and finding identity
    /// rules. A review that passes every one of them was accepted or recorded
    /// as incomplete, never rejected. Bytes that do not parse, an unknown
    /// assignment, a mismatched FreeHand owner and every other failing rule
    /// keep the rejection, so older shapes that the current specification
    /// cannot read stay readable.
    ///
    /// `history` is `None` when live validation reads exactly the registrations
    /// replay derives, so the shared `recorded` rule decides it. For a legacy
    /// request with the cached registry rule it is the final registry: live import read the
    /// cached registry at its revision, which replay cannot reconstruct. A
    /// citation of a proven absent object confirms the rejection, as does
    /// any rule that reads no registration. A review that passes every other
    /// rule and cites only known objects is refused, as before; an object
    /// whose registration the citation check of an earlier successful import
    /// proved (`legacy_citations`) is known. A review that
    /// passes every other rule but cites an object of unresolved registration
    /// may have been refused for that citation or accepted, and the record
    /// does not retain which; replay preserves the historical rejection and
    /// reports it as `Rejection::Unresolved` rather than as confirmed. A
    /// rejection in that state is therefore not verified to be a genuine
    /// refusal.
    fn rejection(
        &self,
        raw: &[u8],
        owner: Option<&str>,
        targets: &[ReviewTarget<'_>],
        pending: &[&str],
        history: Option<&BTreeMap<String, String>>,
        parsing: ReviewParse<'_>,
    ) -> Result<Rejection> {
        // Every live rule except registration, which depends on the format.
        // `parsing.named` is the import's identity agreement (`parse_review`).
        let independent = || -> Result<ReviewSpec> {
            let spec = parsing.parse(raw)?;
            if let Some(owner) = owner {
                ensure!(
                    spec.assignment == owner,
                    "review assignment does not match the registered FreeHand output destination"
                );
            }
            check_review_structure(&spec)?;
            let review = serde_json::to_value(&spec)?;
            self.eligible(&review, target(targets, &spec.assignment))?;
            self.new_findings(&spec)?;
            Ok(spec)
        };
        let Ok(spec) = independent() else {
            return Ok(Rejection::Confirmed);
        };
        let unresolved = match history {
            // Format 9: the shared rule, exactly as live validation applies it.
            None => {
                if self.recorded(&spec, pending).is_err() {
                    return Ok(Rejection::Confirmed);
                }
                false
            }
            Some(history) => {
                let mut unresolved = false;
                for evidence in &spec.verification {
                    match self.registration(&evidence.object, pending, history) {
                        Registration::Known => {}
                        Registration::Absent => return Ok(Rejection::Confirmed),
                        Registration::Unresolved => unresolved = true,
                    }
                }
                unresolved
            }
        };
        ensure!(
            unresolved,
            "retained rejected review passes live validation at its revision; live import would \
             have accepted it or recorded it as incomplete"
        );
        Ok(Rejection::Unresolved)
    }

    /// Check one retained incomplete import against the rule live import
    /// applied before recording it: a blocked verdict, under the same
    /// eligibility as an accepted review. It adds no review. The caller moves
    /// the reviewer to blocked only after this passes, so an ineligible or
    /// differently judged original changes nothing.
    fn block_review(&self, review: &Value, assignment: Option<&ReviewTarget<'_>>) -> Result<()> {
        ensure!(
            review["verdict"] == "blocked",
            "retained incomplete review requires a blocked review verdict"
        );
        self.eligible(review, assignment).map_err(|e| {
            anyhow::anyhow!("retained blocked review differs from its completed reviewer: {e}")
        })
    }

    /// Replay one committed review import of any variant with the rules live
    /// import applied at its revision. `targets` are the assignments prepared
    /// by this revision, in their state before the import. Returns the
    /// reviewer that a valid incomplete review moves to blocked; the caller
    /// applies that change only after every check here has passed.
    ///
    /// The committed disposition is decoded exhaustively for its command: an
    /// accepted, incomplete or rejected plain or FreeHand import, and an
    /// accepted or incomplete chunked import. Every disposition names its
    /// registered, hash-verified original, and the original of a plain
    /// import in every disposition, including a rejected one, is the exact
    /// bytes of its committed request.
    ///
    /// The command must agree with the transport and packet of the reviewer
    /// that live import resolved before judging the review: the owner of the
    /// registered output for a FreeHand import, the reviewed assignment for a
    /// chunked import, and the assignment the request names for a plain
    /// import. This holds for every disposition, because live import refuses
    /// a mismatched command before it retains anything. An accepted or
    /// incomplete review then satisfies the live eligibility, continuation
    /// session and verdict rules, and in a format 9 record the live review
    /// structure and the rules that read the record: each verification
    /// object was registered by this revision and no finding identity repeats
    /// an earlier accepted review's. A rejected plain or FreeHand review must
    /// fail live validation under the same reviewer and record state, so an
    /// eligible valid review never replays as rejected. In a record before
    /// format 9, a rejection whose only open rule is a citation of unresolved
    /// registration is preserved unconfirmed and listed in
    /// `unresolved_rejections`; see `rejection`. Every FreeHand
    /// disposition binds the exact bytes of its transport evidence and its
    /// stream to the owner of its registered output before either object
    /// counts as registered by the import, and every chunked disposition
    /// binds its request, completed conversation and position witnesses, and
    /// the exact bytes of any transport evidence it names, to the reviewed
    /// assignment. An
    /// accepted chunked import must name that evidence. Current live import
    /// also names it for an incomplete one, while a historical incomplete
    /// result names none. Replay registers verified evidence from the
    /// import's revision on. Every chunked original must also satisfy the
    /// live evidence shape for every verification entry, ordinary entries and
    /// position witnesses alike. In a record before format 9, every object
    /// those verified chunked entries cite must also still be in the final
    /// registry, whatever the rest of the original's structure; that check
    /// only refuses. In a record before format 9, an accepted or incomplete
    /// import of any variant whose exact original parses as the current
    /// review specification and passes the live review structure must also
    /// repeat no finding identity that an accepted review recorded before
    /// this import, through the predicate live validation shares, and is
    /// refused otherwise before anything changes. Such an import then
    /// records, once it has replayed, the objects that original cites and
    /// nothing else already registers in `legacy_cited`; the final registry
    /// must hold them. Later legacy rejections read them as known
    /// registrations. See `legacy_citations`. An accepted or incomplete
    /// original without the identity agreement must name review schema 1
    /// when it names one, and a plain one that the current specification
    /// reads must pass the live review structure: every engine without
    /// finding identity applied both before either disposition.
    fn review_import(
        &mut self,
        retained: &Retained<'_>,
        import: &CommittedImport<'_>,
        typed: bool,
        targets: &[ReviewTarget<'_>],
    ) -> Result<Option<String>> {
        let outcome = ImportOutcome::decode(import.command, import.result)?;
        let (key, missing) = outcome.original();
        let id = import.result[key].as_str().context(missing)?;
        let raw = retained.read(id, missing)?;
        // Live plain import retains the exact bytes of its request as the
        // original, whatever it then decides: an accepted or incomplete
        // review, or a rejected input that may be malformed or may name no
        // prepared assignment. The reviewer whose transport decided the
        // command is therefore the one those bytes name, and a plain original
        // of any other bytes was never judged by that import.
        ensure!(
            import.command != "review import" || raw.as_slice() == import.request,
            "retained plain review original differs from its committed request"
        );
        // Read opt-ins and the packet from the committed output owner, even
        // when the terminal claims a different assignment or packet.
        let freehand: Option<Import> = if import.command == "review import-freehand" {
            Some(parse(import.request)?)
        } else {
            None
        };
        let freehand_owner = freehand
            .as_ref()
            .map(|paths| output_owner(targets, &paths.result))
            .transpose()?;
        let references = freehand
            .as_ref()
            .zip(freehand_owner)
            .map_or_else(ReviewReferences::default, |(paths, owner)| {
                paths.references(owner.packet)
            });
        let strict_citations = typed || references.packet.is_some();
        // Whether an engine with finding identity judged this import (see
        // below). It also required named objects in every review it parsed.
        let judged = finding_identity::judged(import.result);
        let mut review = None;
        if outcome != ImportOutcome::Rejected {
            // Format 9 originals and requests using the new reference parse
            // as the current specification. Earlier requests keep their
            // recorded shape for the eligibility, session and verdict rules.
            let (original, spec): (Value, _) = if typed || references.enabled() {
                let spec = parse_review(&raw, &references, judged)?;
                (serde_json::to_value(&spec)?, Some(spec))
            } else {
                let mut original: Value = parse(&raw)?;
                // An earlier engine read a positional review or entry as the
                // typed specification it cached, so its accepted findings and
                // fields are read from that representation. A shape that the
                // current specification cannot read keeps its recorded form.
                // Only the eleven legacy fields are a genuine earlier shape;
                // a normalized `prior_refs` is refused below.
                if !judged
                    && !finding_identity::named(&original)
                    && let Ok(spec) = parse_review(&raw, &references, false)
                {
                    original = serde_json::to_value(&spec)?;
                }
                (original, None)
            };
            let assignment = original["assignment"]
                .as_str()
                .unwrap_or_default()
                .to_owned();
            review = Some(RetainedReview {
                id,
                assignment,
                original,
                spec,
            });
        }
        // The original whose citations a successful import in a record
        // before format 9 can prove. Live import of every variant parsed the
        // original as the current review specification and applied the live
        // structure, including the evidence shape of every entry, before its
        // cached registry citation check. An older shape that the current
        // specification cannot read keeps its disposition but proves
        // nothing. One that it reads but that fails that structure proves
        // nothing either, and a plain import of it is refused below.
        let legacy: Option<ReviewSpec> = match &review {
            Some(_) if !strict_citations => parse_review(&raw, &references, judged).ok(),
            _ => None,
        };
        // The structure refusal of an original that the current
        // specification reads, which a plain import is held to below.
        let legacy_structure = legacy
            .as_ref()
            .and_then(|spec| check_review_structure(spec).err());
        let structured_legacy = legacy.as_ref().filter(|_| legacy_structure.is_none());
        // An engine with finding identity commits that agreement with every
        // import, and applied the current structure and identity rules
        // before it accepted or blocked an original that declares the
        // contract. Such an original is therefore held to them in every
        // record format, never kept as an unreadable older shape; the
        // identity rule itself runs with the citations below. Every engine
        // without the contract, back to the first, refused any review schema
        // other than 1 before either disposition, so an accepted or
        // incomplete original that declares the contract without that
        // agreement was never committed by any engine and is refused too.
        // The first accepted review under finding identity fences the record
        // (formats 10 and 11), and no engine without the contract can open
        // it. Every import after that fence was therefore committed with the
        // identity agreement, whatever its disposition.
        ensure!(
            judged || self.identity_reviews.is_empty(),
            "retained review import follows the finding identity fence without the identity \
             agreement its engine commits"
        );
        let identity = review
            .as_ref()
            .is_some_and(|review| finding_identity::declared(&review.original));
        ensure!(
            !identity || judged,
            "unsupported review schema: retained review declares finding identity without the \
             identity agreement its import commits"
        );
        // Every engine without finding identity read a review as the eleven
        // legacy fields and refused any other: a named `prior_refs`, null
        // included, as an unknown field, and a twelfth positional element as
        // trailing input. An accepted or incomplete original without the
        // agreement that carries the field, named or as normalized from a
        // positional review above, was therefore never committed by any
        // engine. It is refused here rather than kept as an older shape,
        // which would skip the legacy structure and the duplicate bare ID
        // rule. A rejection keeps replaying through `rejection`.
        ensure!(
            judged
                || review
                    .as_ref()
                    .is_none_or(|review| review.original.get("prior_refs").is_none()),
            "retained review without the identity agreement carries prior_refs, which every \
             engine without finding identity refused"
        );
        // Every engine without finding identity, back to the first, refused
        // a review schema other than 1 before either disposition, and schema
        // 2 needs the agreement (above). An accepted or incomplete original
        // without it that names another schema, 0 or 3 included, was never
        // committed, in its recorded or typed form alike. Nothing is inferred
        // for a recorded shape that names no schema.
        ensure!(
            judged
                || review.as_ref().is_none_or(|review| {
                    review
                        .original
                        .get("schema_version")
                        .is_none_or(|schema| *schema == json!(1))
                }),
            "unsupported review schema: retained review without the identity agreement names a \
             review schema other than 1, which every engine without finding identity refused"
        );
        // Live plain import of every engine, back to the first, parsed the
        // exact original as the eleven legacy fields and applied the review
        // structure before either disposition, then the task-wide bare ID
        // rule below. The structure has not changed for a legacy review
        // since then (only `prior_refs` was added, refused above), so an
        // accepted or incomplete plain original that the current
        // specification reads, named or positional, and that fails the
        // structure was never committed. It is refused rather than kept as
        // an older shape, which would skip the distinct finding IDs that the
        // structure requires and the task-wide rule. An original that the
        // current specification cannot read keeps its recorded shape.
        if import.command == "review import"
            && let Some(e) = &legacy_structure
        {
            anyhow::bail!("retained review differs from the live review structure: {e}");
        }
        // An engine with finding identity parsed every accepted or incomplete
        // original, of either review schema, as the current specification and
        // applied the live structure before that disposition. Such an import
        // is held to both here, whatever its schema, so a legacy original
        // that today's rules refuse, a `prior_refs` field or a positional
        // entry included, cannot replay as accepted. Only an import without
        // the agreement, which an earlier engine judged, keeps an older shape.
        ensure!(
            review.is_none()
                || !judged
                || structured_legacy.is_some()
                || review.as_ref().is_some_and(|review| review.spec.is_some()),
            "retained review under finding identity differs from the live review structure"
        );
        // A chunked request names exactly its result, sent stream and
        // received stream, as live import decodes it before reading anything.
        let chunks: Option<agy_review::Import> = if import.command == "review import-chunked" {
            Some(parse(import.request).context(CHUNK_REQUEST_ERROR)?)
        } else {
            None
        };
        let reviewer = match (&freehand, import.command) {
            (Some(_), _) => freehand_owner,
            (None, "review import-chunked") => review
                .as_ref()
                .and_then(|review| target(targets, &review.assignment)),
            (None, _) => {
                // Live import reads a plain request leniently and checks the
                // command only when the request names a known assignment.
                let request: Value = parse(import.request).unwrap_or(Value::Null);
                request["assignment"]
                    .as_str()
                    .and_then(|name| target(targets, name))
            }
        };
        if let Some(reviewer) = reviewer {
            let packet = self
                .packets
                .iter()
                .find(|(id, _)| id.as_str() == reviewer.packet)
                .map(|(_, spec)| spec);
            let chunked = match &freehand {
                // A FreeHand transport is never a chunked Antigravity one;
                // the stage check below reads the packet.
                Some(_) => false,
                None => reviewer.chunked(
                    &packet
                        .context("retained review import lacks its reviewer's sealed packet")?
                        .access_policy,
                ),
            };
            check_import_command(import.command, chunked, reviewer.freehand()).map_err(|e| {
                anyhow::anyhow!(
                    "retained {} differs from the transport of its reviewer at its revision: {e}",
                    import.command
                )
            })?;
            if freehand.is_some() {
                check_stage(
                    self.accepted(reviewer.id),
                    packet,
                    self.current_artifact.as_deref(),
                )
                .map_err(|e| {
                    anyhow::anyhow!(
                        "retained FreeHand review import was not eligible at its revision: {e}"
                    )
                })?;
            }
        }
        // Both dispositions of a chunked import bind its request to the
        // reviewed assignment, and the transport evidence its result names,
        // which an accepted result always names. Checked before the review
        // list or any reviewer state changes.
        let chunk_replay = match (&chunks, &review) {
            (Some(paths), Some(review)) => Some(self.chunked_import(
                retained,
                import.result,
                outcome,
                paths,
                reviewer,
                review,
            )?),
            _ => None,
        };
        // Live chunked prevalidation applied the cached registry citation
        // check to every verification entry before either disposition, and
        // registry writes only insert. In a record before format 9, every
        // object that the entries chunked replay parsed and verified cite
        // must therefore still be in the final registry, whether or not the
        // original passes the current review structure and can teach a
        // registration. This check only refuses; it never adds a
        // registration. Format 9 keeps its provable rule below.
        let legacy_entries = chunk_replay
            .as_ref()
            .filter(|_| !typed)
            .map(|replayed| replayed.verification.as_slice())
            .unwrap_or_default();
        for entry in legacy_entries {
            ensure!(
                retained.objects.contains_key(&entry.object),
                ABSENT_CITATION_ERROR
            );
        }
        let chunk_evidence = chunk_replay.and_then(|replayed| replayed.evidence);
        // Every outcome of a FreeHand import, including a rejected review,
        // retains the transport evidence of the stream it verified. Its
        // stored bytes and its stream are verified here, before replay
        // treats either object as registered by this import for any
        // disposition. The stream is fixed for its invocation only after
        // every other check has passed.
        let transport = match (&freehand, reviewer) {
            (Some(paths), Some(owner)) => {
                Some(self.freehand_import(retained, import.result, paths, owner, &raw)?)
            }
            _ => None,
        };
        // What live import registered before it validated the review: a
        // plain import its original, and a FreeHand import also the verified
        // stream and transport evidence. Live chunked import validates the
        // review before it registers anything.
        let mut pending = Vec::new();
        if import.command != "review import-chunked" {
            pending.push(id);
        }
        if let Some(transport) = &transport {
            pending.extend([transport.evidence.as_str(), transport.events.as_str()]);
        }
        // What this import's citation check proves registered, read only
        // after its transport checks and refused before anything changes if
        // the final registry contradicts it. Recorded once the eligibility
        // and disposition checks below have also passed.
        //
        // Apply the finding identity rules to every readable legacy
        // original, even when its other fields cannot prove citations.
        if let Some(spec) = &legacy {
            check_finding_ids(spec)
                .and_then(|()| self.new_findings(spec))
                .map_err(|e| {
                    anyhow::anyhow!(
                        "retained review differs from the live record at its revision: {e}"
                    )
                })?;
        }
        let cited = match structured_legacy {
            Some(spec) => self.legacy_citations(spec, &pending, retained.objects)?,
            None => Vec::new(),
        };
        // A rejected plain or FreeHand result must be one that live
        // validation refused at this revision: the owner of a FreeHand
        // output, and otherwise the reviewer the original names, as live
        // import read them. A format 9 record applies the strict shared
        // registration rule; an earlier record distinguishes proven absence,
        // known registration and unresolved registration.
        let mut unresolved = false;
        // An engine without finding identity refused a review that declares
        // it for its schema alone, and committed no identity agreement. That
        // rejection is confirmed as it stands: the current rules were never
        // applied to it, so passing them now contradicts nothing. Such an
        // engine wrote only before the fence, as checked above.
        let foreign = !judged
            && parse::<Value>(&raw).is_ok_and(|original| finding_identity::declared(&original));
        if outcome == ImportOutcome::Rejected && !foreign {
            let owner = freehand.as_ref().and(reviewer).map(|owner| owner.id);
            let history = (!strict_citations).then_some(retained.objects);
            let parsing = ReviewParse {
                references: &references,
                named: judged,
            };
            unresolved = self.rejection(&raw, owner, targets, &pending, history, parsing)?
                == Rejection::Unresolved;
        }
        let mut blocked = None;
        if let Some(review) = review {
            // Live import rejects a FreeHand review that names any assignment
            // other than the owner of its registered output, so neither an
            // accepted nor an incomplete disposition retains one.
            ensure!(
                freehand.is_none() || reviewer.is_some_and(|owner| owner.id == review.assignment),
                "retained FreeHand review names an assignment other than the owner of its \
                 registered output destination"
            );
            // Live validation applies the review structure before it accepts
            // or blocks a review. Current-format originals and requests
            // using the new reference must satisfy it on replay as well.
            if let Some(spec) = &review.spec {
                check_review_structure(spec).map_err(|e| {
                    anyhow::anyhow!("retained review differs from the live review structure: {e}")
                })?;
                // Format 9 and packet-reference requests require
                // registration proved by this revision. Historical imports
                // use the final registry and carry the proof forward.
                if strict_citations {
                    self.recorded(spec, &pending).map_err(|e| {
                        anyhow::anyhow!(
                            "retained review differs from the live record at its revision: {e}"
                        )
                    })?;
                }
            }
            let reviewed = target(targets, &review.assignment);
            if outcome == ImportOutcome::Accepted {
                self.accept_review(review.id, review.original, reviewed)?;
            } else {
                // Eligibility is checked before the reviewer changes.
                self.block_review(&review.original, reviewed)?;
                blocked = Some(review.assignment);
            }
        }
        // The verified stream is fixed for its reviewer and invocation.
        if let (Some(transport), Some(owner)) = (&transport, reviewer) {
            self.retain_stream(owner.id, &transport.invocation, &transport.events)?;
        }
        // What this import registered, as later imports at later revisions
        // see it: its original, its FreeHand stream and evidence, and the
        // verified transport evidence that a chunked import names in either
        // disposition.
        self.register(id);
        for named in pending {
            self.register(named);
        }
        if let Some(evidence) = &chunk_evidence {
            self.register(evidence);
        }
        // What a successful legacy import's citation check proved registered
        // when it ran, for later legacy rejections only. Every check above
        // has passed, so a failed import contributes nothing.
        self.legacy_cited.extend(cited);
        // A preserved rejection whose refusal replay could not confirm.
        if unresolved {
            self.unresolved_rejections.push(id.to_owned());
        }
        Ok(blocked)
    }

    /// Bind one committed chunked Antigravity import to the reviewer its
    /// retained original names. Live `review import-chunked` requires, before
    /// either disposition, that the request names that reviewer's registered
    /// result, that the reviewer's latest receipt is a completion with exit
    /// code 0 whose invocation is a CLI conversation UUID, and that the
    /// original echoes every position witness of the chunk plan. Replay
    /// derives that plan from the reviewed assignment, its sealed packet and
    /// that packet's frozen source, and applies all of this to an accepted
    /// and an incomplete import alike.
    ///
    /// An accepted import also commits its transport evidence inline and as
    /// a registered object. Live import stored exactly the bytes its encoder
    /// produced for that evidence, so the registered, hash-verified object
    /// must be those bytes; equal decoded JSON in another encoding is not
    /// what live import stored. Replay then rechecks every fact the evidence
    /// schema records: its invocation is the reviewer's completed
    /// conversation and its turn digests are the derived chunk plan. The
    /// registry kind is not compared, as elsewhere.
    ///
    /// Live import registers that evidence before either disposition. A
    /// current incomplete result names it in the same two fields, and replay
    /// holds them to the same exact-bytes and schema checks. A historical
    /// incomplete result names neither field and keeps its recorded shape;
    /// one that names only the inline copy is refused, and one that names
    /// only the object fails the exact-bytes check.
    ///
    /// Live chunked import validated the review, with the live evidence shape
    /// of every verification entry (a known category and a nonempty
    /// description), before it registered anything. Replay applies that
    /// shared rule to ordinary entries and position witnesses alike, in
    /// every record format, before any other transport check, so an original
    /// that fails it changes nothing and proves no citation.
    ///
    /// Returns the verified verification entries and the verified evidence
    /// object, which the caller registers once the import has replayed.
    /// Registration is never read from the final registry.
    fn chunked_import(
        &self,
        retained: &Retained<'_>,
        result: &Value,
        outcome: ImportOutcome,
        paths: &agy_review::Import,
        reviewer: Option<&ReviewTarget<'_>>,
        review: &RetainedReview<'_>,
    ) -> Result<ChunkedReplay> {
        const ERROR: &str =
            "retained chunked review import differs from its committed transport evidence";
        const UNREGISTERED: &str =
            "retained chunked review lacks its registered transport evidence";
        let reviewer =
            reviewer.context("retained chunked review import names an unknown assignment")?;
        let completion =
            agy_review::registered_completion(paths, reviewer.output_destination, reviewer.latest);
        let receipt = completion.map_err(|e| {
            anyhow::anyhow!(
                "retained chunked review import differs from its reviewer at its revision: {e}"
            )
        })?;
        let (_, packet) = self
            .packets
            .iter()
            .find(|(id, _)| id.as_str() == reviewer.packet)
            .context("retained review import lacks its reviewer's sealed packet")?;
        // Live chunked import parsed the original as the current review
        // specification before either disposition, so its verification
        // entries have the current shape in every record format.
        let entries = review.original["verification"].clone();
        let verification: Vec<Evidence> = serde_json::from_value(entries).map_err(|e| {
            anyhow::anyhow!("retained chunked review lacks current verification entries: {e}")
        })?;
        for entry in &verification {
            check_evidence_shape(entry).map_err(|e| {
                anyhow::anyhow!("retained chunked review has an invalid evidence entry: {e}")
            })?;
        }
        let subject = agy_review::Subject {
            assignment: reviewer.id,
            packet: reviewer.packet,
            artifact: &packet.artifact,
        };
        let conversation = receipt.invocation.as_deref().context(ERROR)?;
        let turns =
            agy_review::check_reviewed(retained.root, &subject, conversation, &verification)
                .map_err(|e| {
                    anyhow::anyhow!(
                        "retained chunked review differs from its completed conversation or \
                         chunk plan: {e}"
                    )
                })?;
        // Accepted evidence is mandatory. Incomplete evidence is optional as
        // a whole: a historical result names neither field.
        if outcome != ImportOutcome::Accepted && result.get("agy_evidence_object").is_none() {
            ensure!(result.get("agy_chunk_evidence").is_none(), ERROR);
            return Ok(ChunkedReplay {
                verification,
                evidence: None,
            });
        }
        let id = result["agy_evidence_object"]
            .as_str()
            .context("retained chunked review lacks its committed transport evidence")?;
        let stored = retained.read(id, UNREGISTERED)?;
        let evidence = &result["agy_chunk_evidence"];
        ensure!(stored == encoded(evidence)?, ERROR);
        agy_review::check_retained(evidence, conversation, &turns)
            .map_err(|e| anyhow::anyhow!("{ERROR}: {e}"))?;
        Ok(ChunkedReplay {
            verification,
            evidence: Some(id.to_owned()),
        })
    }

    /// One terminal stream per assignment and invocation. A repeat of the same
    /// stream is consistent; a reconciled retry has a new invocation.
    fn retain_stream(&mut self, assignment: &str, invocation: &str, events: &str) -> Result<()> {
        let prior = self
            .streams
            .entry((assignment.to_owned(), invocation.to_owned()))
            .or_insert_with(|| events.to_owned());
        ensure!(
            prior.as_str() == events,
            "FreeHand invocation already retained a different terminal stream"
        );
        Ok(())
    }

    /// Verify one committed FreeHand review import against the transport
    /// evidence its result names. Every outcome of a FreeHand import commits
    /// this evidence inline and as a registered object, including an
    /// incomplete or rejected review whose transport verified, so the
    /// committed result is how the evidence is found. The registry kind is
    /// not: a digest keeps the kind of its first registration, which may
    /// predate the import.
    ///
    /// Live import stored exactly the bytes its encoder produced from the
    /// inline evidence it committed, so the registered, hash-verified object
    /// must be those bytes, as for chunked transport evidence; equal decoded
    /// JSON in another encoding is not what live import stored. The evidence
    /// must name a registered stream object whose ID is its stream digest and
    /// whose stored bytes hash to that ID. From those bytes, the retained
    /// terminal result and the reviewer that owns the registered output at
    /// this revision, the live check must derive the same measured fields:
    /// the owner is a completed FreeHand reviewer, the stream is one fresh
    /// session of its requested model whose ID is the invocation of its
    /// latest completed receipt, and the terminal summary is the retained
    /// result. The scope note keeps whatever wording its engine recorded. The
    /// assignment a rejected terminal output claims is never read.
    ///
    /// Nothing changes here. The caller treats the returned objects as
    /// registered by this import only after this check, and fixes the stream
    /// for its reviewer and invocation once the whole import has replayed.
    fn freehand_import(
        &self,
        retained: &Retained<'_>,
        result: &Value,
        paths: &Import,
        reviewer: &ReviewTarget<'_>,
        terminal: &[u8],
    ) -> Result<FreeHandTransport> {
        const ERROR: &str =
            "retained FreeHand review import differs from its committed transport evidence";
        let id = result["freehand_evidence_object"]
            .as_str()
            .context("retained FreeHand review import lacks its committed transport evidence")?;
        let stored = retained.read(
            id,
            "retained FreeHand review import lacks its registered transport evidence",
        )?;
        let evidence = &result["freehand_evidence"];
        ensure!(stored == encoded(evidence)?, ERROR);
        let events_id = evidence["events_object"]
            .as_str()
            .context("retained FreeHand review evidence lacks its terminal stream object")?;
        ensure!(
            evidence["events_sha256"] == events_id,
            "retained FreeHand review evidence names a stream object other than its stream digest"
        );
        let events = retained.read(
            events_id,
            "retained FreeHand review evidence lacks its registered terminal stream",
        )?;
        let mut checked = verify(paths, reviewer, terminal, &events)
            .map_err(|e| anyhow::anyhow!("{ERROR}: {e}"))?;
        checked["events_object"] = json!(events_id);
        ensure!(
            evidence["evidence_limit"].is_string() && measured(&checked) == measured(evidence),
            ERROR
        );
        let invocation = checked["invocation"].as_str().context(ERROR)?;
        // A stream already fixed for this invocation is refused before
        // anything changes; `retain_stream` applies the same rule.
        let key = (reviewer.id.to_owned(), invocation.to_owned());
        ensure!(
            self.streams
                .get(&key)
                .is_none_or(|prior| prior == events_id),
            "FreeHand invocation already retained a different terminal stream"
        );
        Ok(FreeHandTransport {
            evidence: id.to_owned(),
            events: events_id.to_owned(),
            invocation: invocation.to_owned(),
        })
    }

    /// Compare every cached field that live handoff, preparation, import and
    /// dispatch read with its committed derivation. `full_reviews` compares
    /// complete normalized review specifications; records before format 9
    /// compare the fields that decide eligibility, keeping recorded shapes.
    /// Every cached review specification also satisfies the live verdict rule.
    fn verify_cache(&self, root: &Path, state: &State, full_reviews: bool) -> Result<()> {
        ensure!(
            state.current_artifact == self.current_artifact
                && state.artifacts.len() == self.artifacts.len(),
            STAGE_ERROR
        );
        for (artifact, id) in state.artifacts.iter().zip(&self.artifacts) {
            ensure!(
                artifact.id == *id && state.objects.contains_key(id),
                STAGE_ERROR
            );
            let manifest: crate::snapshot::Manifest = parse(&object(root, id)?)?;
            ensure!(manifest == artifact.manifest, STAGE_ERROR);
        }
        ensure!(state.packets.len() == self.packets.len(), PACKET_ERROR);
        for (packet, (id, spec)) in state.packets.iter().zip(&self.packets) {
            ensure!(
                packet.id == *id && encoded(&packet.spec)? == encoded(spec)?,
                PACKET_ERROR
            );
        }
        for assignment in &state.assignments {
            if let Some((at, deadline)) = self.launches.get(&assignment.spec.id) {
                ensure!(
                    assignment.launch_at == Some(*at) && assignment.deadline == Some(*deadline),
                    LAUNCH_ERROR
                );
            }
        }
        self.check_cached_reviews(&state.reviews, full_reviews)?;
        self.check_cached_identity(state)
    }

    /// The cached reviews are the accepted reviews in import order, each
    /// bound to its committed original. A cached continuation review also
    /// keeps the fresh session its verified original names.
    fn check_cached_reviews(&self, cached: &[Review], full: bool) -> Result<()> {
        ensure!(cached.len() == self.reviews.len(), REVIEWS_ERROR);
        for (review, (id, original)) in cached.iter().zip(&self.reviews) {
            let continuation = self.continuation_reviews.contains(id);
            // An original under finding identity has the current shape in
            // every format, so its cached specification is compared whole.
            let identity = self.identity_reviews.contains(id);
            check_cached_review(review, id, original, full || identity, continuation)?;
        }
        Ok(())
    }

    /// Bind the cached findings to the accepted originals and the retained
    /// decisions. Live import of every engine appended the findings of each
    /// accepted review in order, so the cached findings are exactly the
    /// replayed ones: the same review and ID at each position, in every
    /// record format. Live prior-reference validation, disposition lookup
    /// and the qualified keys all read that mapping, so a cached ID cannot
    /// name a key its original never reported. A review under finding
    /// identity also binds each whole finding, and its record carries the
    /// format fence. Other fields of a legacy finding keep their recorded
    /// shape. Each cached disposition is the latest retained decision that
    /// selected that finding (`disposition`), or none, which is what the
    /// completion blockers read.
    fn check_cached_identity(&self, state: &State) -> Result<()> {
        const ERROR: &str = "cached findings differ from the findings of their accepted reviews";
        ensure!(
            self.identity_reviews.is_empty() || finding_identity::fenced(state.schema_version),
            "finding identity record format is missing its compatibility fence"
        );
        ensure!(state.findings.len() == self.recorded.len(), ERROR);
        for (cached, recorded) in state.findings.iter().zip(&self.recorded) {
            ensure!(
                cached.review == recorded.review && cached.spec.id == recorded.local,
                ERROR
            );
            if let Some(reported) = &recorded.reported {
                ensure!(serde_json::to_value(&cached.spec)? == *reported, ERROR);
            }
            let decision = match &cached.disposition {
                Some(decision) => Some(serde_json::to_value(decision)?),
                None => None,
            };
            ensure!(
                decision == recorded.decision,
                "cached finding disposition differs from its retained decisions"
            );
        }
        Ok(())
    }

    fn deadlines(&self) -> BTreeMap<String, u64> {
        self.launches
            .iter()
            .map(|(id, (_, deadline))| (id.clone(), *deadline))
            .collect()
    }
}

/// Minimal views of assignment inputs for records before format 9. Historical
/// native and Claude records keep their recorded schemas: observations read
/// only the fields that decide writer occupancy, so FreeHand stream rules do
/// not apply. A preparation reads every field of the cached specification, so
/// a live lookup by ID cannot resolve to a different committed slot.
#[derive(Deserialize)]
struct LegacyPreparation {
    id: String,
    packet: String,
    agent: String,
    role: String,
    editable_scope: Vec<String>,
    output_destination: String,
}

impl LegacyPreparation {
    fn into_spec(self) -> AssignmentSpec {
        AssignmentSpec {
            id: self.id,
            packet: self.packet,
            agent: self.agent,
            role: self.role,
            editable_scope: self.editable_scope,
            output_destination: self.output_destination,
        }
    }
}

#[derive(Deserialize)]
struct LegacyObservation {
    assignment: String,
    state: String,
}

const CONTINUATION_METADATA_ERROR: &str =
    "cached continuation deadline or preserved work differs from its committed handoff";

/// Continuation data that one committed handoff recorded for its replacement.
struct CommittedHandoff {
    original: String,
    original_requested: profile::Agent,
    deadline: u64,
    preserved_work: Option<String>,
    /// How the inherited deadline was derived; handoffs by older binaries
    /// recorded no basis.
    basis: Option<String>,
    handoff_at: Option<u64>,
}

/// Result of one retained operation from its committed row in the same
/// snapshot, found by its unique operation key. The committed history check,
/// which runs on the same snapshot before anything is accepted, binds that
/// row's key, revision and request fingerprint to the retained event.
fn committed_result(snapshot: &Transaction<'_>, event: &Event) -> Result<Value> {
    let response: String = snapshot
        .query_row(
            "SELECT response FROM operations WHERE key = ?",
            [&event.operation],
            |row| row.get(0),
        )
        .context("retained operation lacks its committed response")?;
    let mut response: Value = parse(response.as_bytes())?;
    Ok(response["result"].take())
}

/// Bind one retained handoff to the creation authorization list, its
/// committed actor and its committed result. That result records the
/// inherited deadline, its basis and the preserved snapshot, whose complete
/// registered reference set must remain stored.
#[allow(clippy::too_many_arguments)]
fn committed_handoff(
    snapshot: &Transaction<'_>,
    root: &Path,
    state: &State,
    frozen_task: &TaskSpec,
    event: &Event,
    handoff: &HandoffSpec,
    original: &AssignmentSpec,
    original_requested: profile::Agent,
) -> Result<CommittedHandoff> {
    ensure!(
        frozen_task
            .decision_authorities
            .contains(&handoff.authority)
            && event.actor == handoff.authority
            && handoff.decision == "continue_with_codex"
            && handoff.timing == "preserve_deadline",
        "retained handoff authority differs from its creation authorization"
    );
    let result = committed_result(snapshot, event)?;
    let deadline = result["deadline"]
        .as_u64()
        .context("retained handoff lacks its committed deadline")?;
    let preserved_work = match &result["preserved_work"] {
        Value::Null => None,
        Value::String(id) => Some(id.clone()),
        _ => anyhow::bail!("retained handoff has an invalid preserved snapshot"),
    };
    ensure!(
        result["assignment"] == handoff.replacement
            && result["logical_slot"] == original.agent
            && result["execution_agent"] == handoff.agent
            && result["packet"] == handoff.packet,
        "retained handoff differs from its committed result"
    );
    let basis = match &result["deadline_basis"] {
        Value::Null => None,
        Value::String(basis)
            if [DEADLINE_FROM_LAUNCH, DEADLINE_CAPPED_AT_HANDOFF].contains(&basis.as_str()) =>
        {
            Some(basis.clone())
        }
        _ => anyhow::bail!("retained handoff has an invalid deadline basis"),
    };
    let handoff_at = match &result["handoff_at"] {
        Value::Null => None,
        at => Some(
            at.as_u64()
                .context("retained handoff has an invalid handoff time")?,
        ),
    };
    // A writer continuation preserves a snapshot of partial work; a reviewer
    // continuation receives only the neutral packet.
    match (original.role.as_str(), &preserved_work) {
        ("writer", Some(id)) => {
            ensure!(
                handoff.partial_work.is_some(),
                "retained writer continuation lacks its preserved snapshot"
            );
            // The typed manifest and every object it references (working,
            // index, HEAD and base blobs, status and index listings) must be
            // registered and pass storage verification.
            crate::snapshot::verify_registered(root, id, &state.objects).context(
                "retained writer continuation lacks a registered preserved snapshot object",
            )?;
        }
        ("reviewer", None) => {
            ensure!(
                handoff.partial_work.is_none(),
                "retained reviewer continuation carries writer partial work"
            );
        }
        _ => anyhow::bail!("retained continuation snapshot differs from its original role"),
    }
    Ok(CommittedHandoff {
        original: handoff.assignment.clone(),
        original_requested,
        deadline,
        preserved_work,
        basis,
        handoff_at,
    })
}

/// Bind a cached replacement's deadline, preserved snapshot and original
/// selection to its committed handoff. The original keeps the deadline it
/// handed on, since a superseded assignment cannot launch again. A deadline
/// capped at the handoff time is earlier than the original's untrusted cached
/// deadline, which the original keeps unchanged.
fn verify_continuation_metadata(
    state: &State,
    assignment: &Assignment,
    committed: &CommittedHandoff,
) -> Result<()> {
    let cached = assignment
        .continuation
        .as_ref()
        .context(CONTINUATION_METADATA_ERROR)?;
    let original = state
        .assignments
        .iter()
        .find(|a| a.spec.id == committed.original)
        .context(CONTINUATION_METADATA_ERROR)?;
    let capped = committed.basis.as_deref() == Some(DEADLINE_CAPPED_AT_HANDOFF);
    ensure!(
        assignment.deadline == Some(committed.deadline)
            && (original.deadline == Some(committed.deadline)
                || (capped && original.deadline.is_some()))
            && cached.preserved_work == committed.preserved_work
            && committed
                .preserved_work
                .as_ref()
                .is_none_or(|id| state.objects.contains_key(id))
            && encoded(&cached.original_requested)? == encoded(&committed.original_requested)?,
        CONTINUATION_METADATA_ERROR
    );
    Ok(())
}

/// Replay assignment lifecycles for a record before format 9 from its exact
/// retained inputs and committed results. Final assignment states can hide an
/// overlap that an older binary recorded, so each launch intent or return to
/// flight is checked against the states at that point in history with the
/// live rule. Unknown stays in flight; observations into terminal states,
/// reattachment beside a replacement that is only prepared, and reattachment
/// after other writers stop remain valid. Live operations consult the cached
/// assignments, so the replayed IDs, states and launch intents of writers and
/// reviewers must match them exactly. Live observe also takes the previous
/// invocation from the cached observations, so those must be the retained
/// receipts in history order, and each retained receipt must satisfy the live
/// observation rules. A valid blocked review import changes its reviewer
/// without a receipt, so replay derives that change from the committed import
/// result.
///
/// Every cached assignment specification must equal its retained preparation,
/// so two same-role entries cannot exchange IDs. Every cached execution
/// selection must equal the one derived from the creation-anchored task and
/// profile: the declared agent, or the frozen writer recipe with the candidate
/// in effect after earlier preflight advances and handoffs. A retained handoff
/// clones the original slot, packet and scope with a new ID and output
/// destination, and its authority and committed actor must come from the
/// creation authorization list. Its cached continuation request, which the
/// dispatch adapter reads, must equal the retained handoff, and its inherited
/// deadline, preserved snapshot and original selection must match the
/// committed handoff result and the replayed original assignment.
///
/// The same pass derives the stage from committed freeze and seal results,
/// accepted reviews from committed imports, and launch timing from committed
/// launch intents, and applies the format 9 preflight cutoff to recipe
/// advances. A handoff must satisfy the live original rule, continue the
/// stage at its revision and never replace an accepted review. An accepted
/// import never retains a blocked original or a passing original with a
/// material finding, an accepted or incomplete import satisfies the live
/// review eligibility and continuation session rules at its revision, a
/// rejected plain or FreeHand import fails live validation at its revision
/// unless its only open rule is a citation whose registration the record
/// does not retain, which is preserved unconfirmed; an object whose
/// registration the citation check of an earlier successful import proved
/// counts as retained. No retained
/// observation follows an accepted review of its assignment.
/// Every committed import command agrees with its reviewer's transport and
/// packet at its revision. Every committed FreeHand review import binds its evidence
/// to the registered stream and to the completed invocation of the reviewer
/// that owns its registered output, and keeps one terminal stream per
/// assignment and invocation.
fn replay_legacy_writer_occupancy(
    root: &Path,
    state: &State,
    snapshot: &Transaction<'_>,
    frozen_task: &TaskSpec,
    frozen_profile: &profile::Profile,
    advances: &BTreeMap<u64, Value>,
) -> Result<CommittedRecord> {
    // Live lookups take the first cached assignment with a matching ID, so an
    // ID shared across roles could resolve an observation to the wrong entry.
    // Refuse duplicates before any role filtering.
    let mut cached_ids = BTreeSet::new();
    ensure!(
        state
            .assignments
            .iter()
            .all(|a| cached_ids.insert(a.spec.id.as_str())),
        "cached assignment IDs are not unique across roles"
    );
    let input = |event: &Event| {
        ensure!(
            state.objects.contains_key(&event.input_hash),
            "missing retained assignment input"
        );
        object(root, &event.input_hash)
    };
    // Assignment ID -> (role, state, whether launch intent was recorded).
    let mut occupancy = BTreeMap::<String, (String, String, bool)>::new();
    // Assignment ID -> specification committed by its preparation or handoff.
    let mut identities = BTreeMap::<String, AssignmentSpec>::new();
    // Replacement ID -> retained handoff that prepared it.
    let mut continuations = BTreeMap::<String, HandoffSpec>::new();
    // Assignment ID -> retained (raw ID, receipt) pairs in history order.
    let mut receipts = BTreeMap::<String, Vec<(String, Receipt)>>::new();
    // Assignment ID -> execution selection derived from the creation-anchored
    // task and profile, the recipe candidate at that point or its handoff.
    let mut selections = BTreeMap::<String, profile::Agent>::new();
    // Replacement ID -> continuation data its committed handoff recorded.
    let mut bindings = BTreeMap::<String, CommittedHandoff>::new();
    // Live preparation and handoff read the current writer candidate: the
    // latest writer continuation, otherwise the recipe member after every
    // creation and preflight skip. Advances and handoffs move it in order.
    let recipe = frozen_task.writer_recipe.as_ref();
    let members: &[String] = match recipe {
        Some(recipe) => recipe.members(frozen_profile)?,
        None => &[],
    };
    let mut candidate = recipe.and_then(|recipe| members.get(recipe.unavailable.len()).cloned());
    let mut record = CommittedRecord::default();
    // Task creation registered the creation profile before any operation.
    record.register(&state.profile_hash);
    let mut window = PreflightWindow::default();
    for event in &state.events {
        window.status(&event.command);
        match event.command.as_str() {
            "task reconcile" => {
                for (_, current, _) in occupancy.values_mut() {
                    if current.as_str() == "launching" {
                        *current = "unknown".into();
                    }
                }
            }
            "task accept-commit" => record.register_result(snapshot, event),
            "finding resolve" => {
                record.disposition(&input(event)?, &committed_result(snapshot, event)?)?
            }
            "task advance-writer" => {
                // The same cutoff as format 9 and live advance: an active task
                // with only prepared or superseded writers and no launch.
                window.check_advance()?;
                for (_, current, _) in occupancy.values_mut() {
                    *current = "superseded".into();
                }
                // The outcome derived from the frozen recipe names the next
                // candidate, or none once the recipe is exhausted.
                let outcome = advances
                    .get(&event.revision)
                    .context("retained writer advance lacks its derived outcome")?;
                candidate = outcome["execution_agent"].as_str().map(str::to_owned);
                window.active = candidate.is_some();
            }
            "artifact freeze" => record.freeze(root, snapshot, event)?,
            "packet seal" => record.seal(root, state, snapshot, event, &input(event)?)?,
            "assignment prepare" => {
                let prepared: LegacyPreparation = parse(&input(event)?)?;
                let spec = prepared.into_spec();
                if spec.role != "writer" {
                    window.close();
                }
                ensure!(
                    spec.role != "writer"
                        || !occupancy
                            .values()
                            .any(|(role, current, _)| writer_in_flight(role, current)),
                    "retained writer preparation overlaps another writer"
                );
                ensure!(
                    occupancy
                        .insert(
                            spec.id.clone(),
                            (spec.role.clone(), "prepared".into(), false)
                        )
                        .is_none(),
                    "duplicate retained assignment preparation"
                );
                // Live preparation derives the selection from the declared
                // agent, or from the frozen recipe and its current candidate.
                let selection = match recipe.filter(|_| spec.role == "writer") {
                    Some(recipe) => recipe.selection(
                        frozen_profile,
                        candidate
                            .as_deref()
                            .context("retained writer recipe is exhausted")?,
                    )?,
                    None => frozen_profile.agent(&spec.agent)?,
                };
                selections.insert(spec.id.clone(), selection);
                identities.insert(spec.id.clone(), spec);
            }
            "assignment observe" | "writer launch-agy" | "writer complete-agy" => {
                let retained = input(event)?;
                let receipt: LegacyObservation = parse(&retained)?;
                let (role, from, launched) = occupancy
                    .get(&receipt.assignment)
                    .cloned()
                    .context("retained invocation observation lacks its assignment preparation")?;
                // No receipt follows an accepted review of its assignment.
                record.observation(&receipt.assignment)?;
                check_single_writer(
                    &role,
                    &from,
                    &receipt.state,
                    occupancy
                        .iter()
                        .filter(|(id, _)| **id != receipt.assignment)
                        .map(|(_, (other_role, other_state, _))| {
                            (other_role.as_str(), other_state.as_str())
                        }),
                    "retained writer launch overlaps another writer",
                )?;
                // Live observe checks every receipt against the cached state,
                // launch intent and previous invocation of its assignment, so
                // replay keeps the exact retained receipts for each role and
                // applies the same transition rules to them in history order.
                let full: Receipt = parse(&retained)?;
                crate::agy_writer::authorized(state, &full, &event.command, &event.actor)?;
                if event.command == "writer launch-agy" {
                    crate::agy_writer::verify_launch_result(
                        state,
                        root,
                        &full.assignment,
                        &event.input_hash,
                        &committed_result(snapshot, event)?,
                    )?;
                }
                let history = receipts.entry(receipt.assignment.clone()).or_default();
                validate_observation_transition(
                    &from,
                    launched,
                    history
                        .iter()
                        .rev()
                        .find_map(|(_, r)| r.invocation.as_deref()),
                    &full,
                )?;
                history.push((event.input_hash.clone(), full));
                window.close();
                if receipt.state == "launching"
                    && history
                        .last()
                        .is_some_and(|(_, full)| full.agy_resume.is_none())
                {
                    let spec = identities.get(&receipt.assignment).context(
                        "retained invocation observation lacks its assignment preparation",
                    )?;
                    let inherited = bindings.get(&receipt.assignment).map(|b| b.deadline);
                    record.launch(snapshot, event, frozen_profile, spec, inherited)?;
                }
                let launched = launched || receipt.state == "launching";
                occupancy.insert(receipt.assignment, (role, receipt.state, launched));
            }
            "assignment handoff" => {
                let handoff: HandoffSpec = parse(&input(event)?)?;
                let (role, from, launched) = occupancy
                    .get(&handoff.assignment)
                    .cloned()
                    .context("retained continuation lacks its original assignment")?;
                // The replacement keeps the original logical slot, packet and
                // editable scope; only its ID and output destination change.
                let mut spec = identities
                    .get(&handoff.assignment)
                    .context("retained continuation lacks its original assignment")?
                    .clone();
                ensure!(
                    spec.packet == handoff.packet,
                    "retained continuation differs from its original packet"
                );
                let original_requested = selections
                    .get(&handoff.assignment)
                    .cloned()
                    .context("retained continuation lacks its original assignment")?;
                // Live handoff requires a launched Claude original whose latest
                // receipt reconciled the absence of the named invocation; the
                // same rule applies to every retained handoff.
                let latest = receipts
                    .get(&handoff.assignment)
                    .and_then(|history| history.last())
                    .map(|(_, receipt)| receipt);
                check_interrupted_original(
                    &role,
                    launched,
                    &from,
                    &original_requested.transport,
                    latest,
                    &handoff.previous_invocation,
                )
                .map_err(|e| {
                    anyhow::anyhow!("retained continuation differs from its original launch: {e}")
                })?;
                window.close();
                // Its authority and committed actor come from the creation
                // list, and its inherited deadline and preserved snapshot from
                // its committed result.
                let binding = committed_handoff(
                    snapshot,
                    root,
                    state,
                    frozen_task,
                    event,
                    &handoff,
                    &spec,
                    original_requested,
                )?;
                // It continues the sealed stage at its revision, replaces no
                // accepted review and inherits a committed launch deadline.
                record.handoff(&handoff, &binding)?;
                if let Some(preserved) = &binding.preserved_work {
                    record.register_snapshot(root, preserved);
                }
                if let Some(old) = occupancy.get_mut(&handoff.assignment) {
                    old.1 = "superseded".into();
                }
                check_single_writer(
                    &role,
                    "interrupted",
                    "prepared",
                    occupancy
                        .values()
                        .map(|(role, current, _)| (role.as_str(), current.as_str())),
                    "retained writer continuation overlaps another writer",
                )?;
                // A writer recipe continuation moves to the frozen candidate
                // after the current one, which cannot be a fixed reviewer.
                let selection = match (&handoff.selection, recipe.filter(|_| role == "writer")) {
                    (None, Some(recipe)) => {
                        let index = members
                            .iter()
                            .position(|name| Some(name) == candidate.as_ref())
                            .context("retained continuation lacks an active writer candidate")?;
                        ensure!(
                            members.get(index + 1) == Some(&handoff.agent)
                                && !frozen_task.reviewers.contains(&handoff.agent),
                            "retained continuation differs from the frozen recipe"
                        );
                        candidate = Some(handoff.agent.clone());
                        recipe.selection(frozen_profile, &handoff.agent)?
                    }
                    (Some(selection), None) => {
                        ensure!(
                            !frozen_profile.agents.contains_key(&handoff.agent),
                            "retained continuation redefines a frozen agent"
                        );
                        selection.clone()
                    }
                    (None, None) => frozen_profile.agent(&handoff.agent)?,
                    (Some(_), Some(_)) => {
                        anyhow::bail!("retained continuation differs from the frozen recipe")
                    }
                };
                ensure!(
                    selection.transport == "codex-native",
                    "invalid retained continuation transport"
                );
                spec.id = handoff.replacement.clone();
                spec.output_destination = handoff.output_destination.clone();
                ensure!(
                    occupancy
                        .insert(
                            handoff.replacement.clone(),
                            (role, "prepared".into(), false)
                        )
                        .is_none(),
                    "duplicate retained continuation preparation"
                );
                selections.insert(handoff.replacement.clone(), selection);
                identities.insert(handoff.replacement.clone(), spec);
                bindings.insert(handoff.replacement.clone(), binding);
                continuations.insert(handoff.replacement.clone(), handoff);
            }
            "review import" | "review import-chunked" | "review import-freehand" => {
                // A valid blocked review changes its reviewer without a new
                // receipt; derive that change from the committed import result.
                // Historical originals keep their recorded shape; replay reads
                // the fields that the live import rules read. Each assignment
                // is seen as live import saw it at this revision: its retained
                // preparation or handoff, derived selection and receipts.
                let result = committed_result(snapshot, event)?;
                let request = input(event)?;
                let targets = identities
                    .iter()
                    .filter_map(|(id, spec)| {
                        let (role, current, _) = occupancy.get(id)?;
                        let history = receipts.get(id).map(Vec::as_slice).unwrap_or_default();
                        Some(ReviewTarget {
                            id,
                            role,
                            state: current,
                            packet: &spec.packet,
                            output_destination: &spec.output_destination,
                            requested: selections.get(id)?,
                            continuation: continuations.contains_key(id),
                            latest: history.last().map(|(_, receipt)| receipt),
                            agy_chunks: history.iter().any(|(_, receipt)| receipt.agy_chunks),
                        })
                    })
                    .collect::<Vec<_>>();
                let blocked = record.review_import(
                    &Retained {
                        root,
                        objects: &state.objects,
                    },
                    &CommittedImport {
                        command: &event.command,
                        request: &request,
                        result: &result,
                    },
                    false,
                    &targets,
                )?;
                if let Some(name) = blocked {
                    occupancy
                        .get_mut(&name)
                        .context("retained blocked review lacks its assignment")?
                        .1 = "blocked".into();
                }
            }
            _ => {}
        }
        // Every operation registers its exact input after it runs.
        record.register(&event.input_hash);
    }
    // Live operations resolve each receipt by its cached assignment ID, and a
    // committed observation must later replay against its retained
    // preparation. Every cached specification, including reviewers and
    // continuation replacements, must equal its replayed preparation in
    // canonical form before any check or mutation accepts it: an ID and role
    // set cannot tell two same-role entries that exchanged IDs. Writer and
    // reviewer states are compared below; a valid blocked import changes a
    // reviewer through its committed import result, which replay derives.
    const IDENTITY_ERROR: &str = "cached assignment identities differ from their retained history";
    const CONTINUATION_ERROR: &str = "cached continuation differs from its retained handoff";
    ensure!(identities.len() == state.assignments.len(), IDENTITY_ERROR);
    for assignment in &state.assignments {
        let retained = identities
            .get(&assignment.spec.id)
            .context(IDENTITY_ERROR)?;
        ensure!(
            encoded(retained)? == encoded(&assignment.spec)?,
            IDENTITY_ERROR
        );
        // The adapter reads the cached continuation request for dispatch, so
        // it must be the retained handoff for this replacement, and the cached
        // execution selection must be the one that handoff derives.
        match (
            continuations.get(&assignment.spec.id),
            &assignment.continuation,
        ) {
            (None, None) => {}
            (Some(handoff), Some(cached)) => {
                ensure!(
                    encoded(handoff)? == encoded(&cached.handoff)?,
                    CONTINUATION_ERROR
                );
            }
            _ => anyhow::bail!(CONTINUATION_ERROR),
        }
        // Every cached execution selection, which the dispatch adapter reads,
        // must be the one replay derived from the creation-anchored task and
        // profile, the recipe candidate at that point, or the retained handoff.
        let selection_error = if assignment.continuation.is_some() {
            "cached continuation execution differs from its retained handoff"
        } else {
            "cached assignment selection differs from its retained creation"
        };
        let derived = selections
            .get(&assignment.spec.id)
            .context(selection_error)?;
        ensure!(
            encoded(derived)? == encoded(&assignment.requested)?,
            selection_error
        );
        if let Some(binding) = bindings.get(&assignment.spec.id) {
            verify_continuation_metadata(state, assignment, binding)?;
        }
    }
    // Live operations decide occupancy from the cached assignments. A stale
    // cached writer state could admit an overlap that replay refuses, so the
    // check or mutation is refused before anything commits. Reviewer imports
    // and history keep their own checks.
    let replayed = occupancy
        .iter()
        .filter(|(_, (role, _, _))| role.as_str() == "writer")
        .map(|(id, (_, current, launched))| (id.as_str(), current.as_str(), *launched))
        .collect::<Vec<_>>();
    let mut cached = state
        .assignments
        .iter()
        .filter(|a| a.spec.role == "writer")
        .map(|a| (a.spec.id.as_str(), a.state.as_str(), a.launch_at.is_some()))
        .collect::<Vec<_>>();
    cached.sort_unstable();
    ensure!(
        replayed == cached,
        "cached writer state differs from its retained history"
    );
    // Reviewer dispatch, imports and handoffs read the cached state and launch
    // intent of every role, so a stale cached launch for a completed or an
    // already attached reviewer is refused as well.
    let replayed_all = occupancy
        .iter()
        .map(|(id, (_, current, launched))| (id.as_str(), current.as_str(), *launched))
        .collect::<Vec<_>>();
    let mut cached_all = state
        .assignments
        .iter()
        .map(|a| (a.spec.id.as_str(), a.state.as_str(), a.launch_at.is_some()))
        .collect::<Vec<_>>();
    cached_all.sort_unstable();
    ensure!(
        replayed_all == cached_all,
        "cached assignment state differs from its retained history"
    );
    // Live observe takes the previous invocation from the cached observations
    // of every role, so each must be the retained receipt for its observation,
    // in history order, with the same raw ID and normalized contents.
    for assignment in &state.assignments {
        let error = if assignment.spec.role == "writer" {
            "cached writer observations differ from their retained receipts"
        } else {
            "cached assignment observations differ from their retained receipts"
        };
        let retained = receipts.remove(&assignment.spec.id).unwrap_or_default();
        ensure!(retained.len() == assignment.observations.len(), error);
        for ((raw, receipt), observation) in retained.iter().zip(&assignment.observations) {
            ensure!(
                *raw == observation.raw && encoded(receipt)? == encoded(&observation.receipt)?,
                error
            );
        }
    }
    // Live handoff, preparation, import and dispatch also read the cached
    // stage, accepted reviews and launch timing. Historical review shapes are
    // compared on the fields that decide eligibility.
    record.verify_cache(root, state, false)?;
    Ok(record)
}

fn retained_fingerprint(event: &Event, creation_profile: Option<&str>) -> Result<String> {
    operation_fingerprint(
        &event.command,
        &event.input_hash,
        &event.actor,
        event.previous_revision,
        creation_profile,
    )
}

fn verify_committed_completion(response: &Value, expected_witness: &str) -> Result<()> {
    let result = &response["result"];
    ensure!(
        result["recorded"] == true,
        "FreeHand writer completion lacks its successful committed response"
    );
    let witness = result["freehand_writer_evidence_object"]
        .as_str()
        .context("FreeHand writer completion response lacks its witness")?;
    ensure!(
        witness == hash(&encoded(&result["freehand_writer_evidence"])?),
        "FreeHand writer completion response has an inconsistent witness"
    );
    ensure!(
        witness == expected_witness,
        "FreeHand writer completion witness differs from its committed operation"
    );
    Ok(())
}

/// Writer recipe outcomes derived from the creation-anchored task and profile,
/// each exact retained request and the prior skips. A committed response is
/// never the source of a candidate or of exhaustion.
pub struct WriterAdvances {
    task: TaskSpec,
    profile: profile::Profile,
    skipped: Vec<UnavailableWriter>,
    outcomes: BTreeMap<u64, Value>,
}

impl WriterAdvances {
    /// Derive the next candidate and selection, or actual exhaustion, for one
    /// advance request after the prior skips.
    pub fn derive(&mut self, request: &[u8]) -> Result<Value> {
        let recipe = self
            .task
            .writer_recipe
            .as_ref()
            .context("FreeHand writer preflight event lacks a frozen recipe")?;
        let (skipped, next) = recipe.advance(
            &self.profile,
            &self.task.reviewers,
            self.skipped.len(),
            parse(request)?,
        )?;
        let requested = next
            .map(|name| recipe.selection(&self.profile, name))
            .transpose()?;
        let state = if next.is_some() { "active" } else { "blocked" };
        let outcome = json!({"execution_agent": next, "requested": requested, "state": state});
        self.skipped.extend(skipped);
        Ok(outcome)
    }

    fn record(&mut self, revision: u64, request: &[u8]) -> Result<Option<String>> {
        let outcome = self.derive(request)?;
        let next = outcome["execution_agent"].as_str().map(str::to_owned);
        self.outcomes.insert(revision, outcome);
        Ok(next)
    }
}

/// Match every retained event to its committed operation in one ordered scan
/// and replay the task status from the committed responses. Each request
/// fingerprint binds the event's command, so an edited label cannot authorize
/// a status change. Applies to every supported record format.
pub fn verify_committed_history(
    snapshot: &Transaction<'_>,
    state: &State,
    witnesses: &BTreeMap<u64, &str>,
    advances: &BTreeMap<u64, Value>,
) -> Result<()> {
    ensure!(
        state.events.len() as u64 == state.revision,
        "FreeHand writer history has a missing or out-of-order revision"
    );
    // Match the entire sequence, including operations that do not affect a
    // writer's derived state. A ledger row cannot disappear from replay by
    // replacing its event with a different command at the same revision.
    let mut statement = snapshot
        .prepare("SELECT key, revision, fingerprint, response FROM operations ORDER BY revision")?;
    let mut rows = statement.query([])?;
    let mut committed_state: Option<String> = None;
    for (index, event) in state.events.iter().enumerate() {
        let row = rows
            .next()?
            .context("retained history lacks a committed operation")?;
        let key: String = row.get(0)?;
        let revision = u64::try_from(row.get::<_, i64>(1)?)?;
        let fingerprint: String = row.get(2)?;
        let expected_revision = index as u64 + 1;
        ensure!(
            event.revision == expected_revision
                && event.previous_revision == expected_revision - 1
                && revision == event.revision
                && key == event.operation,
            "retained history does not match committed operation order"
        );
        let profile = (index == 0).then_some(state.profile_hash.as_str());
        ensure!(
            fingerprint == retained_fingerprint(event, profile)?,
            "retained {} request differs from its committed operation",
            event.command
        );
        let response: String = row.get(3)?;
        let response: Value = parse(response.as_bytes())?;
        ensure!(
            response["revision"] == event.revision,
            "committed operation response has a different revision"
        );
        if let Some(witness) = witnesses.get(&revision) {
            verify_committed_completion(&response, witness)?;
        }
        let next = response["state"]
            .as_str()
            .context("committed operation response lacks its task state")?;
        verify_committed_transition(
            event,
            committed_state.as_deref(),
            next,
            &response,
            advances.get(&event.revision),
        )?;
        committed_state = Some(next.to_owned());
    }
    ensure!(
        rows.next()?.is_none(),
        "a committed operation is missing from retained history"
    );
    // Both reads at one revision can see the same rewritten cached body, so a
    // matching digest cannot prove the task status. The final committed
    // response records the status that operation actually produced.
    ensure!(
        committed_state.as_deref() == Some(state.state.as_str()),
        "task state differs from its final committed operation"
    );
    Ok(())
}

/// Status changes the engine can commit. Every other operation keeps the
/// status, and `task reconcile` is the only one permitted after a terminal
/// status. A writer advance must also report the candidate, selection and
/// status derived from its frozen recipe; a claimed null writer alone never
/// establishes exhaustion. Mutations run this check on the pending operation
/// before committing it, and replay runs it on every committed operation.
pub(crate) fn verify_committed_transition(
    event: &Event,
    previous: Option<&str>,
    next: &str,
    response: &Value,
    derived: Option<&Value>,
) -> Result<()> {
    let terminal = |status: &str| matches!(status, "completed" | "cancelled");
    let legal = match (previous, event.command.as_str()) {
        (None, command) => command == "task create" && next == "prepared",
        (Some(_), "task create") => false,
        (Some(from), "task activate") => matches!(from, "prepared" | "blocked") && next == "active",
        (Some(from), "task block") => !terminal(from) && next == "blocked",
        (Some(from), "task cancel") => !terminal(from) && next == "cancelled",
        (Some(from), "task complete") => from == "active" && next == "completed",
        (Some(from), "task advance-writer") => {
            from == "active" && matches!(next, "active" | "blocked")
        }
        (Some(from), "task reconcile") => next == from,
        (Some(from), _) => !terminal(from) && next == from,
    };
    ensure!(
        legal,
        "committed {} cannot change task state from {} to {next}",
        event.command,
        previous.unwrap_or("nothing")
    );
    if event.command == "task advance-writer" {
        let derived = derived
            .context("task advance-writer lacks an outcome derived from its frozen recipe")?;
        let result = &response["result"];
        ensure!(
            derived["state"] == next
                && ["execution_agent", "requested", "state"]
                    .into_iter()
                    .all(|field| result.get(field) == Some(&derived[field])),
            "committed task advance-writer differs from the outcome derived from its frozen recipe"
        );
    }
    Ok(())
}

/// Recheck retained evidence before dispatch or acceptance. Hashes alone cannot
/// establish that the state points to the right selection, receipt, report and stream.
/// Returns the originals of retained rejections that replay preserved without
/// confirming, in a record before format 9; empty for every other record.
pub fn verify_retained_writers(
    root: &Path,
    state: &State,
    snapshot: &Transaction<'_>,
) -> Result<Vec<String>> {
    replay_retained_writers(root, state, snapshot).map(|verified| verified.unresolved_rejections)
}

/// `task check` field that lists the originals of preserved, unconfirmed
/// legacy rejections. Present only when that list is nonempty, so a record
/// without one keeps the earlier result shape.
pub const UNCONFIRMED_REJECTIONS_FIELD: &str = "unconfirmed_legacy_rejections";
const UNCONFIRMED_REJECTIONS_LIMIT: &str = "each retained rejection listed in \
    unconfirmed_legacy_rejections, from a record before format 9, is preserved without \
    confirming that live validation refused it: it passes every rule replay can decide and \
    cites an object whose registration at its import the record does not retain";

/// Add the legacy rejection validation limit to a verified `task check`
/// result when replay preserved any rejection unconfirmed. Integrity and
/// committed status keep their verified values: the limit qualifies how a
/// historical disposition was accounted for, not whether replay passed.
pub fn report_unconfirmed_rejections(checked: &mut Value, unconfirmed: &[String]) {
    if unconfirmed.is_empty() {
        return;
    }
    checked[UNCONFIRMED_REJECTIONS_FIELD] = json!(unconfirmed);
    let limit = match checked["evidence_limit"].as_str() {
        Some(limit) => format!("{limit}; {UNCONFIRMED_REJECTIONS_LIMIT}"),
        None => UNCONFIRMED_REJECTIONS_LIMIT.to_owned(),
    };
    checked["evidence_limit"] = json!(limit);
}

/// Values that live mutations take from a verified replay rather than from
/// the cache alone.
pub struct Verified {
    /// Recipe outcomes derived from the frozen inputs, for a pending advance.
    pub advances: WriterAdvances,
    /// Assignment ID -> deadline committed with its launch intent.
    deadlines: BTreeMap<String, u64>,
    /// (Assignment ID, invocation) -> digest of the terminal stream that the
    /// committed FreeHand review imports verified.
    streams: BTreeMap<(String, String), String>,
    /// Objects that committed provenance registered by the current revision.
    registered: BTreeSet<String>,
    /// Format 9 applies the proved registration rule to every import.
    strict_review_citations: bool,
    /// Bare IDs and qualified keys of the findings that the accepted
    /// originals recorded (`CommittedRecord::findings` and `finding_keys`).
    findings: BTreeSet<String>,
    finding_keys: BTreeSet<String>,
    /// Originals of retained rejections that replay preserved without
    /// confirming (`CommittedRecord::unresolved_rejections`), in import
    /// order. Always empty for a format 9 record.
    unresolved_rejections: Vec<String>,
}

impl Verified {
    /// What a live review with strict citations may cite from earlier
    /// revisions: objects that replay can tie to committed operations.
    pub fn registered(&self, packet_reference: bool) -> Option<&BTreeSet<String>> {
        (self.strict_review_citations || packet_reference).then_some(&self.registered)
    }

    /// Digest of the terminal stream that a committed FreeHand review import
    /// already fixed for this assignment and invocation, whether that import
    /// accepted, blocked or rejected its review. Found through the evidence
    /// each committed import result names, not through registry kinds.
    pub fn freehand_review_stream(&self, assignment: &str, invocation: &str) -> Option<&str> {
        self.streams
            .get(&(assignment.to_owned(), invocation.to_owned()))
            .map(String::as_str)
    }

    /// The finding identity rule for a live review, against the findings
    /// that replay derived from the accepted originals rather than the
    /// cached ones: the same rule and the same source that retained replay
    /// will apply to this import.
    pub(crate) fn new_findings(&self, review: &ReviewSpec) -> Result<()> {
        check_new_findings(
            review,
            |id| self.findings.contains(id),
            |key| self.finding_keys.contains(key),
        )
    }

    /// The deadline committed with this assignment's launch, or `None` when an
    /// older binary recorded the launch without one.
    pub fn committed_deadline(&self, assignment: &str) -> Option<u64> {
        self.deadlines.get(assignment).copied()
    }
}

/// Run the retained writer check and return the recipe advances and launch
/// deadlines it derived, so a pending advance or handoff is checked against
/// the same committed inputs.
pub fn replay_retained_writers(
    root: &Path,
    state: &State,
    snapshot: &Transaction<'_>,
) -> Result<Verified> {
    crate::grok_writer::verify_history(state, root)?;
    crate::agy_writer::verify_history(state, root)?;
    // Kind-checked read, kept where the kind itself is the evidence: the
    // creation specification, registered before any other task content, and
    // the completion witness, whose kind is how unbound witnesses are found.
    let retained = |id: &str, kind: &str| {
        ensure!(
            state.objects.get(id).is_some_and(|stored| stored == kind),
            "missing registered FreeHand writer object of kind {kind}"
        );
        object(root, id)
    };
    // A digest keeps the registry kind chosen at its first insertion, so bytes
    // registered earlier for another purpose (frozen source, a rejected
    // import) keep that kind when a later operation stores them again. An
    // object whose role an exact committed reference already establishes is
    // therefore read by registration and storage hash alone: an event input
    // bound by its request fingerprint, a hash named in a committed result,
    // or a receipt, report or stream linked from one. Its parsed contents and
    // the checks on that reference decide everything else.
    let referenced = |id: &str| {
        ensure!(
            state.objects.contains_key(id),
            "committed reference lacks its registered object"
        );
        object(root, id)
    };
    let mut unused_witnesses: BTreeSet<_> = state
        .objects
        .iter()
        .filter(|(_, kind)| *kind == "writer/freehand-evidence")
        .map(|(id, _)| id.as_str())
        .collect();
    // Inspect immutable creation inputs before ruling out a FreeHand writer.
    // The mutable schema and assignment fields cannot by themselves prove
    // that a record never needed the writer fence.
    let creation = state
        .events
        .first()
        .filter(|e| e.command == "task create")
        .context("task lacks its original creation")?;
    let frozen_task: TaskSpec = parse(&retained(&creation.input_hash, "task/spec-original")?)?;
    let mut profiles = state
        .objects
        .iter()
        .filter(|(_, kind)| kind.as_str() == "profile/private-resolved-preferences");
    let (profile_id, _) = profiles
        .next()
        .context("task lacks its retained creation profile")?;
    ensure!(
        profiles.next().is_none() && profile_id == &state.profile_hash,
        "task profile link differs from its retained creation"
    );
    let frozen_profile: profile::Profile = parse(&object(root, profile_id)?)?;
    // Anchor the frozen task and profile to the committed creation before any
    // recipe outcome is derived from them.
    let committed: String = snapshot
        .query_row(
            "SELECT fingerprint FROM operations WHERE key = ? AND revision = 1",
            [&creation.operation],
            |row| row.get(0),
        )
        .context("task lacks its committed creation")?;
    ensure!(
        creation.revision == 1
            && creation.previous_revision == 0
            && committed == retained_fingerprint(creation, Some(profile_id))?,
        "retained creation differs from its committed operation"
    );
    let mut advances = WriterAdvances {
        task: frozen_task.clone(),
        profile: frozen_profile.clone(),
        skipped: Vec::new(),
        outcomes: BTreeMap::new(),
    };
    // Formats 10 and 11 add the finding identity fence and keep the replay
    // rules of the formats before 9 and of format 9 respectively.
    if !finding_identity::writer_replay(state.schema_version) {
        ensure!(
            !freehand_writer_route(&frozen_task, &frozen_profile, 0)?
                && !freehand_writer_task(state)?
                && unused_witnesses.is_empty()
                && !state
                    .events
                    .iter()
                    .any(|e| e.command == "writer complete-freehand")
                && !state
                    .assignments
                    .iter()
                    .any(|a| a.observations.iter().any(|o| o.freehand_evidence.is_some())),
            "FreeHand writer record format is missing its compatibility fence"
        );
        // Older formats use the same committed status and recipe checks
        // without the FreeHand writer evidence requirements.
        if frozen_task.writer_recipe.is_some() || state.spec.writer_recipe.is_some() {
            ensure!(
                encoded(&frozen_task.writer_recipe)? == encoded(&state.spec.writer_recipe)?
                    && frozen_task.writer == state.spec.writer
                    && frozen_task.reviewers == state.spec.reviewers
                    && encoded(&frozen_profile)? == encoded(&state.profile)?,
                "writer recipe inputs differ from their retained creation"
            );
        }
        // Live preparation, handoff authorization and dispatch read the
        // cached task and profile, so both must equal the committed creation
        // in every format, compared through the same current serialization.
        ensure!(
            encoded(&frozen_task)? == encoded(&state.spec)?,
            "task specification differs from its retained creation"
        );
        ensure!(
            encoded(&frozen_profile)? == encoded(&state.profile)?,
            "task profile differs from its retained creation"
        );
        for event in state
            .events
            .iter()
            .filter(|e| e.command == "task advance-writer")
        {
            advances.record(event.revision, &referenced(&event.input_hash)?)?;
        }
        ensure!(
            encoded(&advances.skipped)? == encoded(&state.writer_preflight_unavailable)?,
            "writer recipe preflight differs from its retained history"
        );
        // Native and Claude writers in older formats still share one writer
        // slot; replay its occupancy rather than trusting final states, and
        // bind every cached assignment, reviewer lifecycle and handoff to its
        // creation-anchored inputs and retained history.
        let record = replay_legacy_writer_occupancy(
            root,
            state,
            snapshot,
            &frozen_task,
            &frozen_profile,
            &advances.outcomes,
        )?;
        verify_committed_history(snapshot, state, &BTreeMap::new(), &advances.outcomes)?;
        // Reviews without packet-reference opt-in keep the cached registry
        // rule. Replay
        // holds accepted and incomplete originals to no registration rule,
        // except that the citations of a successful original that parses as
        // the current review specification and passes the live structure
        // must remain in the final registry, and confirms a rejection by
        // registration only through a known or proven absent citation; one
        // that turns on an unresolved citation is preserved unconfirmed
        // (`CommittedRecord::rejection`), and `task check` reports it. An
        // object whose registration an earlier successful import's citation
        // check proved is known (`CommittedRecord::legacy_citations`).
        return Ok(Verified {
            advances,
            deadlines: record.deadlines(),
            streams: record.streams,
            registered: record.registered,
            strict_review_citations: false,
            findings: record.findings,
            finding_keys: record.finding_keys,
            unresolved_rejections: record.unresolved_rejections,
        });
    }
    ensure!(
        encoded(&frozen_task)? == encoded(&state.spec)?,
        "FreeHand writer task routing differs from its retained creation"
    );
    ensure!(
        encoded(&frozen_profile)? == encoded(&state.profile)?,
        "FreeHand writer profile differs from the frozen profile"
    );

    let mut preparations = BTreeMap::<String, PreparedAssignment>::new();
    let mut completions = BTreeMap::<(String, String), VecDeque<u64>>::new();
    // Replacement ID -> continuation data its committed handoff recorded.
    let mut handoffs = BTreeMap::<String, CommittedHandoff>::new();
    let recipe = frozen_task.writer_recipe.as_ref();
    let mut recipe_agent = recipe.map(|_| frozen_task.writer.clone());
    let mut record = CommittedRecord::default();
    // Task creation registered the creation profile before any operation.
    record.register(profile_id);
    let mut window = PreflightWindow::default();
    for event in &state.events {
        window.status(&event.command);
        match event.command.as_str() {
            "task reconcile" => {
                for prepared in preparations.values_mut().filter(|a| a.state == "launching") {
                    prepared.state = "unknown".into();
                }
            }
            "task accept-commit" => record.register_result(snapshot, event),
            "finding resolve" => record.disposition(
                &referenced(&event.input_hash)?,
                &committed_result(snapshot, event)?,
            )?,
            "task advance-writer" => {
                window.check_advance()?;
                recipe_agent = advances.record(event.revision, &referenced(&event.input_hash)?)?;
                window.active = recipe_agent.is_some();
                for prepared in preparations.values_mut() {
                    prepared.state = "superseded".into();
                }
            }
            "artifact freeze" => record.freeze(root, snapshot, event)?,
            "packet seal" => record.seal(
                root,
                state,
                snapshot,
                event,
                &referenced(&event.input_hash)?,
            )?,
            "assignment prepare" => {
                let spec: AssignmentSpec = parse(&referenced(&event.input_hash)?)?;
                let requested = match spec.role.as_str() {
                    "writer" => {
                        ensure!(
                            !preparations
                                .values()
                                .any(|a| writer_in_flight(&a.spec.role, &a.state)),
                            "retained writer preparation overlaps another writer"
                        );
                        ensure!(
                            spec.agent == frozen_task.writer,
                            "retained writer preparation differs from the frozen task"
                        );
                        match recipe {
                            Some(recipe) => recipe.selection(
                                &frozen_profile,
                                recipe_agent
                                    .as_deref()
                                    .context("retained writer recipe is exhausted")?,
                            )?,
                            None => frozen_profile.agent(&spec.agent)?,
                        }
                    }
                    "reviewer" => {
                        window.close();
                        ensure!(
                            frozen_task.reviewers.contains(&spec.agent),
                            "retained reviewer preparation differs from the frozen task"
                        );
                        frozen_profile.agent(&spec.agent)?
                    }
                    _ => anyhow::bail!("invalid retained assignment role"),
                };
                let id = spec.id.clone();
                ensure!(
                    preparations
                        .insert(id, PreparedAssignment::new(spec, requested, None))
                        .is_none(),
                    "duplicate retained assignment preparation"
                );
            }
            "assignment observe" | "writer launch-agy" | "writer complete-agy" => {
                // The committed event names these exact bytes as its receipt.
                // They keep an earlier kind when the same bytes were already
                // registered, for example as frozen source.
                let receipt: Receipt = parse(&referenced(&event.input_hash)?)?;
                crate::agy_writer::authorized(state, &receipt, &event.command, &event.actor)?;
                if event.command == "writer launch-agy" {
                    crate::agy_writer::verify_launch_result(
                        state,
                        root,
                        &receipt.assignment,
                        &event.input_hash,
                        &committed_result(snapshot, event)?,
                    )?;
                }
                if let Some(current) = preparations.get(&receipt.assignment) {
                    check_single_writer(
                        &current.spec.role,
                        &current.state,
                        &receipt.state,
                        preparations
                            .iter()
                            .filter(|(id, _)| **id != receipt.assignment)
                            .map(|(_, other)| (other.spec.role.as_str(), other.state.as_str())),
                        "retained writer launch overlaps another writer",
                    )?;
                }
                let prepared = preparations
                    .get_mut(&receipt.assignment)
                    .context("retained invocation observation lacks its assignment preparation")?;
                // No receipt follows an accepted review of its assignment.
                record.observation(&receipt.assignment)?;
                window.close();
                let inherited = handoffs.get(&receipt.assignment).map(|b| b.deadline);
                let launching = receipt.state == "launching" && receipt.agy_resume.is_none();
                prepared.observe(receipt, event.input_hash.clone())?;
                if launching {
                    record.launch(snapshot, event, &frozen_profile, &prepared.spec, inherited)?;
                }
            }
            "assignment handoff" => {
                let handoff: HandoffSpec = parse(&referenced(&event.input_hash)?)?;
                let old = preparations
                    .get_mut(&handoff.assignment)
                    .context("retained continuation lacks its original assignment")?;
                ensure!(
                    old.spec.packet == handoff.packet,
                    "retained continuation differs from its original launch"
                );
                // The live original rule: a launched Claude original whose
                // latest retained receipt reconciled the absence of the named
                // invocation.
                check_interrupted_original(
                    &old.spec.role,
                    old.launched,
                    &old.state,
                    &old.requested.transport,
                    old.latest.as_ref(),
                    &handoff.previous_invocation,
                )
                .map_err(|e| {
                    anyhow::anyhow!("retained continuation differs from its original launch: {e}")
                })?;
                window.close();
                // Its authority and committed actor come from the creation
                // list, and its inherited deadline and preserved snapshot from
                // its committed result.
                let binding = committed_handoff(
                    snapshot,
                    root,
                    state,
                    &frozen_task,
                    event,
                    &handoff,
                    &old.spec,
                    old.requested.clone(),
                )?;
                // It continues the sealed stage at its revision, replaces no
                // accepted review and inherits a committed launch deadline.
                record.handoff(&handoff, &binding)?;
                if let Some(preserved) = &binding.preserved_work {
                    record.register_snapshot(root, preserved);
                }
                old.state = "superseded".into();
                let mut spec = old.spec.clone();
                spec.id = handoff.replacement.clone();
                spec.output_destination = handoff.output_destination.clone();
                let requested = match (spec.role.as_str(), recipe) {
                    ("writer", Some(recipe)) => {
                        let members = recipe.members(&frozen_profile)?;
                        let index = members
                            .iter()
                            .position(|name| Some(name) == recipe_agent.as_ref())
                            .context("retained continuation lacks an active writer candidate")?;
                        ensure!(
                            handoff.selection.is_none()
                                && members.get(index + 1) == Some(&handoff.agent)
                                && !frozen_task.reviewers.contains(&handoff.agent),
                            "retained continuation differs from the frozen recipe"
                        );
                        recipe_agent = Some(handoff.agent.clone());
                        recipe.selection(&frozen_profile, &handoff.agent)?
                    }
                    _ => match &handoff.selection {
                        Some(selection) => {
                            ensure!(
                                !frozen_profile.agents.contains_key(&handoff.agent),
                                "retained continuation redefines a frozen agent"
                            );
                            selection.clone()
                        }
                        None => frozen_profile.agent(&handoff.agent)?,
                    },
                };
                ensure!(
                    requested.transport == "codex-native",
                    "invalid retained continuation transport"
                );
                check_single_writer(
                    &spec.role,
                    "interrupted",
                    "prepared",
                    preparations
                        .values()
                        .map(|other| (other.spec.role.as_str(), other.state.as_str())),
                    "retained writer continuation overlaps another writer",
                )?;
                let id = spec.id.clone();
                handoffs.insert(id.clone(), binding);
                ensure!(
                    preparations
                        .insert(id, PreparedAssignment::new(spec, requested, Some(handoff)))
                        .is_none(),
                    "duplicate retained continuation preparation"
                );
            }
            "writer complete-freehand" => {
                let input: Value = parse(&referenced(&event.input_hash)?)?;
                let completion: FreeHandWriterCompletion = serde_json::from_value(input.clone())?;
                let prepared = preparations
                    .get_mut(&completion.receipt.assignment)
                    .context("FreeHand completion event lacks its original writer preparation")?;
                ensure!(
                    prepared.spec.role == "writer"
                        && prepared.requested.transport == profile::FREEHAND_TRANSPORT
                        && completion.receipt.state == "completed"
                        && completion.result == Path::new(&prepared.spec.output_destination),
                    "FreeHand completion event differs from the prepared writer route, launch or output"
                );
                // The completing operation retains this exact receipt as a separate object.
                let receipt_id = hash(&encoded(&input["receipt"])?);
                let key = (completion.receipt.assignment.clone(), receipt_id.clone());
                // A completion is an observation: none follows an accepted review.
                record.observation(&completion.receipt.assignment)?;
                prepared.observe(completion.receipt, receipt_id)?;
                completions
                    .entry(key)
                    .or_default()
                    .push_back(event.revision);
                // Its receipt, report, stream and witness, as its committed
                // result names them; the witness check binds them below.
                record.register_result(snapshot, event);
            }
            "review import" | "review import-chunked" | "review import-freehand" => {
                // A valid blocked review changes its assignment without
                // recording a second observation. An accepted review of any
                // import variant joins the reviews that live handoff reads.
                // The committed result names each original, the evidence and
                // the stream; their bytes may have been registered earlier
                // under another kind. Every outcome of a FreeHand import,
                // including a rejected review, fixes the terminal stream its
                // transport verified for the owner of its registered output.
                let result = committed_result(snapshot, event)?;
                let request = referenced(&event.input_hash)?;
                let targets = preparations
                    .values()
                    .map(PreparedAssignment::review_target)
                    .collect::<Vec<_>>();
                let blocked = record.review_import(
                    &Retained {
                        root,
                        objects: &state.objects,
                    },
                    &CommittedImport {
                        command: &event.command,
                        request: &request,
                        result: &result,
                    },
                    true,
                    &targets,
                )?;
                if let Some(name) = blocked {
                    preparations
                        .get_mut(&name)
                        .context("retained blocked review lacks its assignment")?
                        .state = "blocked".into();
                }
            }
            _ => {}
        }
        // Every operation registers its exact input after it runs, so later
        // revisions, never its own validation, see that input.
        record.register(&event.input_hash);
    }
    ensure!(
        encoded(&advances.skipped)? == encoded(&state.writer_preflight_unavailable)?,
        "FreeHand writer recipe preflight differs from its retained history"
    );

    let mut session_streams = BTreeMap::new();
    let mut witnesses = BTreeMap::new();
    for assignment in &state.assignments {
        let prepared = preparations
            .remove(&assignment.spec.id)
            .context("assignment lacks its retained preparation")?;
        ensure!(
            encoded(&assignment.spec)? == encoded(&prepared.spec)?
                && encoded(&assignment.requested)? == encoded(&prepared.requested)?
                && encoded(&assignment.continuation.as_ref().map(|c| &c.handoff))?
                    == encoded(&prepared.handoff.as_ref())?,
            "FreeHand writer assignment differs from its frozen selection"
        );
        ensure!(
            assignment.launch_at.is_some() == prepared.launched
                && assignment.state == prepared.state
                && assignment
                    .observations
                    .iter()
                    .map(|o| &o.raw)
                    .eq(&prepared.observations),
            "assignment state or observations differ from its retained launch history"
        );
        if let Some(binding) = handoffs.remove(&assignment.spec.id) {
            verify_continuation_metadata(state, assignment, &binding)?;
        }
        for observation in &assignment.observations {
            // The raw IDs were matched above to the committed observation and
            // completion inputs in history order, so each names its receipt
            // whatever kind its bytes were first registered under.
            let receipt: Receipt = parse(&referenced(&observation.raw)?)?;
            ensure!(
                encoded(&receipt)? == encoded(&observation.receipt)?,
                "retained invocation receipt differs from its observation"
            );
            verify_writer_session(state, assignment, &receipt)?;
        }
        if !selected_writer(assignment) {
            ensure!(
                assignment
                    .observations
                    .iter()
                    .all(|o| o.freehand_evidence.is_none()),
                "FreeHand writer evidence is attached to a different transport or role"
            );
            continue;
        }
        let packet = writer_packet(root, state, assignment)?;
        ensure!(
            assignment
                .observations
                .iter()
                .all(|o| o.freehand_evidence.is_none() || o.receipt.state == "completed"),
            "FreeHand writer evidence is attached to a non-completion observation"
        );
        if assignment.state == "completed" {
            ensure!(
                assignment
                    .observations
                    .last()
                    .is_some_and(|o| o.receipt.state == "completed"),
                "completed FreeHand writer lacks its terminal observation"
            );
        }
        for observation in assignment
            .observations
            .iter()
            .filter(|o| o.receipt.state == "completed")
        {
            let evidence_id = observation
                .freehand_evidence
                .as_deref()
                .context("completed FreeHand writer lacks its evidence link")?;
            let evidence: Value = parse(&retained(evidence_id, "writer/freehand-evidence")?)?;
            ensure!(
                evidence["assignment"] == assignment.spec.id
                    && evidence["receipt_object"] == observation.raw,
                "FreeHand writer evidence belongs to a different assignment or receipt"
            );
            let key = (assignment.spec.id.clone(), observation.raw.clone());
            let revisions = completions.get_mut(&key).context(
                "FreeHand writer completion observation lacks a matching retained event",
            )?;
            let revision = revisions
                .pop_front()
                .context("missing completion revision")?;
            witnesses.insert(revision, evidence_id);
            if revisions.is_empty() {
                completions.remove(&key);
            }
            unused_witnesses.remove(evidence_id);
            let result_id = evidence["result_object"]
                .as_str()
                .context("FreeHand writer evidence lacks its result link")?;
            let events_id = evidence["events_object"]
                .as_str()
                .context("FreeHand writer evidence lacks its event stream link")?;
            // The witness, bound below to its committed completion response,
            // names the report and stream; either may share earlier bytes.
            let result = referenced(result_id)?;
            let events = referenced(events_id)?;
            let mut checked = verify_writer(
                assignment,
                &observation.receipt,
                &packet.id,
                &packet.spec.artifact,
                &result,
                &events,
            )?;
            checked["receipt_object"] = json!(observation.raw);
            checked["result_object"] = json!(result_id);
            checked["events_object"] = json!(events_id);
            ensure!(
                checked == evidence,
                "FreeHand writer evidence differs from the retained completion"
            );
            let invocation = observation
                .receipt
                .invocation
                .as_deref()
                .context("FreeHand writer completion lacks its session ID")?;
            ensure!(
                session_streams
                    .insert(invocation, events_id.to_owned())
                    .is_none_or(|prior| prior == events_id),
                "FreeHand invocation already retained a different terminal stream"
            );
        }
    }
    ensure!(
        completions.is_empty(),
        "retained FreeHand writer completion event lacks a matching assignment observation"
    );
    ensure!(
        unused_witnesses.is_empty(),
        "retained FreeHand writer evidence lacks a matching completion observation"
    );
    ensure!(
        preparations.is_empty(),
        "retained preparation lacks its matching assignment"
    );
    // Live handoff, preparation, import and dispatch also read the cached
    // stage, accepted reviews and launch timing.
    record.verify_cache(root, state, true)?;
    verify_committed_history(snapshot, state, &witnesses, &advances.outcomes)?;
    Ok(Verified {
        advances,
        deadlines: record.deadlines(),
        streams: record.streams,
        registered: record.registered,
        strict_review_citations: true,
        findings: record.findings,
        finding_keys: record.finding_keys,
        // Format 9 replay applies the strict rule and never adds to it.
        unresolved_rejections: record.unresolved_rejections,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    const ID: &str = "20261209-181502-e6afda";
    const MODEL: &str = "synthetic-model-1";

    #[test]
    fn pending_transitions_use_the_committed_table() {
        let event = |command: &str| Event {
            operation: "pending".into(),
            command: command.into(),
            actor: "lead".into(),
            at: 0,
            previous_revision: 1,
            revision: 2,
            input_hash: String::new(),
        };
        let neutral = |state: &str| json!({"revision": 2, "state": state, "result": {}});
        for (command, from, to) in [
            ("task accept-commit", "active", "completed"),
            ("task accept-commit", "completed", "completed"),
            ("assignment observe", "cancelled", "cancelled"),
            ("task activate", "active", "active"),
            ("task activate", "completed", "active"),
        ] {
            assert!(
                verify_committed_transition(&event(command), Some(from), to, &neutral(to), None)
                    .is_err(),
                "{command} {from} -> {to}"
            );
        }
        for (command, from, to) in [
            ("task reconcile", "cancelled", "cancelled"),
            ("task activate", "blocked", "active"),
            ("task complete", "active", "completed"),
            ("task cancel", "blocked", "cancelled"),
        ] {
            assert!(
                verify_committed_transition(&event(command), Some(from), to, &neutral(to), None)
                    .is_ok(),
                "{command} {from} -> {to}"
            );
        }
        let selection =
            json!({"model": "synthetic", "transport": "claude-cli", "reasoning": "high"});
        let remaining =
            json!({"execution_agent": "backup", "requested": selection, "state": "active"});
        let exhausted = json!({"execution_agent": null, "requested": null, "state": "blocked"});
        let advance = |result: &Value| {
            let state = result["state"].clone();
            json!({"revision": 2, "state": state, "result": result})
        };
        let check = |result: &Value, derived: Option<&Value>| {
            let next = result["state"].as_str().unwrap_or_default();
            verify_committed_transition(
                &event("task advance-writer"),
                Some("active"),
                next,
                &advance(result),
                derived,
            )
        };
        assert!(check(&remaining, Some(&remaining)).is_ok());
        assert!(check(&exhausted, Some(&exhausted)).is_ok());
        assert!(check(&exhausted, Some(&remaining)).is_err());
        assert!(check(&remaining, Some(&exhausted)).is_err());
        // A claimed result alone never establishes a candidate or exhaustion.
        assert!(check(&exhausted, None).is_err());
        assert!(check(&remaining, None).is_err());
        // An exhausting result must still report a null execution agent.
        let unnamed = json!({"requested": null, "state": "blocked"});
        assert!(check(&unnamed, Some(&exhausted)).is_err());
    }

    /// A committed stage with review packet `p1` sealed on current artifact
    /// `a1`, both registered by earlier revisions.
    fn committed_stage() -> CommittedRecord {
        let spec: PacketSpec = serde_json::from_value(json!({"artifact": "a1", "round": 0,
            "instructions": "Synthetic", "access_policy": "Synthetic", "coverage": {},
            "evidence": [], "neutral_initial": true}))
        .unwrap();
        let mut record = CommittedRecord::default();
        record.artifacts.push("a1".into());
        record.current_artifact = Some("a1".into());
        record.packets.push(("p1".into(), spec));
        record.register("a1");
        record.register("p1");
        record
    }

    fn retained_review(verdict: &str, findings: Value) -> Value {
        json!({"assignment": "review-1", "artifact": "a1", "packet": "p1",
               "verdict": verdict, "findings": findings})
    }

    fn agent(transport: &str) -> profile::Agent {
        profile::Agent {
            model: MODEL.into(),
            transport: transport.into(),
            reasoning: "medium".into(),
        }
    }

    fn receipt(assignment: &str, state: &str, invocation: Option<&str>) -> Receipt {
        serde_json::from_value(json!({"schema_version": 1, "assignment": assignment,
            "state": state, "invocation": invocation, "process_start": null,
            "interface_model": null, "interface_effort": "medium", "observed_model": null,
            "observed_effort": null, "boundary_observations": "Synthetic offline host",
            "exit_code": (state == "completed").then_some(0), "reason": "Synthetic receipt",
            "reconciled": false, "absence_established": false}))
        .unwrap()
    }

    /// Typed owner of the facts that one replayed assignment lends to a
    /// `ReviewTarget` at an import revision.
    struct Replayed {
        id: String,
        role: String,
        state: String,
        packet: String,
        output: String,
        requested: profile::Agent,
        continuation: bool,
        latest: Option<Receipt>,
        agy_chunks: bool,
    }

    impl Replayed {
        fn target(&self) -> ReviewTarget<'_> {
            ReviewTarget {
                id: &self.id,
                role: &self.role,
                state: &self.state,
                packet: &self.packet,
                output_destination: &self.output,
                requested: &self.requested,
                continuation: self.continuation,
                latest: self.latest.as_ref(),
                agy_chunks: self.agy_chunks,
            }
        }
    }

    const OUTPUT: &str = "/records/synthetic/task/host/review-1.json";
    const SESSION: &str = "host-session-review-1";

    /// Assignment `review-1`, which `retained_review` names, requested through
    /// `transport`. Its latest receipt is a completion by `SESSION`.
    fn replayed(role: &str, state: &str, packet: &str, transport: &str) -> Replayed {
        Replayed {
            id: "review-1".into(),
            role: role.into(),
            state: state.into(),
            packet: packet.into(),
            output: OUTPUT.into(),
            requested: agent(transport),
            continuation: false,
            latest: Some(receipt("review-1", "completed", Some(SESSION))),
            agy_chunks: false,
        }
    }

    /// The same assignment as an ordinary native one.
    fn native(role: &str, state: &str, packet: &str) -> Replayed {
        replayed(role, state, packet, "codex-native")
    }

    /// The completed native reviewer of packet `p1`.
    fn reviewer() -> Replayed {
        native("reviewer", "completed", "p1")
    }

    fn refused(outcome: Result<()>, needle: &str) {
        let error = outcome.err().unwrap().to_string();
        assert!(error.contains(needle), "{error}");
    }

    #[test]
    fn incomplete_and_accepted_reviews_share_the_live_eligibility_rule() {
        let blocked = retained_review("blocked", json!([]));
        let pass = retained_review("pass", json!([]));
        let owner = reviewer();
        let target = owner.target();
        let completed = Some(&target);
        // Eligible: a completed reviewer on the sealed packet of the current
        // artifact, with no accepted review. An incomplete review adds none.
        let mut record = committed_stage();
        record.block_review(&blocked, completed).unwrap();
        assert!(record.reviews.is_empty());
        // Each disposition requires its own verdict.
        refused(
            record.block_review(&pass, completed),
            "blocked review verdict",
        );
        refused(
            record.accept_review("r0", blocked.clone(), completed),
            "pass or changes_required",
        );
        // The same reviewer facts refuse both dispositions before any change.
        for (other, needle) in [
            (None, "unknown assignment"),
            (
                Some(native("writer", "completed", "p1")),
                "completed reviewer",
            ),
            (
                Some(native("reviewer", "blocked", "p1")),
                "completed reviewer",
            ),
            (
                Some(native("reviewer", "running", "p1")),
                "completed reviewer",
            ),
            (
                Some(native("reviewer", "completed", "p0")),
                "review packet mismatch",
            ),
        ] {
            let target = other.as_ref().map(Replayed::target);
            refused(record.block_review(&blocked, target.as_ref()), needle);
            refused(
                record.accept_review("r0", pass.clone(), target.as_ref()),
                needle,
            );
        }
        // A review that names an unsealed packet, or an artifact that its
        // packet does not seal, is refused.
        let mut unsealed = blocked.clone();
        unsealed["packet"] = json!("p9");
        let elsewhere = native("reviewer", "completed", "p9");
        refused(
            record.block_review(&unsealed, Some(&elsewhere.target())),
            "unknown packet",
        );
        let mut other = pass.clone();
        other["artifact"] = json!("a0");
        refused(
            record.accept_review("r0", other, completed),
            "stale/mismatched",
        );
        assert!(record.reviews.is_empty());
        // A review of an artifact that is no longer current is refused.
        let mut stale = committed_stage();
        stale.current_artifact = Some("a2".into());
        refused(stale.block_review(&blocked, completed), "stale/mismatched");
        refused(
            stale.accept_review("r0", pass.clone(), completed),
            "stale/mismatched",
        );
        // After an accepted review, neither disposition is eligible again.
        record.accept_review("r1", pass.clone(), completed).unwrap();
        refused(
            record.block_review(&blocked, completed),
            "assignment already has valid review",
        );
        refused(
            record.accept_review("r2", pass, completed),
            "assignment already has valid review",
        );
        assert_eq!(record.reviews.len(), 1);
    }

    #[test]
    fn retained_accepted_reviews_keep_the_live_verdict_rule() {
        let finding = |material: Value| json!({"id": "review-1-F1", "material": material});
        let needle = "pass conflicts with material findings";
        let owner = reviewer();
        let target = owner.target();
        let completed = Some(&target);
        // The shared rule: only a passing verdict excludes material findings.
        refused(check_verdict_findings("pass", true), needle);
        for (verdict, material) in [
            ("pass", false),
            ("changes_required", true),
            ("changes_required", false),
            ("blocked", true),
        ] {
            check_verdict_findings(verdict, material).unwrap();
        }
        // A retained pass with a material finding, or with a finding list
        // whose shape hides that fact, is refused and adds no review.
        for findings in [
            json!([finding(json!(true))]),
            json!([finding(json!(false)), finding(json!(true))]),
            json!([finding(json!("no"))]),
            json!([{"id": "review-1-F1"}]),
            json!({"material": false}),
        ] {
            let mut record = committed_stage();
            let review = retained_review("pass", findings);
            refused(record.accept_review("r1", review, completed), needle);
            assert!(record.reviews.is_empty());
        }
        // Accepted shapes: a pass without material findings, including a
        // historical original without a finding list, and changes_required
        // with or without material findings.
        let mut bare = retained_review("pass", json!([]));
        bare.as_object_mut().unwrap().remove("findings");
        for review in [
            retained_review("pass", json!([])),
            retained_review("pass", json!([finding(json!(false))])),
            bare,
            retained_review("changes_required", json!([finding(json!(true))])),
            retained_review("changes_required", json!([])),
        ] {
            let mut record = committed_stage();
            record.accept_review("r1", review, completed).unwrap();
            assert_eq!(record.reviews.len(), 1);
        }
    }

    /// A complete review in the current specification, as a reviewer returns
    /// it and as the cache keeps it.
    fn current_review(assignment: &str, verdict: &str) -> Value {
        json!({"schema_version": 1, "assignment": assignment, "artifact": "a1",
               "packet": "p1", "verdict": verdict,
               "verification": [{"category": "verified_observation",
                                 "description": "Synthetic offline check", "object": "a1"}],
               "limits": "Synthetic", "findings": [], "fresh_session": "Synthetic session",
               "automatic_context": "None", "tool_boundary": "No tools"})
    }

    fn current_finding(material: bool) -> Value {
        json!({"id": "review-1-F1", "location": "file.txt", "scenario": "Synthetic",
               "evidence": "Synthetic", "uncertainty": "Synthetic", "material": material,
               "recommendation": "Synthetic"})
    }

    fn cached_review(id: &str, spec: &Value) -> Review {
        serde_json::from_value(json!({"id": id, "at": 0, "actor": "lead", "spec": spec})).unwrap()
    }

    #[test]
    fn cached_review_specifications_keep_the_live_verdict_rule() {
        let needle = "pass conflicts with material findings";
        // A record before format 9 compares the fields that decide
        // eligibility, so a historical original keeps its recorded shape.
        let legacy = retained_review("pass", json!([]));
        let pass = current_review("review-1", "pass");
        check_cached_review(&cached_review("r1", &pass), "r1", &legacy, false, false).unwrap();
        // A cached pass may carry a finding that is not material.
        let mut noted = pass.clone();
        noted["findings"] = json!([current_finding(false)]);
        check_cached_review(&cached_review("r1", &noted), "r1", &legacy, false, false).unwrap();
        // The legacy comparison does not read the cached finding list, so the
        // cached specification must satisfy the verdict rule itself.
        let mut conflicting = pass.clone();
        conflicting["findings"] = json!([current_finding(true)]);
        let cached = cached_review("r1", &conflicting);
        refused(
            check_cached_review(&cached, "r1", &legacy, false, false),
            needle,
        );
        // A changes-required review keeps its material finding.
        let mut changes = conflicting.clone();
        changes["verdict"] = json!("changes_required");
        let legacy_changes = retained_review("changes_required", json!([]));
        let cached = cached_review("r1", &changes);
        check_cached_review(&cached, "r1", &legacy_changes, false, false).unwrap();
        // Format 9 compares the complete original and applies the same rule.
        check_cached_review(&cached_review("r1", &pass), "r1", &pass, true, false).unwrap();
        check_cached_review(&cached, "r1", &changes, true, false).unwrap();
        let cached = cached_review("r1", &conflicting);
        refused(
            check_cached_review(&cached, "r1", &conflicting, true, false),
            needle,
        );
        // Membership and the eligibility fields stay bound in both formats.
        let cached = cached_review("r1", &pass);
        refused(
            check_cached_review(&cached, "r2", &legacy, false, false),
            REVIEWS_ERROR,
        );
        refused(
            check_cached_review(&cached, "r1", &legacy_changes, false, false),
            REVIEWS_ERROR,
        );
        refused(
            check_cached_review(&cached, "r1", &legacy, true, false),
            REVIEWS_ERROR,
        );
    }

    #[test]
    fn continuation_reviews_name_their_completed_invocation_in_both_dispositions() {
        let needle = "continuation review fresh_session must name the completed invocation";
        // The shared rule: only a continuation review's session is bound.
        check_continuation_session(true, Some(SESSION), Some(SESSION)).unwrap();
        check_continuation_session(false, Some(SESSION), Some("Observed fresh session")).unwrap();
        check_continuation_session(false, None, None).unwrap();
        for (invocation, fresh) in [
            (Some(SESSION), Some("host-session-other")),
            (Some(SESSION), None),
            (None, Some(SESSION)),
            (None, None),
        ] {
            refused(check_continuation_session(true, invocation, fresh), needle);
        }
        let review = |verdict: &str, fresh: Option<&str>| {
            let mut review = retained_review(verdict, json!([]));
            if let Some(fresh) = fresh {
                review["fresh_session"] = json!(fresh);
            }
            review
        };
        // A continuation replacement whose latest receipt is its completion.
        let mut replacement = reviewer();
        replacement.continuation = true;
        let replacement = replacement.target();
        for fresh in [Some("host-session-other"), Some("Synthetic session"), None] {
            let mut record = committed_stage();
            refused(
                record.accept_review("r1", review("pass", fresh), Some(&replacement)),
                needle,
            );
            refused(
                record.block_review(&review("blocked", fresh), Some(&replacement)),
                needle,
            );
            assert!(record.reviews.is_empty());
        }
        // Controls: both dispositions of a review that names the completed
        // invocation replay.
        let mut record = committed_stage();
        record
            .block_review(&review("blocked", Some(SESSION)), Some(&replacement))
            .unwrap();
        record
            .accept_review("r1", review("pass", Some(SESSION)), Some(&replacement))
            .unwrap();
        // An ordinary assignment keeps whatever session observation its
        // review recorded, including a historical original without one.
        let ordinary = reviewer();
        for fresh in [Some("Synthetic session"), Some("host-session-other"), None] {
            let mut record = committed_stage();
            record
                .block_review(&review("blocked", fresh), Some(&ordinary.target()))
                .unwrap();
            record
                .accept_review("r1", review("pass", fresh), Some(&ordinary.target()))
                .unwrap();
        }
    }

    const PLAIN: &str = "review import";
    const CHUNKED: &str = "review import-chunked";
    const FREEHAND: &str = "review import-freehand";
    const EVENTS: &str = "/records/synthetic/task/host/events.ndjson";
    const RETRY: &str = "20261209-181503-aaaaba";

    /// A synthetic object store in the system temporary area: object files
    /// named by digest, as storage keeps them, and their registered kinds.
    struct Store {
        _tmp: tempfile::TempDir,
        root: PathBuf,
        objects: BTreeMap<String, String>,
    }

    impl Store {
        fn new() -> Self {
            let tmp = tempfile::tempdir().unwrap();
            let root = tmp.path().canonicalize().unwrap();
            fs::create_dir(root.join("objects")).unwrap();
            Self {
                _tmp: tmp,
                root,
                objects: BTreeMap::new(),
            }
        }

        /// Store bytes under their digest. The registry keeps a first kind.
        fn put(&mut self, bytes: &[u8], kind: &str) -> String {
            let id = hash(bytes);
            fs::write(self.root.join("objects").join(&id), bytes).unwrap();
            self.objects
                .entry(id.clone())
                .or_insert_with(|| kind.into());
            id
        }

        /// Replay one committed import against the assignments prepared by
        /// its revision, as either replay branch does.
        fn replay(
            &self,
            record: &mut CommittedRecord,
            command: &str,
            import: &Committed,
            typed: bool,
            targets: &[ReviewTarget<'_>],
        ) -> Result<Option<String>> {
            record.review_import(
                &Retained {
                    root: &self.root,
                    objects: &self.objects,
                },
                &CommittedImport {
                    command,
                    request: &import.request,
                    result: &import.result,
                },
                typed,
                targets,
            )
        }
    }

    /// The stream of one fresh session `id` whose terminal summary is `summary`.
    fn terminal_stream(id: &str, summary: &[u8]) -> Vec<u8> {
        let path = format!("/state/sessions/{id}");
        let (mut first, mut last) = (session(), result());
        first["id"] = json!(id);
        first["path"] = json!(path);
        last["session"] = json!(path);
        last["summary"] = json!(std::str::from_utf8(summary).unwrap());
        stream(&[first, last])
    }

    /// The completed FreeHand reviewer `review-1`, whose latest receipt is a
    /// completion by the FreeHand session `session`.
    fn freehand_reviewer(session: &str) -> Replayed {
        let mut owner = replayed("reviewer", "completed", "p1", profile::FREEHAND_TRANSPORT);
        owner.latest = Some(receipt("review-1", "completed", Some(session)));
        owner
    }

    /// One review import as an operation commits it: the exact request and
    /// the committed result.
    #[derive(Clone)]
    struct Committed {
        request: Vec<u8>,
        result: Value,
    }

    impl Committed {
        fn original(validation: &str) -> &'static str {
            if validation == "valid_structure_only" {
                "review"
            } else {
                "original"
            }
        }

        /// A FreeHand import as live import commits it: `terminal` and the
        /// stream of `owner`'s completed session are retained, and the
        /// production check derives the evidence.
        fn freehand(
            store: &mut Store,
            owner: &Replayed,
            terminal: &[u8],
            validation: &str,
        ) -> Self {
            let session = owner.target().latest_invocation().unwrap().to_owned();
            let events = terminal_stream(&session, terminal);
            let paths = Import {
                result: owner.output.clone().into(),
                events: EVENTS.into(),
                artifact_reference: false,
                packet_reference: false,
            };
            let mut evidence = verify(&paths, &owner.target(), terminal, &events).unwrap();
            evidence["events_object"] = json!(store.put(&events, "review/freehand-events"));
            let mut result = json!({"validation": validation});
            result[Self::original(validation)] = json!(store.put(terminal, "review/raw-original"));
            let request = encoded(&json!({"result": owner.output, "events": EVENTS})).unwrap();
            let mut committed = Self { request, result };
            committed.evidence(store, evidence);
            committed
        }

        /// Commit `evidence` as the transport evidence this import names.
        fn evidence(&mut self, store: &mut Store, evidence: Value) {
            let id = store.put(&encoded(&evidence).unwrap(), "review/freehand-evidence");
            self.result["freehand_evidence_object"] = json!(id);
            self.result["freehand_evidence"] = evidence;
        }

        /// A plain or chunked import whose retained original is `review`. A
        /// plain request is the review itself; a chunked one names host files.
        fn review(store: &mut Store, command: &str, review: &Value, validation: &str) -> Self {
            let raw = encoded(review).unwrap();
            let mut result = json!({"validation": validation});
            result[Self::original(validation)] = json!(store.put(&raw, "review/raw-original"));
            let request = if command == PLAIN {
                raw
            } else {
                encoded(&json!({"result": OUTPUT, "input": EVENTS, "events": EVENTS})).unwrap()
            };
            Self { request, result }
        }

        /// A plain import of exactly these bytes, which live import retains
        /// as its original whatever it decides about them.
        fn raw(store: &mut Store, bytes: &[u8], validation: &str) -> Self {
            let mut result = json!({"validation": validation});
            result[Self::original(validation)] = json!(store.put(bytes, "review/raw-original"));
            Self {
                request: bytes.to_vec(),
                result,
            }
        }

        /// Commit `evidence` as the chunk transport evidence that this
        /// accepted import names inline and as a registered object.
        fn chunk_evidence(&mut self, store: &mut Store, evidence: Value) {
            let id = store.put(&encoded(&evidence).unwrap(), "review/agy-chunk-evidence");
            self.result["agy_evidence_object"] = json!(id);
            self.result["agy_chunk_evidence"] = evidence;
        }
    }

    const CONVERSATION: &str = "11111111-2222-4333-8444-555555555555";

    /// A stage whose review packet and frozen artifact are stored objects, as
    /// the chunk plan reads them: one source file, its manifest and the
    /// sealed packet body, each under its digest.
    struct ChunkStage {
        artifact: String,
        packet: String,
        spec: PacketSpec,
    }

    impl ChunkStage {
        fn new(store: &mut Store, access_policy: &str) -> Self {
            let source = b"Synthetic frozen source\n";
            let object = store.put(source, "artifact/source");
            let manifest = json!({"schema_version": 1, "head": "", "base": "", "status": "",
                "index": "", "omissions": {}, "quiescence": "Synthetic",
                "consistency_limit": "Synthetic",
                "entries": [{"path": "file.txt", "kind": "file", "mode": 420,
                    "size": source.len(), "object": object, "index_object": null,
                    "index_mode": null, "head_object": null, "head_mode": null,
                    "base_object": null, "base_mode": null, "provenance": "Synthetic"}]});
            let artifact = store.put(&encoded(&manifest).unwrap(), "artifact/manifest");
            let spec = json!({"artifact": artifact, "round": 0, "instructions": "Synthetic",
                "access_policy": access_policy, "coverage": {}, "evidence": [],
                "neutral_initial": true});
            let spec: PacketSpec = serde_json::from_value(spec).unwrap();
            let body = json!({"schema_version": 1, "requirements": [],
                "authority_boundaries": [], "packet": &spec});
            let packet = store.put(&encoded(&body).unwrap(), "packet/common-body");
            Self {
                artifact,
                packet,
                spec,
            }
        }

        /// The committed stage: this packet sealed on its current artifact,
        /// both registered by earlier revisions.
        fn record(&self) -> CommittedRecord {
            let mut record = CommittedRecord::default();
            record.artifacts.push(self.artifact.clone());
            record.current_artifact = Some(self.artifact.clone());
            let sealed = (self.packet.clone(), self.spec.clone());
            record.packets.push(sealed);
            record.register(&self.artifact);
            record.register(&self.packet);
            record
        }

        /// The completed Antigravity reviewer `review-1` of this packet, whose
        /// latest receipt is a completion by `CONVERSATION`.
        fn reviewer(&self, chunked_launch: bool) -> Replayed {
            let packet = self.packet.as_str();
            let mut owner = replayed("reviewer", "completed", packet, profile::AGY_TRANSPORT);
            owner.latest = Some(receipt("review-1", "completed", Some(CONVERSATION)));
            owner.agy_chunks = chunked_launch;
            owner
        }

        fn subject<'a>(&'a self, assignment: &'a str) -> agy_review::Subject<'a> {
            agy_review::Subject {
                assignment,
                packet: &self.packet,
                artifact: &self.artifact,
            }
        }

        /// A final review by `review-1` that echoes every position witness of
        /// its chunk plan, as live chunked import requires.
        fn review(&self, store: &Store, verdict: &str) -> Value {
            let plan = agy_review::retained_plan(&store.root, &self.subject("review-1"));
            let (witnesses, _) = plan.unwrap();
            let mut entries = Vec::new();
            for witness in witnesses {
                let mut entry = json!({"category": "verified_observation"});
                entry["description"] = json!(witness);
                entry["object"] = json!(self.artifact);
                entries.push(entry);
            }
            let mut review = current_review("review-1", verdict);
            review["artifact"] = json!(self.artifact);
            review["packet"] = json!(self.packet);
            review["verification"] = json!(entries);
            review
        }

        /// The transport evidence that live import commits for `assignment`:
        /// the turn digests of its chunk plan, with synthetic digests for the
        /// host files that no import retains.
        fn evidence(&self, store: &Store, assignment: &str) -> Value {
            let plan = agy_review::retained_plan(&store.root, &self.subject(assignment));
            let (_, turns) = plan.unwrap();
            serde_json::to_value(agy_review::ChunkEvidence {
                invocation: CONVERSATION.into(),
                input_sha256: hash(b"Synthetic sent stream"),
                events_sha256: hash(b"Synthetic received stream"),
                generation_sha256: hash(b"Synthetic generation record"),
                turn_sha256: turns,
            })
            .unwrap()
        }
    }

    #[test]
    fn retained_import_dispositions_are_decoded_exhaustively_for_their_command() {
        use ImportOutcome::{Accepted, Incomplete, Rejected};
        let missing = "lacks its review disposition";
        let unknown = "records an unknown review disposition";
        let never = "records a rejected disposition";
        // The dispositions that live import commits, by command.
        for (command, validation, expected) in [
            (PLAIN, "valid_structure_only", Ok(Accepted)),
            (PLAIN, "incomplete", Ok(Incomplete)),
            (PLAIN, "rejected", Ok(Rejected)),
            (FREEHAND, "valid_structure_only", Ok(Accepted)),
            (FREEHAND, "incomplete", Ok(Incomplete)),
            (FREEHAND, "rejected", Ok(Rejected)),
            (CHUNKED, "valid_structure_only", Ok(Accepted)),
            (CHUNKED, "incomplete", Ok(Incomplete)),
            (CHUNKED, "rejected", Err(never)),
        ] {
            let decoded = ImportOutcome::decode(command, &json!({"validation": validation}));
            match expected {
                Ok(outcome) => assert_eq!(decoded.unwrap(), outcome, "{command} {validation}"),
                Err(needle) => refused(decoded.map(drop), needle),
            }
        }
        // A missing disposition, or any other value, decodes for no command.
        let absent = [
            (json!({}), missing),
            (json!({"validation": null}), missing),
            (json!({"validation": true}), missing),
            (json!({"validation": ["rejected"]}), missing),
            (json!({"validation": ""}), unknown),
            (json!({"validation": "accepted"}), unknown),
            (json!({"validation": "Rejected"}), unknown),
            (json!({"validation": "valid_structure_only "}), unknown),
        ];
        for command in [PLAIN, CHUNKED, FREEHAND] {
            for (result, needle) in &absent {
                refused(ImportOutcome::decode(command, result).map(drop), needle);
            }
        }
        let native = reviewer();
        let freehand = freehand_reviewer(ID);
        let mut launched = replayed("reviewer", "completed", "p1", profile::AGY_TRANSPORT);
        launched.agy_chunks = true;
        for typed in [false, true] {
            let mut store = Store::new();
            let review = current_review("review-1", "pass");
            let terminal = encoded(&review).unwrap();
            let unusable = b"Synthetic output that is not a review";
            let plain = Committed::review(&mut store, PLAIN, &review, "valid_structure_only");
            let streamed =
                Committed::freehand(&mut store, &freehand, &terminal, "valid_structure_only");
            for (command, import, owner) in
                [(PLAIN, &plain, &native), (FREEHAND, &streamed, &freehand)]
            {
                // Control: the committed disposition replays.
                let mut record = committed_stage();
                store
                    .replay(&mut record, command, import, typed, &[owner.target()])
                    .unwrap();
                assert_eq!(record.reviews.len(), 1);
                // The same import under a missing or unknown disposition is
                // refused before anything is read from its result.
                for (validation, needle) in [
                    (None, missing),
                    (Some(json!(null)), missing),
                    (Some(json!("accepted")), unknown),
                    (Some(json!("VALID_STRUCTURE_ONLY")), unknown),
                ] {
                    let mut changed = import.clone();
                    let fields = changed.result.as_object_mut().unwrap();
                    match validation {
                        Some(value) => fields.insert("validation".into(), value),
                        None => fields.remove("validation"),
                    };
                    let mut record = committed_stage();
                    let targets = [owner.target()];
                    let outcome = store.replay(&mut record, command, &changed, typed, &targets);
                    refused(outcome.map(drop), needle);
                    assert!(record.reviews.is_empty() && record.streams.is_empty());
                }
            }
            // Controls: a plain and a FreeHand import each retain a
            // legitimate rejection, here a pass that carries a material
            // finding and an output that is not a review.
            let mut conflicting = review.clone();
            conflicting["findings"] = json!([current_finding(true)]);
            let rejected = Committed::review(&mut store, PLAIN, &conflicting, "rejected");
            let output = Committed::freehand(&mut store, &freehand, unusable, "rejected");
            for (command, import, owner) in
                [(PLAIN, &rejected, &native), (FREEHAND, &output, &freehand)]
            {
                let mut record = committed_stage();
                let targets = [owner.target()];
                let outcome = store.replay(&mut record, command, import, typed, &targets);
                assert_eq!(outcome.unwrap(), None);
                assert!(record.reviews.is_empty());
            }
            // A chunked import never commits a rejection, whatever reviewer
            // its retained original names.
            let chunked = Committed::review(&mut store, CHUNKED, &review, "rejected");
            for owner in [&launched, &native] {
                let mut record = committed_stage();
                let targets = [owner.target()];
                let outcome = store.replay(&mut record, CHUNKED, &chunked, typed, &targets);
                refused(outcome.map(drop), never);
                assert!(record.reviews.is_empty());
            }
        }
    }

    #[test]
    fn freehand_artifact_reference_replays_only_when_the_request_enables_it() {
        let mut review = current_review("review-1", "pass");
        review["verification"][0]["object"] = json!("reviewed-artifact");
        let raw = encoded(&review).unwrap();
        let owner = freehand_reviewer(ID);
        let targets = [owner.target()];
        let mut store = Store::new();
        let legacy_rejection = Committed::freehand(&mut store, &owner, &raw, "rejected");
        let with_reference = |mut import: Committed| {
            let mut request: Value = parse(&import.request).unwrap();
            request["artifact_reference"] = json!(true);
            import.request = encoded(&request).unwrap();
            import
        };
        let accepted = with_reference(Committed::freehand(
            &mut store,
            &owner,
            &raw,
            "valid_structure_only",
        ));
        for typed in [false, true] {
            let mut record = committed_stage();
            store
                .replay(&mut record, FREEHAND, &legacy_rejection, typed, &targets)
                .unwrap();
            assert!(record.reviews.is_empty());

            let mut record = committed_stage();
            store
                .replay(&mut record, FREEHAND, &accepted, typed, &targets)
                .unwrap();
            assert_eq!(record.reviews.len(), 1);
            assert_eq!(record.reviews[0].1["verification"][0]["object"], "a1");
            assert!(record.registered.contains("a1"));
            assert!(!record.legacy_cited.contains("reviewed-artifact"));

            let mut record = committed_stage();
            let incorrectly_rejected = with_reference(legacy_rejection.clone());
            refused(
                store
                    .replay(
                        &mut record,
                        FREEHAND,
                        &incorrectly_rejected,
                        typed,
                        &targets,
                    )
                    .map(drop),
                "live import would have accepted it",
            );
        }
    }

    #[test]
    fn freehand_packet_reference_requires_its_committed_opt_in_and_owner_packet() {
        let packet = "0123456789abcdef".repeat(4);
        let reference = "packet-0123456789abcdef";
        let wrong_reference = "packet-0123456789abcdee";
        let mut owner = freehand_reviewer(ID);
        owner.packet.clone_from(&packet);
        let targets = [owner.target()];
        let stage = || {
            let mut record = committed_stage();
            record.packets[0].0.clone_from(&packet);
            record.register(&packet);
            record
        };
        let mut store = Store::new();
        let with_packet_reference = |mut import: Committed| {
            let mut request: Value = parse(&import.request).unwrap();
            request["packet_reference"] = json!(true);
            import.request = encoded(&request).unwrap();
            import
        };
        for (value, opt_in, matches) in [
            (packet.as_str(), false, true),
            (reference, false, false),
            (reference, true, true),
            (wrong_reference, true, false),
        ] {
            let mut review = current_review("review-1", "pass");
            review["packet"] = json!(value);
            let raw = encoded(&review).unwrap();
            let outcome = if matches {
                "valid_structure_only"
            } else {
                "rejected"
            };
            let mut import = Committed::freehand(&mut store, &owner, &raw, outcome);
            if opt_in {
                import = with_packet_reference(import);
            }
            for typed in [false, true] {
                let mut record = stage();
                store
                    .replay(&mut record, FREEHAND, &import, typed, &targets)
                    .unwrap();
                if matches {
                    assert_eq!(record.reviews[0].1["packet"], packet);
                } else {
                    assert!(record.reviews.is_empty());
                    let mut forged = import.clone();
                    forged.result["review"] = forged.result["original"].take();
                    forged.result["validation"] = json!("valid_structure_only");
                    refused(
                        store
                            .replay(&mut stage(), FREEHAND, &forged, typed, &targets)
                            .map(drop),
                        "review packet mismatch",
                    );
                }
            }
        }

        let later = store.put(
            b"Evidence registered only at a later revision",
            "operation/input-original",
        );
        let mut review = current_review("review-1", "pass");
        review["packet"] = json!(reference);
        review["verification"][0]["object"] = json!(later);
        let raw = encoded(&review).unwrap();
        let import = with_packet_reference(Committed::freehand(
            &mut store,
            &owner,
            &raw,
            "valid_structure_only",
        ));
        for typed in [false, true] {
            refused(
                store
                    .replay(&mut stage(), FREEHAND, &import, typed, &targets)
                    .map(drop),
                "evidence object not frozen",
            );
            let mut prior = stage();
            prior.register(&later);
            store
                .replay(&mut prior, FREEHAND, &import, typed, &targets)
                .unwrap();
        }
    }

    #[test]
    fn freehand_reference_replay_requires_the_current_review_structure() {
        let owner = freehand_reviewer(ID);
        let targets = [owner.target()];
        let mut store = Store::new();
        for (entry, expected) in [
            (
                json!({"category":"verified_observation", "description":"test", "object":42}),
                "expected a string",
            ),
            (
                json!({"category":"invalid", "description":"test", "object":"reviewed-artifact"}),
                "retained review differs from the live review structure",
            ),
        ] {
            let mut review = current_review("review-1", "pass");
            review["verification"][0] = entry;
            let raw = encoded(&review).unwrap();
            let mut import = Committed::freehand(&mut store, &owner, &raw, "valid_structure_only");
            let mut request: Value = parse(&import.request).unwrap();
            request["artifact_reference"] = json!(true);
            import.request = encoded(&request).unwrap();
            for typed in [false, true] {
                refused(
                    store
                        .replay(&mut committed_stage(), FREEHAND, &import, typed, &targets)
                        .map(drop),
                    expected,
                );
            }
        }

        let mut review = current_review("review-1", "pass");
        review["verification"][0]["object"] = json!("reviewed-artifact");
        review["findings"] = json!([current_finding(false)]);
        let raw = encoded(&review).unwrap();
        let mut import = Committed::freehand(&mut store, &owner, &raw, "valid_structure_only");
        let mut request: Value = parse(&import.request).unwrap();
        request["artifact_reference"] = json!(true);
        import.request = encoded(&request).unwrap();
        for typed in [false, true] {
            let mut record = committed_stage();
            record.findings.insert("review-1-F1".to_owned());
            refused(
                store
                    .replay(&mut record, FREEHAND, &import, typed, &targets)
                    .map(drop),
                "duplicate finding identity",
            );
            assert!(record.reviews.is_empty());
        }
    }

    #[test]
    fn chunked_imports_bind_their_request_and_accepted_transport_evidence() {
        let evidence_error = "differs from its committed transport evidence";
        let request_error = "is not a chunked import request";
        let schema_error = "not in the committed evidence schema";
        let digest_error = "is not a SHA-256 digest";
        let plan_error = "turn digests differ from the chunk plan";
        let other_conversation = "11111111-2222-4333-8444-666666666666";
        for typed in [false, true] {
            // A packet sealed with the chunk policy, and an ordinary packet
            // whose reviewer selected chunking at launch.
            for (access_policy, chunked_launch) in
                [(agy_review::POLICY, false), ("Synthetic", true)]
            {
                let mut store = Store::new();
                let stage = ChunkStage::new(&mut store, access_policy);
                let owner = stage.reviewer(chunked_launch);
                let targets = [owner.target()];
                let pass = stage.review(&store, "pass");
                let blocked = stage.review(&store, "blocked");
                let evidence = stage.evidence(&store, "review-1");
                // Control: an accepted import whose registered evidence is
                // the inline evidence and the chunk plan of its reviewer.
                let mut accepted =
                    Committed::review(&mut store, CHUNKED, &pass, "valid_structure_only");
                accepted.chunk_evidence(&mut store, evidence.clone());
                let mut record = stage.record();
                let changed = store.replay(&mut record, CHUNKED, &accepted, typed, &targets);
                assert_eq!(changed.unwrap(), None);
                assert_eq!(record.reviews.len(), 1);
                // Control: a historical incomplete import names no evidence
                // reference, and none is required of it.
                let incomplete = Committed::review(&mut store, CHUNKED, &blocked, "incomplete");
                assert!(incomplete.result.get("agy_evidence_object").is_none());
                assert!(incomplete.result.get("agy_chunk_evidence").is_none());
                let mut record = stage.record();
                let changed = store.replay(&mut record, CHUNKED, &incomplete, typed, &targets);
                assert_eq!(changed.unwrap().as_deref(), Some("review-1"));
                assert!(record.reviews.is_empty());
                let attempt = |store: &Store,
                               import: &Committed,
                               targets: &[ReviewTarget<'_>],
                               needle: &str| {
                    let mut record = stage.record();
                    let outcome = store.replay(&mut record, CHUNKED, import, typed, targets);
                    refused(outcome.map(drop), needle);
                    assert!(record.reviews.is_empty());
                };
                // A current incomplete import also names the evidence live
                // import registered, which replay verifies and registers at
                // the import's revision. A later format 9 review by another
                // reviewer that cites that object then replays as live
                // accepted it. After the historical shape it is refused,
                // although the final registry holds the object.
                let mut registering = incomplete.clone();
                registering.chunk_evidence(&mut store, evidence.clone());
                let cited = registering.result["agy_evidence_object"]
                    .as_str()
                    .unwrap()
                    .to_owned();
                let mut second = native("reviewer", "completed", &stage.packet);
                second.id = "review-2".into();
                let mut citing = current_review("review-2", "pass");
                citing["artifact"] = json!(stage.artifact);
                citing["packet"] = json!(stage.packet);
                citing["verification"][0]["object"] = json!(cited);
                let later = Committed::review(&mut store, PLAIN, &citing, "valid_structure_only");
                for (import, registers) in [(&incomplete, false), (&registering, true)] {
                    let mut record = stage.record();
                    let changed = store.replay(&mut record, CHUNKED, import, typed, &targets);
                    assert_eq!(changed.unwrap().as_deref(), Some("review-1"));
                    assert_eq!(record.registered.contains(&cited), registers);
                    let next = [second.target()];
                    let outcome = store.replay(&mut record, PLAIN, &later, typed, &next);
                    if typed && !registers {
                        refused(outcome.map(drop), "evidence object not frozen");
                        assert!(record.reviews.is_empty());
                    } else {
                        assert_eq!(outcome.unwrap(), None);
                        assert_eq!(record.reviews.len(), 1);
                    }
                }
                // Incomplete evidence, when named, is held to the accepted
                // checks: an inline copy without its object, or evidence of
                // another conversation, is refused.
                let mut inline_only = registering.clone();
                let fields = inline_only.result.as_object_mut().unwrap();
                fields.remove("agy_evidence_object");
                attempt(&store, &inline_only, &targets, evidence_error);
                let mut foreign = registering.clone();
                let mut other = evidence.clone();
                other["invocation"] = json!(other_conversation);
                foreign.chunk_evidence(&mut store, other);
                let needle = "other than its reviewer's completed conversation";
                attempt(&store, &foreign, &targets, needle);
                // Both dispositions bind the request shape, the registered
                // result and the reviewer's successful completion.
                let mut failed = stage.reviewer(chunked_launch);
                let mut latest = serde_json::to_value(&failed.latest).unwrap();
                latest["exit_code"] = json!(7);
                failed.latest = serde_json::from_value(latest).unwrap();
                let elsewhere = "/records/synthetic/task/host/other.json";
                for import in [&accepted, &incomplete] {
                    for (request, needle) in [
                        (json!({"result": OUTPUT, "events": EVENTS}), request_error),
                        (
                            json!({"result": OUTPUT, "input": EVENTS, "events": EVENTS,
                                   "extra": true}),
                            request_error,
                        ),
                        (json!("Synthetic request"), request_error),
                        (
                            json!({"result": elsewhere, "input": EVENTS, "events": EVENTS}),
                            "requires the registered result",
                        ),
                    ] {
                        let mut changed = import.clone();
                        changed.request = encoded(&request).unwrap();
                        attempt(&store, &changed, &targets, needle);
                    }
                    attempt(&store, import, &[failed.target()], "exit zero required");
                    attempt(&store, import, &[], "names an unknown assignment");
                }
                // Missing evidence: the accepted result names no evidence
                // object, or carries no inline evidence.
                let mut unnamed = accepted.clone();
                let fields = unnamed.result.as_object_mut().unwrap();
                fields.remove("agy_evidence_object");
                attempt(
                    &store,
                    &unnamed,
                    &targets,
                    "lacks its committed transport evidence",
                );
                let mut bare = accepted.clone();
                let fields = bare.result.as_object_mut().unwrap();
                fields.remove("agy_chunk_evidence");
                attempt(&store, &bare, &targets, evidence_error);
                // Inconsistent evidence: the inline copy differs from the
                // registered object.
                let mut inline = accepted.clone();
                inline.result["agy_chunk_evidence"]["invocation"] = json!(other_conversation);
                attempt(&store, &inline, &targets, evidence_error);
                // Inline and registered evidence agree, but a stored fact
                // differs from retained history: the plan of another
                // assignment or of another sealed packet, another invocation,
                // a malformed digest, or another evidence shape.
                let other_packet = ChunkStage::new(&mut store, "Synthetic other packet");
                let mut reversed = evidence["turn_sha256"].as_array().unwrap().clone();
                reversed.reverse();
                let mut partial = evidence.clone();
                let fields = partial.as_object_mut().unwrap();
                fields.remove("generation_sha256");
                let mut cases = vec![
                    (stage.evidence(&store, "review-2"), plan_error),
                    (other_packet.evidence(&store, "review-1"), plan_error),
                    (partial, schema_error),
                ];
                for (field, value, needle) in [
                    (
                        "invocation",
                        json!(other_conversation),
                        "other than its reviewer's completed conversation",
                    ),
                    ("input_sha256", json!("synthetic"), digest_error),
                    (
                        "events_sha256",
                        json!(hash(b"Synthetic").to_uppercase()),
                        digest_error,
                    ),
                    ("generation_sha256", json!(""), digest_error),
                    ("turn_sha256", json!([]), plan_error),
                    ("turn_sha256", json!(reversed), plan_error),
                    ("turn_sha256", json!("none"), schema_error),
                    ("response_sha256", json!(hash(b"Synthetic")), schema_error),
                ] {
                    let mut changed = evidence.clone();
                    changed[field] = value;
                    cases.push((changed, needle));
                }
                for (changed, needle) in cases {
                    let mut import = accepted.clone();
                    import.chunk_evidence(&mut store, changed);
                    attempt(&store, &import, &targets, needle);
                }
                // The accepted original lacks a position witness of the plan.
                let mut unwitnessed = pass.clone();
                unwitnessed["verification"]
                    .as_array_mut()
                    .unwrap()
                    .remove(0);
                let mut import =
                    Committed::review(&mut store, CHUNKED, &unwitnessed, "valid_structure_only");
                import.chunk_evidence(&mut store, evidence.clone());
                attempt(&store, &import, &targets, "lacks a position witness");
                // An incomplete original is held to the same witnesses, which
                // live import checked before either disposition, whether or
                // not it names transport evidence.
                let mut unwitnessed = blocked.clone();
                unwitnessed["verification"]
                    .as_array_mut()
                    .unwrap()
                    .remove(0);
                let import = Committed::review(&mut store, CHUNKED, &unwitnessed, "incomplete");
                attempt(&store, &import, &targets, "lacks a position witness");
                // Witnesses of another assignment's plan are not this plan's.
                let foreign = {
                    let plan = agy_review::retained_plan(&store.root, &stage.subject("review-2"));
                    let (witnesses, _) = plan.unwrap();
                    let mut review = blocked.clone();
                    for (entry, witness) in review["verification"]
                        .as_array_mut()
                        .unwrap()
                        .iter_mut()
                        .zip(witnesses)
                    {
                        entry["description"] = json!(witness);
                    }
                    review
                };
                let import = Committed::review(&mut store, CHUNKED, &foreign, "incomplete");
                attempt(
                    &store,
                    &import,
                    &targets,
                    "invalid or repeated position witness",
                );
                // Both dispositions bind a completed invocation that is a CLI
                // conversation UUID.
                let mut unnamed = stage.reviewer(chunked_launch);
                unnamed.latest = Some(receipt("review-1", "completed", Some(SESSION)));
                for import in [&accepted, &incomplete] {
                    attempt(&store, import, &[unnamed.target()], "CLI conversation UUID");
                }
                // The registered evidence must be the exact bytes that live
                // import encoded. Equal JSON in another encoding is refused,
                // while the inline evidence is unchanged.
                let mut padded = encoded(&evidence).unwrap();
                padded.push(b'\n');
                for bytes in [serde_json::to_vec_pretty(&evidence).unwrap(), padded] {
                    assert_eq!(serde_json::from_slice::<Value>(&bytes).unwrap(), evidence);
                    let mut import = accepted.clone();
                    let id = store.put(&bytes, "review/agy-chunk-evidence");
                    import.result["agy_evidence_object"] = json!(id);
                    attempt(&store, &import, &targets, evidence_error);
                }
                // The evidence bytes are stored but were never registered.
                let id = accepted.result["agy_evidence_object"]
                    .as_str()
                    .unwrap()
                    .to_owned();
                let kind = store.objects.remove(&id).unwrap();
                attempt(
                    &store,
                    &accepted,
                    &targets,
                    "lacks its registered transport evidence",
                );
                store.objects.insert(id.clone(), kind);
                // The registered evidence no longer hashes to its ID.
                let path = store.root.join("objects").join(&id);
                let intact = fs::read(&path).unwrap();
                fs::write(&path, b"Synthetic damaged evidence").unwrap();
                attempt(&store, &accepted, &targets, "object hash mismatch");
                fs::write(&path, intact).unwrap();
                // Control: the original and its exact evidence bytes stay
                // usable when those bytes were first registered under another
                // kind; the exact-bytes rule reads bytes, never the kind. The
                // incomplete import replays beside it.
                for kind in store.objects.values_mut() {
                    *kind = "artifact/source".into();
                }
                let mut record = stage.record();
                store
                    .replay(&mut record, CHUNKED, &accepted, typed, &targets)
                    .unwrap();
                assert_eq!(record.reviews.len(), 1);
                let mut record = stage.record();
                let changed = store.replay(&mut record, CHUNKED, &incomplete, typed, &targets);
                assert_eq!(changed.unwrap().as_deref(), Some("review-1"));
            }
        }
    }

    #[test]
    fn freehand_evidence_binds_a_registered_hash_verified_stream() {
        let pass = encoded(&current_review("review-1", "pass")).unwrap();
        let blocked = encoded(&current_review("review-1", "blocked")).unwrap();
        let owner = freehand_reviewer(ID);
        let key = ("review-1".to_owned(), ID.to_owned());
        for typed in [false, true] {
            for (terminal, validation, moved) in [
                (pass.as_slice(), "valid_structure_only", None),
                (blocked.as_slice(), "incomplete", Some("review-1")),
                (
                    b"Synthetic output that is not a review".as_slice(),
                    "rejected",
                    None,
                ),
            ] {
                // Control: the evidence that live import derives replays in
                // every disposition and fixes its registered stream.
                let mut store = Store::new();
                let import = Committed::freehand(&mut store, &owner, terminal, validation);
                let evidence = import.result["freehand_evidence"].clone();
                let stream_id = evidence["events_object"].as_str().unwrap().to_owned();
                assert_eq!(evidence["events_sha256"], stream_id);
                let mut record = committed_stage();
                let changed = store
                    .replay(&mut record, FREEHAND, &import, typed, &[owner.target()])
                    .unwrap();
                assert_eq!(changed.as_deref(), moved);
                assert_eq!(record.streams[&key], stream_id);
                let attempt = |store: &Store, import: &Committed, needle: &str| {
                    let mut record = committed_stage();
                    let targets = [owner.target()];
                    let outcome = store.replay(&mut record, FREEHAND, import, typed, &targets);
                    refused(outcome.map(drop), needle);
                    assert!(record.streams.is_empty());
                };
                // The evidence names no stream object.
                let mut unnamed = import.clone();
                let mut changed = evidence.clone();
                changed.as_object_mut().unwrap().remove("events_object");
                unnamed.evidence(&mut store, changed);
                attempt(&store, &unnamed, "lacks its terminal stream object");
                // The named object is registered and intact, but it is not
                // the stream that the digest names.
                let mut renamed = import.clone();
                let mut changed = evidence.clone();
                changed["events_object"] =
                    json!(store.put(b"Synthetic unrelated object", "artifact/source"));
                renamed.evidence(&mut store, changed);
                attempt(&store, &renamed, "other than its stream digest");
                // Object and digest both name another registered stream of
                // the same session, which the retained result did not end.
                let other = terminal_stream(ID, b"Synthetic substituted result");
                let other = store.put(&other, "review/freehand-events");
                let mut substituted = import.clone();
                let mut changed = evidence.clone();
                changed["events_object"] = json!(other);
                changed["events_sha256"] = json!(other);
                substituted.evidence(&mut store, changed);
                attempt(
                    &store,
                    &substituted,
                    "differs from its committed transport evidence",
                );
                // The stream bytes are stored but were never registered.
                let kind = store.objects.remove(&stream_id).unwrap();
                attempt(&store, &import, "lacks its registered terminal stream");
                store.objects.insert(stream_id.clone(), kind);
                // The registered stream no longer hashes to its ID.
                let path = store.root.join("objects").join(&stream_id);
                let intact = fs::read(&path).unwrap();
                fs::write(&path, b"Synthetic damaged stream").unwrap();
                attempt(&store, &import, "object hash mismatch");
                fs::write(&path, intact).unwrap();
                // The registered evidence must be the exact bytes that live
                // import encoded from the committed inline evidence. Equal
                // JSON in another encoding is refused in every disposition,
                // while the inline evidence is unchanged, and neither that
                // object nor the stream counts as registered by the import.
                let evidence_id = import.result["freehand_evidence_object"]
                    .as_str()
                    .unwrap()
                    .to_owned();
                assert_eq!(
                    fs::read(store.root.join("objects").join(&evidence_id)).unwrap(),
                    encoded(&evidence).unwrap()
                );
                let mut padded = encoded(&evidence).unwrap();
                padded.push(b'\n');
                for bytes in [serde_json::to_vec_pretty(&evidence).unwrap(), padded] {
                    assert_eq!(serde_json::from_slice::<Value>(&bytes).unwrap(), evidence);
                    let mut alternate = import.clone();
                    let id = store.put(&bytes, "review/freehand-evidence");
                    alternate.result["freehand_evidence_object"] = json!(id);
                    let mut record = committed_stage();
                    let targets = [owner.target()];
                    let outcome = store.replay(&mut record, FREEHAND, &alternate, typed, &targets);
                    refused(
                        outcome.map(drop),
                        "differs from its committed transport evidence",
                    );
                    assert!(record.streams.is_empty() && record.reviews.is_empty());
                    assert!(!record.registered.contains(&id));
                    assert!(!record.registered.contains(&stream_id));
                }
                // Control: the result, stream and exact evidence bytes stay
                // readable when they were first registered under another
                // kind; the exact-bytes rule reads bytes, never the kind. The
                // import then registers its verified evidence and stream.
                for kind in store.objects.values_mut() {
                    *kind = "artifact/source".into();
                }
                let mut record = committed_stage();
                store
                    .replay(&mut record, FREEHAND, &import, typed, &[owner.target()])
                    .unwrap();
                assert_eq!(record.streams[&key], stream_id);
                assert!(record.registered.contains(&evidence_id));
                assert!(record.registered.contains(&stream_id));
            }
        }
    }

    #[test]
    fn freehand_evidence_binds_the_output_owner_and_its_completed_invocation() {
        let needle = "differs from its committed transport evidence";
        let owner = freehand_reviewer(ID);
        // Another FreeHand reviewer with its own registered output. It shares
        // the synthetic session ID so that only the assignment differs.
        let mut second = freehand_reviewer(ID);
        second.id = "review-2".into();
        second.output = "/records/synthetic/task/host/review-2.json".into();
        second.latest = Some(receipt("review-2", "completed", Some(ID)));
        let pass = encoded(&current_review("review-1", "pass")).unwrap();
        let blocked = encoded(&current_review("review-1", "blocked")).unwrap();
        // A terminal output that claims the other assignment.
        let claimed = encoded(&current_review("review-2", "pass")).unwrap();
        let first = ("review-1".to_owned(), ID.to_owned());
        for typed in [false, true] {
            let mut store = Store::new();
            let attempt =
                |store: &Store, import: &Committed, targets: &[ReviewTarget<'_>], needle: &str| {
                    let mut record = committed_stage();
                    let outcome = store.replay(&mut record, FREEHAND, import, typed, targets);
                    refused(outcome.map(drop), needle);
                    assert!(record.streams.is_empty());
                };
            let both = [owner.target(), second.target()];
            // Control, a valid rejection: the evidence belongs to the owner of
            // the registered output, whatever its terminal output claims.
            let rejected = Committed::freehand(&mut store, &owner, &claimed, "rejected");
            let mut record = committed_stage();
            store
                .replay(&mut record, FREEHAND, &rejected, typed, &both)
                .unwrap();
            assert_eq!(record.streams.keys().collect::<Vec<_>>(), [&first]);
            assert!(record.reviews.is_empty());
            // Neither an accepted nor an incomplete disposition retains a
            // review that names another assignment.
            for validation in ["valid_structure_only", "incomplete"] {
                let import = Committed::freehand(&mut store, &owner, &claimed, validation);
                attempt(&store, &import, &both, "other than the owner");
            }
            // Evidence derived for another reviewer does not stand under the
            // request that names this owner's output.
            let output = b"Synthetic rejected output";
            let own = Committed::freehand(&mut store, &second, output, "rejected");
            let mut foreign = own.clone();
            foreign.request = rejected.request.clone();
            attempt(&store, &foreign, &both, needle);
            // Control: under its own request it binds the other reviewer.
            let mut record = committed_stage();
            store
                .replay(&mut record, FREEHAND, &own, typed, &both)
                .unwrap();
            assert!(
                record
                    .streams
                    .contains_key(&("review-2".to_owned(), ID.to_owned()))
            );
            // The request must name exactly one registered FreeHand output.
            attempt(
                &store,
                &rejected,
                &[second.target()],
                "requires a registered output destination",
            );
            let mut twin = freehand_reviewer(ID);
            twin.id = "review-3".into();
            attempt(
                &store,
                &rejected,
                &[owner.target(), twin.target()],
                "more than one registered output destination",
            );
            attempt(
                &store,
                &rejected,
                &[reviewer().target()],
                "review import-freehand requires a FreeHand reviewer assignment",
            );
            for (validation, terminal) in [
                ("valid_structure_only", &pass),
                ("incomplete", &blocked),
                ("rejected", &claimed),
            ] {
                let import = Committed::freehand(&mut store, &owner, terminal, validation);
                // The owner's completed invocation at the import revision is
                // a reconciled retry, not the session of this evidence.
                let retried = freehand_reviewer(RETRY);
                attempt(
                    &store,
                    &import,
                    &[retried.target()],
                    "does not match the recorded invocation",
                );
                // Its latest receipt did not record a successful exit.
                let mut failed = freehand_reviewer(ID);
                let mut latest = serde_json::to_value(&failed.latest).unwrap();
                latest["exit_code"] = json!(7);
                failed.latest = serde_json::from_value(latest).unwrap();
                attempt(
                    &store,
                    &import,
                    &[failed.target()],
                    "completed FreeHand reviewer with observed exit code 0 required",
                );
            }
            // A rejected result of a reviewer that had not completed, that
            // already had an accepted review, or whose packet was stale.
            for state in ["prepared", "running", "blocked", "superseded"] {
                let mut early = freehand_reviewer(ID);
                early.state = state.into();
                attempt(
                    &store,
                    &rejected,
                    &[early.target()],
                    "completed FreeHand reviewer with observed exit code 0 required",
                );
            }
            let mut record = committed_stage();
            record
                .reviews
                .push(("r0".into(), current_review("review-1", "pass")));
            let outcome = store.replay(&mut record, FREEHAND, &rejected, typed, &[owner.target()]);
            refused(outcome.map(drop), "assignment already has valid review");
            let mut record = committed_stage();
            record.current_artifact = Some("a2".into());
            let outcome = store.replay(&mut record, FREEHAND, &rejected, typed, &[owner.target()]);
            refused(
                outcome.map(drop),
                "stale/mismatched artifact review refused",
            );
            // Controls: a repeat of the same import stays consistent, another
            // stream for the fixed invocation is refused, and a reconciled
            // retry binds its own session and is accepted.
            let mut record = committed_stage();
            for _ in 0..2 {
                store
                    .replay(&mut record, FREEHAND, &rejected, typed, &[owner.target()])
                    .unwrap();
            }
            let replaced = Committed::freehand(&mut store, &owner, output, "rejected");
            let outcome = store.replay(&mut record, FREEHAND, &replaced, typed, &[owner.target()]);
            refused(
                outcome.map(drop),
                "already retained a different terminal stream",
            );
            let retried = freehand_reviewer(RETRY);
            let accepted = Committed::freehand(&mut store, &retried, &pass, "valid_structure_only");
            store
                .replay(&mut record, FREEHAND, &accepted, typed, &[retried.target()])
                .unwrap();
            assert_eq!((record.streams.len(), record.reviews.len()), (2, 1));
            assert_eq!(
                record.streams[&first],
                rejected.result["freehand_evidence"]["events_sha256"]
            );
        }
    }

    fn cached_assignment(transport: &str, chunks: bool) -> Assignment {
        let mut launch = serde_json::to_value(receipt("review-1", "launching", None)).unwrap();
        launch["agy_chunks"] = json!(chunks);
        serde_json::from_value(json!({
            "spec": {"id": "review-1", "packet": "p1", "agent": "alpha", "role": "reviewer",
                     "editable_scope": [], "output_destination": OUTPUT},
            "created_at": 0, "actor": "lead",
            "requested": {"model": MODEL, "transport": transport, "reasoning": "medium"},
            "state": "launching", "launch_at": 0, "deadline": 600,
            "observations": [{"at": 0, "receipt": launch, "raw": "r1"}]}))
        .unwrap()
    }

    #[test]
    fn retained_import_commands_follow_the_reviewer_transport_and_packet() {
        let policy = crate::agy_review::POLICY;
        let chunk_only = "requires review import-chunked";
        let freehand_only = "FreeHand review requires review import-freehand";
        let not_chunked = "chunked import requires an experimental Antigravity packet";
        let not_freehand = "review import-freehand requires a FreeHand reviewer assignment";
        // The shared rule that live import applies before it retains anything.
        for (command, chunked, freehand, needle) in [
            (PLAIN, false, false, None),
            (PLAIN, true, false, Some(chunk_only)),
            (PLAIN, false, true, Some(freehand_only)),
            (CHUNKED, true, false, None),
            (CHUNKED, false, false, Some(not_chunked)),
            (CHUNKED, false, true, Some(not_chunked)),
            (FREEHAND, false, true, None),
            (FREEHAND, false, false, Some(not_freehand)),
            (FREEHAND, true, false, Some(not_freehand)),
        ] {
            let outcome = check_import_command(command, chunked, freehand);
            match needle {
                Some(needle) => refused(outcome, needle),
                None => outcome.unwrap(),
            }
        }
        // Replay derives the chunked fact that live import takes from the
        // cached assignment and its sealed packet.
        for transport in [
            profile::AGY_TRANSPORT,
            profile::FREEHAND_TRANSPORT,
            "codex-native",
        ] {
            for access_policy in [policy, "Synthetic"] {
                for chunks in [false, true] {
                    let assignment = cached_assignment(transport, chunks);
                    let packet: Packet = serde_json::from_value(json!({"id": "p1",
                        "created_at": 0, "actor": "lead",
                        "spec": {"artifact": "a1", "round": 0, "instructions": "Synthetic",
                                 "access_policy": access_policy, "coverage": {}, "evidence": [],
                                 "neutral_initial": true}}))
                    .unwrap();
                    assert_eq!(
                        ReviewTarget::cached(&assignment).chunked(access_policy),
                        crate::agy_review::required(&assignment, &packet),
                        "{transport} {access_policy} {chunks}"
                    );
                }
            }
        }
        let chunk_stage = || {
            let mut record = committed_stage();
            record.packets[0].1.access_policy = policy.into();
            record
        };
        let native = reviewer();
        // An Antigravity reviewer of an ordinary packet with an ordinary
        // launch, and one that selected chunking at launch.
        let ordinary = replayed("reviewer", "completed", "p1", profile::AGY_TRANSPORT);
        let mut launched = replayed("reviewer", "completed", "p1", profile::AGY_TRANSPORT);
        launched.agy_chunks = true;
        let freehand = freehand_reviewer(ID);
        for typed in [false, true] {
            for (verdict, validation) in [
                ("pass", "valid_structure_only"),
                ("blocked", "incomplete"),
                ("pass", "rejected"),
            ] {
                let mut store = Store::new();
                let mut review = current_review("review-1", verdict);
                // Live validation refuses a pass with a material finding, so
                // that review is a genuine rejection; a valid pass is not.
                if validation == "rejected" {
                    review["findings"] = json!([current_finding(true)]);
                }
                let plain = Committed::review(&mut store, PLAIN, &review, validation);
                let chunked = Committed::review(&mut store, CHUNKED, &review, validation);
                let replay = |mut record: CommittedRecord, command: &str, target: &Replayed| {
                    let import = if command == PLAIN { &plain } else { &chunked };
                    store
                        .replay(&mut record, command, import, typed, &[target.target()])
                        .map(drop)
                };
                // Controls: each reviewer with the command its transport and
                // packet require, including a standalone ordinary Antigravity
                // review through the plain import.
                replay(committed_stage(), PLAIN, &native).unwrap();
                replay(committed_stage(), PLAIN, &ordinary).unwrap();
                // The transport matches, so the chunked path reaches its
                // conversation and packet validation. The separate chunked
                // evidence test supplies a valid conversation and witnesses.
                let chunked_error = if validation == "rejected" {
                    "records a rejected disposition"
                } else {
                    "Antigravity chunked import requires a CLI conversation UUID"
                };
                for (stage, target) in [(chunk_stage(), &ordinary), (committed_stage(), &launched)]
                {
                    refused(replay(stage, CHUNKED, target), chunked_error);
                }
                // A plain import never retains a result for a reviewer that
                // requires transport evidence, whatever its disposition.
                refused(replay(chunk_stage(), PLAIN, &ordinary), chunk_only);
                refused(replay(committed_stage(), PLAIN, &launched), chunk_only);
                refused(replay(committed_stage(), PLAIN, &freehand), freehand_only);
                refused(replay(chunk_stage(), PLAIN, &freehand), freehand_only);
                // A chunked import commits only a validated review, whose
                // reviewer must require chunking.
                if validation != "rejected" {
                    refused(replay(committed_stage(), CHUNKED, &ordinary), not_chunked);
                    refused(replay(committed_stage(), CHUNKED, &native), not_chunked);
                    refused(replay(chunk_stage(), CHUNKED, &native), not_chunked);
                    refused(replay(chunk_stage(), CHUNKED, &freehand), not_chunked);
                }
            }
            // Controls: a rejected plain result that names no prepared
            // assignment, or that is not JSON, keeps its recorded disposition.
            let mut store = Store::new();
            let review = current_review("review-9", "pass");
            let unknown = Committed::review(&mut store, PLAIN, &review, "rejected");
            let output = b"Synthetic output that is not JSON";
            let malformed = Committed::raw(&mut store, output, "rejected");
            for import in [&unknown, &malformed] {
                let mut record = committed_stage();
                let targets = [native.target(), freehand.target()];
                let outcome = store.replay(&mut record, PLAIN, import, typed, &targets);
                assert_eq!(outcome.unwrap(), None);
            }
        }
    }

    #[test]
    fn plain_import_original_is_its_committed_request() {
        let needle = "differs from its committed request";
        let native = reviewer();
        let freehand = freehand_reviewer(ID);
        for typed in [false, true] {
            for (verdict, validation, moved) in [
                ("pass", "valid_structure_only", None),
                ("blocked", "incomplete", Some("review-1")),
                ("pass", "rejected", None),
            ] {
                let mut store = Store::new();
                let mut review = current_review("review-1", verdict);
                // A genuine rejection: a pass with a material finding.
                if validation == "rejected" {
                    review["findings"] = json!([current_finding(true)]);
                }
                let import = Committed::review(&mut store, PLAIN, &review, validation);
                // Control: live plain import retains its request as the
                // original in every disposition, and that pair replays.
                let mut record = committed_stage();
                let changed = store
                    .replay(&mut record, PLAIN, &import, typed, &[native.target()])
                    .unwrap();
                assert_eq!(changed.as_deref(), moved);
                // The same review in other bytes is not the retained request.
                let mut reformatted = import.clone();
                reformatted.request.push(b'\n');
                // A request that names no prepared assignment skips the
                // command rule, while the original names a FreeHand reviewer
                // whose review requires transport evidence.
                let mut unbound = import.clone();
                unbound.request = encoded(&current_review("review-9", verdict)).unwrap();
                for (substituted, target) in [(&reformatted, &native), (&unbound, &freehand)] {
                    let mut record = committed_stage();
                    let outcome =
                        store.replay(&mut record, PLAIN, substituted, typed, &[target.target()]);
                    refused(outcome.map(drop), needle);
                    assert!(record.reviews.is_empty());
                }
            }
            // A rejected input that is not JSON, or that names no prepared
            // assignment, keeps its disposition while its retained bytes are
            // the committed request. Other bytes, an unregistered original
            // or a result that names none are refused.
            let mut store = Store::new();
            let unknown = encoded(&current_review("review-9", "pass")).unwrap();
            let malformed = b"Synthetic output that is not JSON".as_slice();
            for bytes in [malformed, unknown.as_slice()] {
                let import = Committed::raw(&mut store, bytes, "rejected");
                let attempt = |store: &Store, import: &Committed| {
                    let mut record = committed_stage();
                    let targets = [native.target(), freehand.target()];
                    store
                        .replay(&mut record, PLAIN, import, typed, &targets)
                        .map(drop)
                };
                attempt(&store, &import).unwrap();
                let mut substituted = import.clone();
                substituted.request = b"Synthetic substituted request".to_vec();
                refused(attempt(&store, &substituted), needle);
                let mut unnamed = import.clone();
                let fields = unnamed.result.as_object_mut().unwrap();
                fields.remove("original");
                refused(attempt(&store, &unnamed), "lacks its result object");
                let id = import.result["original"].as_str().unwrap().to_owned();
                let kind = store.objects.remove(&id).unwrap();
                refused(attempt(&store, &import), "lacks its result object");
                store.objects.insert(id, kind);
                attempt(&store, &import).unwrap();
            }
        }
    }

    #[test]
    fn typed_dispositions_require_the_live_review_structure() {
        let native = reviewer();
        let mut blank = current_finding(false);
        blank["scenario"] = json!(" ");
        let twice = json!([current_finding(false), current_finding(false)]);
        let hearsay = json!([{"category": "hearsay", "description": "Synthetic", "object": "a1"}]);
        let silent = json!([{"category": "unknown", "description": " ", "object": "a1"}]);
        let defects = [
            ("verification", json!([]), "verification evidence required"),
            ("verification", hearsay, "unknown evidence category"),
            (
                "verification",
                silent,
                "evidence description must be nonempty",
            ),
            ("schema_version", json!(2), "unsupported review schema"),
            ("schema_version", json!(0), "unsupported review schema"),
            ("schema_version", json!(3), "unsupported review schema"),
            ("limits", json!(" "), "verification limits must be nonempty"),
            (
                "fresh_session",
                json!(""),
                "fresh-session observation must be nonempty",
            ),
            (
                "automatic_context",
                json!("\n"),
                "automatic context observation must be nonempty",
            ),
            (
                "tool_boundary",
                json!(""),
                "tool boundary observation must be nonempty",
            ),
            ("findings", twice, "duplicate finding identity"),
            ("findings", json!([blank]), "scenario must be nonempty"),
        ];
        let structure = |review: &Value| {
            let spec: ReviewSpec = serde_json::from_value(review.clone()).unwrap();
            check_review_structure(&spec)
        };
        for (verdict, validation, moved) in [
            ("pass", "valid_structure_only", None),
            ("blocked", "incomplete", Some("review-1")),
        ] {
            let mut store = Store::new();
            // Control: a current review passes the shared rule, and its
            // disposition replays in both record formats.
            let intact = current_review("review-1", verdict);
            structure(&intact).unwrap();
            let import = Committed::review(&mut store, PLAIN, &intact, validation);
            for typed in [false, true] {
                let mut record = committed_stage();
                let changed = store
                    .replay(&mut record, PLAIN, &import, typed, &[native.target()])
                    .unwrap();
                assert_eq!(changed.as_deref(), moved);
            }
            for (field, value, needle) in &defects {
                let mut review = intact.clone();
                review[*field] = value.clone();
                // The rule live validation applies before either disposition.
                refused(structure(&review), needle);
                let import = Committed::review(&mut store, PLAIN, &review, validation);
                // A format 9 record never retains that original as accepted
                // or incomplete: nothing is accepted and no reviewer moves.
                let mut record = committed_stage();
                let outcome = store.replay(&mut record, PLAIN, &import, true, &[native.target()]);
                refused(outcome.map(drop), needle);
                assert!(record.reviews.is_empty() && record.continuation_reviews.is_empty());
                // Every engine, back to the first, parsed a plain original as
                // the legacy specification and applied this same structure
                // before either disposition, so an earlier record refuses
                // it too: no engine committed it, whatever its schema.
                let mut record = committed_stage();
                let outcome = store.replay(&mut record, PLAIN, &import, false, &[native.target()]);
                refused(outcome.map(drop), needle);
                assert!(record.reviews.is_empty() && record.continuation_reviews.is_empty());
            }
            // A historical original in its recorded shape, without the
            // current observation fields, stays readable before format 9:
            // the current specification cannot read it, so it keeps its
            // disposition and proves nothing.
            let mut historical = retained_review(verdict, json!([]));
            historical["fresh_session"] = json!("Observed fresh session");
            let import = Committed::review(&mut store, PLAIN, &historical, validation);
            let mut record = committed_stage();
            let changed = store
                .replay(&mut record, PLAIN, &import, false, &[native.target()])
                .unwrap();
            assert_eq!(changed.as_deref(), moved);
        }
    }

    #[test]
    fn retained_rejections_agree_with_a_live_validation_refusal() {
        let needle = "passes live validation at its revision";
        let native = reviewer();
        let freehand = freehand_reviewer(ID);
        let finding = |id: &str, material: bool| {
            let mut finding = current_finding(material);
            finding["id"] = json!(id);
            finding
        };
        for typed in [false, true] {
            let mut store = Store::new();
            // An eligible valid review never replays as rejected: live import
            // accepts a pass or changes_required and records a blocked
            // verdict as incomplete, through either command.
            for verdict in ["pass", "changes_required", "blocked"] {
                let review = current_review("review-1", verdict);
                let terminal = encoded(&review).unwrap();
                for (command, import, owner) in [
                    (
                        PLAIN,
                        Committed::review(&mut store, PLAIN, &review, "rejected"),
                        &native,
                    ),
                    (
                        FREEHAND,
                        Committed::freehand(&mut store, &freehand, &terminal, "rejected"),
                        &freehand,
                    ),
                ] {
                    let mut record = committed_stage();
                    let targets = [owner.target()];
                    let outcome = store.replay(&mut record, command, &import, typed, &targets);
                    refused(outcome.map(drop), needle);
                    assert!(record.reviews.is_empty() && record.streams.is_empty());
                }
            }
            // Genuine refusals keep their rejection. Each entry changes one
            // fact of an otherwise valid passing review or of its revision.
            let mut empty_limits = current_review("review-1", "pass");
            empty_limits["limits"] = json!(" ");
            let mut conflicting = current_review("review-1", "pass");
            conflicting["findings"] = json!([finding("review-1-F1", true)]);
            let mut unregistered = current_review("review-1", "pass");
            unregistered["verification"][0]["object"] = json!(hash(b"Synthetic unregistered"));
            let mut repeated = current_review("review-1", "pass");
            repeated["findings"] = json!([finding("review-0-F1", false)]);
            let mut renamed = current_review("review-1", "pass");
            renamed["fresh_session"] = json!("Synthetic other session");
            let valid = current_review("review-1", "pass");
            let mut accepted = committed_stage();
            accepted
                .reviews
                .push(("r0".into(), current_review("review-1", "pass")));
            let mut earlier = committed_stage();
            earlier.findings.insert("review-0-F1".into());
            let mut stale = committed_stage();
            stale.current_artifact = Some("a2".into());
            let mut replacement = reviewer();
            replacement.continuation = true;
            let running = replayed("reviewer", "running", "p1", "codex-native");
            let unknown = current_review("review-9", "pass");
            let bytes = |review: &Value| encoded(review).unwrap();
            let stage = committed_stage;
            let cases: Vec<(&str, Vec<u8>, CommittedRecord, &Replayed)> = vec![
                (
                    "malformed",
                    b"Synthetic output, not JSON".to_vec(),
                    stage(),
                    &native,
                ),
                ("unknown assignment", bytes(&unknown), stage(), &native),
                ("not completed", bytes(&valid), stage(), &running),
                ("already accepted", bytes(&valid), accepted, &native),
                ("stale artifact", bytes(&valid), stale, &native),
                (
                    "continuation session",
                    bytes(&renamed),
                    stage(),
                    &replacement,
                ),
                ("structure", bytes(&empty_limits), stage(), &native),
                ("verdict rule", bytes(&conflicting), stage(), &native),
                (
                    "unregistered evidence",
                    bytes(&unregistered),
                    stage(),
                    &native,
                ),
                ("repeated finding", bytes(&repeated), earlier, &native),
            ];
            for (label, bytes, mut record, owner) in cases {
                let import = Committed::raw(&mut store, &bytes, "rejected");
                let outcome = store.replay(&mut record, PLAIN, &import, typed, &[owner.target()]);
                assert_eq!(outcome.unwrap(), None, "{label}");
            }
            // A FreeHand result that names another assignment than the owner
            // of its registered output is a genuine refusal as well.
            let claimed = encoded(&current_review("review-2", "pass")).unwrap();
            let import = Committed::freehand(&mut store, &freehand, &claimed, "rejected");
            let mut record = committed_stage();
            let outcome = store.replay(&mut record, FREEHAND, &import, typed, &[freehand.target()]);
            assert_eq!(outcome.unwrap(), None);
            assert!(record.unresolved_rejections.is_empty());
        }
    }

    /// Disposition-level regression for rejection replay by record format. A
    /// historical incomplete chunked import registered its transport evidence
    /// in the live cache without naming it, so in a record before format 9 a
    /// later rejected review that cites that object and passes every other
    /// rule may have been refused for the citation or accepted. Replay
    /// preserves that rejection unconfirmed instead of treating the missing
    /// link as proven absence. A format 9 record keeps the strict rule. An
    /// independently invalid review and a proven absent citation stay
    /// confirmed rejections, and a citation of known registration is refused.
    #[test]
    fn legacy_rejections_distinguish_unresolved_registration_from_a_failed_citation() {
        let passes = "passes live validation at its revision";
        for typed in [false, true] {
            let mut store = Store::new();
            let stage = ChunkStage::new(&mut store, agy_review::POLICY);
            let owner = stage.reviewer(false);
            let blocked = stage.review(&store, "blocked");
            let evidence = stage.evidence(&store, "review-1");
            // The historical incomplete chunked import names no evidence.
            let historical = Committed::review(&mut store, CHUNKED, &blocked, "incomplete");
            assert!(historical.result.get("agy_evidence_object").is_none());
            // Live import registered these exact bytes before its
            // disposition: the final registry holds them, and no committed
            // result links them.
            let unlinked = store.put(&encoded(&evidence).unwrap(), "review/agy-chunk-evidence");
            // A current incomplete import names the same evidence.
            let mut linked = historical.clone();
            linked.chunk_evidence(&mut store, evidence.clone());
            let absent = hash(b"Synthetic object no operation registered");
            assert!(!store.objects.contains_key(&absent));
            let mut second = native("reviewer", "completed", &stage.packet);
            second.id = "review-2".into();
            // A review by the second reviewer that cites `object`, otherwise
            // valid, or invalid on its own through a material finding under
            // a passing verdict.
            let citing = |object: &str, material: bool| {
                let mut review = current_review("review-2", "pass");
                review["artifact"] = json!(stage.artifact);
                review["packet"] = json!(stage.packet);
                review["verification"][0]["object"] = json!(object);
                if material {
                    let mut finding = current_finding(true);
                    finding["id"] = json!("review-2-F1");
                    review["findings"] = json!([finding]);
                }
                review
            };
            // Replay the chunked import, then a rejected plain import of
            // `review` by the second reviewer.
            let replay = |store: &mut Store, chunked: &Committed, review: &Value| {
                let rejected = Committed::review(store, PLAIN, review, "rejected");
                let original = rejected.result["original"].as_str().unwrap().to_owned();
                let mut record = stage.record();
                let targets = [owner.target()];
                let changed = store.replay(&mut record, CHUNKED, chunked, typed, &targets);
                assert_eq!(changed.unwrap().as_deref(), Some("review-1"));
                let targets = [second.target()];
                let outcome = store.replay(&mut record, PLAIN, &rejected, typed, &targets);
                (outcome, record, original)
            };

            // Unresolved registration: preserved, and unconfirmed only
            // before format 9. Format 9 confirms it by the strict rule that
            // live validation shares.
            let (outcome, record, original) =
                replay(&mut store, &historical, &citing(&unlinked, false));
            assert_eq!(outcome.unwrap(), None);
            assert!(record.reviews.is_empty());
            let expected = if typed { vec![] } else { vec![original] };
            assert_eq!(record.unresolved_rejections, expected);
            // `task check` reports exactly that list, and only when it is
            // nonempty.
            let mut checked = json!({"evidence_limit": "Synthetic limit"});
            report_unconfirmed_rejections(&mut checked, &record.unresolved_rejections);
            if typed {
                assert_eq!(checked, json!({"evidence_limit": "Synthetic limit"}));
            } else {
                assert_eq!(checked[UNCONFIRMED_REJECTIONS_FIELD], json!(expected));
            }

            // Control: an independently invalid review that cites the same
            // unresolved object is still a confirmed rejection.
            let (outcome, record, _) = replay(&mut store, &historical, &citing(&unlinked, true));
            assert_eq!(outcome.unwrap(), None);
            assert!(record.reviews.is_empty() && record.unresolved_rejections.is_empty());

            // Proven absence: the final registry lacks the object, so live
            // import of any revision refused the citation.
            let (outcome, record, _) = replay(&mut store, &historical, &citing(&absent, false));
            assert_eq!(outcome.unwrap(), None);
            assert!(record.unresolved_rejections.is_empty());

            // Known registration: committed provenance registered the
            // evidence, so an otherwise valid review never replays as
            // rejected in either format.
            let (outcome, record, _) = replay(&mut store, &linked, &citing(&unlinked, false));
            refused(outcome.map(drop), passes);
            assert!(record.reviews.is_empty() && record.unresolved_rejections.is_empty());
        }
    }

    /// Disposition-level regression for membership that an earlier successful
    /// chunked import proves in a record before format 9. Live chunked import
    /// applied the cached registry citation check before it registered
    /// anything, so every object its exact original cites was registered at
    /// its revision, even when the operation that registered it left no
    /// committed link, and stayed registered since registrations only insert.
    /// A later rejection whose only open rule is a citation of such an object
    /// is therefore not a refusal live validation could have made, for an
    /// accepted and an incomplete chunked source alike. Controls: no earlier
    /// proof keeps the rejection unconfirmed, a failed import and a later
    /// citation prove nothing for an earlier revision, an independently
    /// invalid review stays confirmed, a cited object the final registry lacks
    /// contradicts the passed check, and a format 9 record neither records nor
    /// reads this membership.
    #[test]
    fn earlier_legacy_chunked_citations_prove_registration_for_later_rejections() {
        let passes = "passes live validation at its revision";
        let live_record = "differs from the live record at its revision";
        let mut store = Store::new();
        let stage = ChunkStage::new(&mut store, agy_review::POLICY);
        let owner = stage.reviewer(false);
        let evidence = stage.evidence(&store, "review-1");
        // The final registry holds this object, and no committed result
        // links it, as for the evidence of a historical incomplete chunked
        // import.
        let unlinked = store.put(
            b"Synthetic object registered without a committed link",
            "review/agy-chunk-evidence",
        );
        let absent = hash(b"Synthetic object no operation registered");
        assert!(!store.objects.contains_key(&absent));
        // A chunked original by `review-1` that echoes every position witness
        // and also cites `object`, committed as live import commits `verdict`.
        let chunked = |store: &mut Store, verdict: &str, validation: &str, object: Option<&str>| {
            let mut review = stage.review(store, verdict);
            if let Some(object) = object {
                let entries = review["verification"].as_array_mut().unwrap();
                entries.push(json!({"category": "verified_observation",
                    "description": "Synthetic cited object", "object": object}));
            }
            let mut import = Committed::review(store, CHUNKED, &review, validation);
            if validation == "valid_structure_only" {
                import.chunk_evidence(store, evidence.clone());
            }
            import
        };
        let mut second = native("reviewer", "completed", &stage.packet);
        second.id = "review-2".into();
        // A review by `review-2` that cites `object`, otherwise valid, or
        // invalid on its own through a material finding under a pass.
        let citing = |object: &str, material: bool| {
            let mut review = current_review("review-2", "pass");
            review["artifact"] = json!(stage.artifact);
            review["packet"] = json!(stage.packet);
            review["verification"][0]["object"] = json!(object);
            if material {
                let mut finding = current_finding(true);
                finding["id"] = json!("review-2-F1");
                review["findings"] = json!([finding]);
            }
            review
        };
        let rejected = Committed::review(&mut store, PLAIN, &citing(&unlinked, false), "rejected");
        let original = rejected.result["original"].as_str().unwrap().to_owned();
        let invalid = Committed::review(&mut store, PLAIN, &citing(&unlinked, true), "rejected");
        let first = [owner.target()];
        let later = [second.target()];
        let sources = [
            ("pass", "valid_structure_only", None),
            ("blocked", "incomplete", Some("review-1")),
        ];

        for (verdict, validation, moved) in sources {
            let proving = chunked(&mut store, verdict, validation, Some(unlinked.as_str()));
            let silent = chunked(&mut store, verdict, validation, None);

            // Proven membership: the earlier successful chunked import cited
            // the unlinked object, so the later rejection that relies only on
            // that citation is refused, not preserved unconfirmed.
            let mut record = stage.record();
            let changed = store.replay(&mut record, CHUNKED, &proving, false, &first);
            assert_eq!(changed.unwrap().as_deref(), moved);
            assert!(record.legacy_cited.contains(&unlinked));
            // The membership is not a provenance registration.
            assert!(!record.registered.contains(&unlinked));
            let accepted = record.reviews.len();
            let outcome = store.replay(&mut record, PLAIN, &rejected, false, &later);
            refused(outcome.map(drop), passes);
            assert_eq!(record.reviews.len(), accepted);
            assert!(record.unresolved_rejections.is_empty());
            // Control: an independently invalid review that cites the same
            // object stays a confirmed rejection.
            let outcome = store.replay(&mut record, PLAIN, &invalid, false, &later);
            assert_eq!(outcome.unwrap(), None);
            assert!(record.unresolved_rejections.is_empty());

            // Control, no earlier proof: the chunked original cites only its
            // witnessed artifact, so the citation stays unresolved.
            let mut record = stage.record();
            let changed = store.replay(&mut record, CHUNKED, &silent, false, &first);
            assert_eq!(changed.unwrap().as_deref(), moved);
            assert!(!record.legacy_cited.contains(&unlinked));
            let outcome = store.replay(&mut record, PLAIN, &rejected, false, &later);
            assert_eq!(outcome.unwrap(), None);
            assert_eq!(record.unresolved_rejections, vec![original.clone()]);

            // A citation at a later revision does not reclassify an earlier
            // rejection: it stays preserved unconfirmed.
            let mut record = stage.record();
            let outcome = store.replay(&mut record, PLAIN, &rejected, false, &later);
            assert_eq!(outcome.unwrap(), None);
            let changed = store.replay(&mut record, CHUNKED, &proving, false, &first);
            assert_eq!(changed.unwrap().as_deref(), moved);
            assert_eq!(record.unresolved_rejections, vec![original.clone()]);

            // Consistency with the final registry: a successful legacy chunked
            // original that cites an object the final registry lacks
            // contradicts the check its import passed, and records nothing.
            let contradicted = chunked(&mut store, verdict, validation, Some(absent.as_str()));
            let mut record = stage.record();
            let outcome = store.replay(&mut record, CHUNKED, &contradicted, false, &first);
            refused(outcome.map(drop), "final registry lacks");
            assert!(record.legacy_cited.is_empty() && record.reviews.is_empty());

            // Format 9 isolation: the strict provable rule refuses the
            // chunked original that cites the unlinked object, and a
            // successful format 9 chunked import records no membership.
            let mut record = stage.record();
            let outcome = store.replay(&mut record, CHUNKED, &proving, true, &first);
            refused(outcome.map(drop), live_record);
            assert!(record.legacy_cited.is_empty() && record.reviews.is_empty());
            let changed = store.replay(&mut record, CHUNKED, &silent, true, &first);
            assert_eq!(changed.unwrap().as_deref(), moved);
            assert!(record.legacy_cited.is_empty());
        }

        // A failed import proves nothing: this chunked original passes its
        // transport and witness checks but is committed as accepted under a
        // blocked verdict, which live import never accepts.
        let mut failed = chunked(&mut store, "blocked", "incomplete", Some(unlinked.as_str()));
        let blocked_original = failed.result["original"].clone();
        failed.result = json!({"validation": "valid_structure_only", "review": blocked_original});
        failed.chunk_evidence(&mut store, evidence.clone());
        let mut record = stage.record();
        let outcome = store.replay(&mut record, CHUNKED, &failed, false, &first);
        refused(outcome.map(drop), "verdict of pass or changes_required");
        assert!(record.legacy_cited.is_empty() && record.reviews.is_empty());
        let outcome = store.replay(&mut record, PLAIN, &rejected, false, &later);
        assert_eq!(outcome.unwrap(), None);
        assert_eq!(record.unresolved_rejections, vec![original.clone()]);

        // Format 9 never reads the membership, even if a record held it: a
        // rejection citing the object is confirmed by the strict rule, and an
        // accepted review citing it is refused.
        let mut record = stage.record();
        record.legacy_cited.insert(unlinked.clone());
        let outcome = store.replay(&mut record, PLAIN, &rejected, true, &later);
        assert_eq!(outcome.unwrap(), None);
        assert!(record.unresolved_rejections.is_empty());
        let valid = Committed::review(
            &mut store,
            PLAIN,
            &citing(&unlinked, false),
            "valid_structure_only",
        );
        let outcome = store.replay(&mut record, PLAIN, &valid, true, &later);
        refused(outcome.map(drop), "evidence object not frozen");
        assert!(record.reviews.is_empty());
    }

    /// Disposition-level regression for the live evidence shape of chunked
    /// originals. Live chunked import validated every verification entry,
    /// ordinary entries and position witnesses alike, for a known category
    /// and a nonempty description before it registered anything. An
    /// accepted, a current incomplete (linked evidence) and a historical
    /// incomplete chunked original with valid witnesses but a bad ordinary
    /// entry is refused in both record formats before any membership or
    /// replay state changes, as is one that lacks a witness. Each proves
    /// nothing, so a later legacy rejection that relies on its citation stays
    /// preserved unconfirmed. Control: a valid ordinary entry proves it.
    #[test]
    fn chunked_originals_hold_every_verification_entry_to_the_live_evidence_shape() {
        let passes = "passes live validation at its revision";
        let shape = "invalid evidence entry";
        let mut store = Store::new();
        let stage = ChunkStage::new(&mut store, agy_review::POLICY);
        let owner = stage.reviewer(false);
        let first = [owner.target()];
        let evidence = stage.evidence(&store, "review-1");
        let unlinked = store.put(
            b"Synthetic object registered without a committed link",
            "review/agy-chunk-evidence",
        );
        let mut second = native("reviewer", "completed", &stage.packet);
        second.id = "review-2".into();
        let later = [second.target()];
        let mut citing = current_review("review-2", "pass");
        citing["artifact"] = json!(stage.artifact);
        citing["packet"] = json!(stage.packet);
        citing["verification"][0]["object"] = json!(unlinked);
        let rejected = Committed::review(&mut store, PLAIN, &citing, "rejected");
        let original = rejected.result["original"].as_str().unwrap().to_owned();
        // Accepted, current incomplete naming its evidence, and historical
        // incomplete naming none.
        let sources = [
            ("pass", "valid_structure_only", None, true),
            ("blocked", "incomplete", Some("review-1"), true),
            ("blocked", "incomplete", Some("review-1"), false),
        ];
        for (verdict, validation, moved, linked) in sources {
            // A chunked original that echoes the witnesses of its plan,
            // unless `witnessed` is false, and has one ordinary entry that
            // cites the unlinked object.
            let chunked =
                |store: &mut Store, category: &str, description: &str, witnessed: bool| {
                    let mut review = stage.review(store, verdict);
                    let entries = review["verification"].as_array_mut().unwrap();
                    if !witnessed {
                        entries.remove(0);
                    }
                    entries.push(
                    json!({"category": category, "description": description, "object": unlinked}),
                );
                    let mut import = Committed::review(store, CHUNKED, &review, validation);
                    if linked {
                        import.chunk_evidence(store, evidence.clone());
                    }
                    import
                };
            // Control: a valid ordinary entry proves its citation.
            let valid = chunked(&mut store, "verified_observation", "Synthetic cited", true);
            let mut record = stage.record();
            let changed = store.replay(&mut record, CHUNKED, &valid, false, &first);
            assert_eq!(changed.unwrap().as_deref(), moved);
            assert!(record.legacy_cited.contains(&unlinked));
            let outcome = store.replay(&mut record, PLAIN, &rejected, false, &later);
            refused(outcome.map(drop), passes);
            let defects = [
                (
                    chunked(&mut store, "hearsay", "Synthetic cited", true),
                    shape,
                ),
                (
                    chunked(&mut store, "verified_observation", " ", true),
                    shape,
                ),
                (
                    chunked(&mut store, "verified_observation", "Synthetic cited", false),
                    "lacks a position witness",
                ),
            ];
            for (import, needle) in &defects {
                for typed in [false, true] {
                    let mut record = stage.record();
                    let registered = record.registered.clone();
                    let outcome = store.replay(&mut record, CHUNKED, import, typed, &first);
                    refused(outcome.map(drop), needle);
                    assert!(record.legacy_cited.is_empty() && record.reviews.is_empty());
                    assert_eq!(record.registered, registered);
                }
                let mut record = stage.record();
                assert!(
                    store
                        .replay(&mut record, CHUNKED, import, false, &first)
                        .is_err()
                );
                let outcome = store.replay(&mut record, PLAIN, &rejected, false, &later);
                assert_eq!(outcome.unwrap(), None);
                assert_eq!(record.unresolved_rejections, vec![original.clone()]);
            }
        }
    }

    /// Disposition-level regression for membership that an earlier successful
    /// plain or FreeHand import proves in a record before format 9. Live
    /// import of both variants registered its own original, and for FreeHand
    /// its transport objects, then applied the cached registry citation check
    /// to every verification entry before either disposition. An accepted or
    /// incomplete original in the current specification that passes the live
    /// structure therefore proves each object it cites, and a later rejection
    /// whose only open rule is such a citation is refused. Controls: genuine
    /// rejections stay confirmed (an invalid review, or one citation of
    /// proven absence beside an unresolved one) or unconfirmed (one cited
    /// object still unresolved); an earlier rejection is not reclassified; a
    /// cited object the final registry lacks, or a failed eligibility check,
    /// refuses the source without change; older or structurally invalid
    /// plain shapes keep their disposition and prove nothing; and a format 9
    /// record keeps the strict provable rule.
    #[test]
    fn earlier_legacy_plain_and_freehand_citations_prove_registration_for_later_rejections() {
        let passes = "passes live validation at its revision";
        let mut store = Store::new();
        let unlinked = store.put(
            b"Synthetic object registered without a committed link",
            "operation/input-original",
        );
        let other = store.put(
            b"Synthetic second object registered without a committed link",
            "operation/input-original",
        );
        let absent = hash(b"Synthetic object no operation registered");
        assert!(!store.objects.contains_key(&absent));
        let native_owner = reviewer();
        let freehand_owner = freehand_reviewer(ID);
        let mut second = native("reviewer", "completed", "p1");
        second.id = "review-2".into();
        let later = [second.target()];
        let cite = |object: &str| {
            json!({"category": "verified_observation", "description": "Synthetic cited",
                   "object": object})
        };
        // A `review-1` original in the current specification that also
        // cites `object`.
        let source = |verdict: &str, object: &str| {
            let mut review = current_review("review-1", verdict);
            let entries = review["verification"].as_array_mut().unwrap();
            entries.push(cite(object));
            review
        };
        // A `review-2` review that cites `objects`, otherwise valid, or
        // invalid on its own through a material finding under a pass.
        let citing = |objects: &[&str], material: bool| {
            let mut review = current_review("review-2", "pass");
            let entries: Vec<Value> = objects.iter().map(|object| cite(object)).collect();
            review["verification"] = json!(entries);
            if material {
                let mut finding = current_finding(true);
                finding["id"] = json!("review-2-F1");
                review["findings"] = json!([finding]);
            }
            review
        };
        let rejection = |store: &mut Store, objects: &[&str], material: bool| {
            let import = Committed::review(store, PLAIN, &citing(objects, material), "rejected");
            let original = import.result["original"].as_str().unwrap().to_owned();
            (import, original)
        };
        let (rejected, original) = rejection(&mut store, &[&unlinked], false);
        let (invalid, _) = rejection(&mut store, &[&unlinked], true);
        let (mixed, _) = rejection(&mut store, &[&other, &absent], false);
        let (partly, partly_original) = rejection(&mut store, &[&unlinked, &other], false);
        let commit = |store: &mut Store, command: &str, review: &Value, validation: &str| {
            if command == FREEHAND {
                let terminal = encoded(review).unwrap();
                Committed::freehand(store, &freehand_owner, &terminal, validation)
            } else {
                Committed::review(store, PLAIN, review, validation)
            }
        };
        let sources = [
            ("pass", "valid_structure_only", None),
            ("blocked", "incomplete", Some("review-1")),
        ];

        for (command, owner) in [(PLAIN, &native_owner), (FREEHAND, &freehand_owner)] {
            let first = [owner.target()];
            for (verdict, validation, moved) in sources {
                let proving = commit(&mut store, command, &source(verdict, &unlinked), validation);

                // Proven membership, kept apart from provenance.
                let mut record = committed_stage();
                let changed = store.replay(&mut record, command, &proving, false, &first);
                assert_eq!(changed.unwrap().as_deref(), moved);
                assert!(record.legacy_cited.contains(&unlinked));
                assert!(!record.registered.contains(&unlinked));
                let accepted = record.reviews.len();
                let outcome = store.replay(&mut record, PLAIN, &rejected, false, &later);
                refused(outcome.map(drop), passes);
                assert_eq!(record.reviews.len(), accepted);
                // Genuine rejections: independently invalid, or one proven
                // absent citation beside an unresolved one, stay confirmed.
                for import in [&invalid, &mixed] {
                    let outcome = store.replay(&mut record, PLAIN, import, false, &later);
                    assert_eq!(outcome.unwrap(), None);
                }
                assert!(record.unresolved_rejections.is_empty());
                // One proven and one unresolved citation stays unconfirmed.
                let outcome = store.replay(&mut record, PLAIN, &partly, false, &later);
                assert_eq!(outcome.unwrap(), None);
                assert_eq!(record.unresolved_rejections, vec![partly_original.clone()]);

                // Temporal order: a later proof does not reclassify an
                // earlier rejection.
                let mut record = committed_stage();
                let outcome = store.replay(&mut record, PLAIN, &rejected, false, &later);
                assert_eq!(outcome.unwrap(), None);
                let changed = store.replay(&mut record, command, &proving, false, &first);
                assert_eq!(changed.unwrap().as_deref(), moved);
                assert_eq!(record.unresolved_rejections, vec![original.clone()]);

                // Final-registry absence contradicts the check the source
                // passed and refuses it before anything changes.
                let contradicted =
                    commit(&mut store, command, &source(verdict, &absent), validation);
                let mut record = committed_stage();
                let outcome = store.replay(&mut record, command, &contradicted, false, &first);
                refused(outcome.map(drop), "final registry lacks");
                assert!(record.legacy_cited.is_empty() && record.reviews.is_empty());
                assert!(record.streams.is_empty());

                // A failed eligibility check proves nothing: the artifact is
                // no longer current.
                let mut stale = committed_stage();
                stale.current_artifact = Some("a2".into());
                assert!(
                    store
                        .replay(&mut stale, command, &proving, false, &first)
                        .is_err()
                );
                assert!(stale.legacy_cited.is_empty() && stale.reviews.is_empty());

                // Format 9 keeps the strict provable rule and learns nothing.
                let mut record = committed_stage();
                let outcome = store.replay(&mut record, command, &proving, true, &first);
                refused(
                    outcome.map(drop),
                    "differs from the live record at its revision",
                );
                assert!(record.legacy_cited.is_empty() && record.reviews.is_empty());
            }
        }

        // An older plain shape that the current specification cannot read
        // keeps its disposition and proves nothing.
        let first = [native_owner.target()];
        for (verdict, validation, moved) in sources {
            let mut historical = retained_review(verdict, json!([]));
            historical["fresh_session"] = json!("Observed fresh session");
            historical["verification"] = source(verdict, &unlinked)["verification"].clone();
            let import = Committed::review(&mut store, PLAIN, &historical, validation);
            let mut record = committed_stage();
            let changed = store.replay(&mut record, PLAIN, &import, false, &first);
            assert_eq!(changed.unwrap().as_deref(), moved);
            assert!(record.legacy_cited.is_empty());
            let outcome = store.replay(&mut record, PLAIN, &rejected, false, &later);
            assert_eq!(outcome.unwrap(), None);
            assert_eq!(record.unresolved_rejections, vec![original.clone()]);
            // A current-shape plain original with a bad category, a blank
            // description or blank limits fails the structure that every
            // engine applied before either disposition. It was never
            // committed, so it is refused before anything changes and
            // proves nothing; the later rejection stays unconfirmed.
            let mut hearsay = source(verdict, &unlinked);
            hearsay["verification"][1]["category"] = json!("hearsay");
            let mut silent = source(verdict, &unlinked);
            silent["verification"][1]["description"] = json!(" ");
            let mut unlimited = source(verdict, &unlinked);
            unlimited["limits"] = json!(" ");
            for (older, needle) in [
                (hearsay, "unknown evidence category"),
                (silent, "evidence description must be nonempty"),
                (unlimited, "verification limits must be nonempty"),
            ] {
                let import = Committed::review(&mut store, PLAIN, &older, validation);
                let mut record = committed_stage();
                let outcome = store.replay(&mut record, PLAIN, &import, false, &first);
                refused(outcome.map(drop), needle);
                assert!(record.legacy_cited.is_empty() && record.reviews.is_empty());
                let outcome = store.replay(&mut record, PLAIN, &rejected, false, &later);
                assert_eq!(outcome.unwrap(), None);
                assert_eq!(record.unresolved_rejections, vec![original.clone()]);
            }
        }
    }

    /// Disposition-level regression for the live finding identity rule in a
    /// record before format 9. Live validation refused, before either
    /// disposition, a review that repeats a finding identity of an earlier
    /// accepted review. An accepted or incomplete current-specification
    /// original on the plain, FreeHand or chunked path that repeats one, read
    /// against the findings recorded before its import, is therefore refused
    /// before it proves a citation or changes any replay state. A later
    /// rejection that relies on that citation stays preserved unconfirmed,
    /// and `task check` reports it. Controls: a distinct identity proves its
    /// citation, an incomplete earlier review contributes no identity, and a
    /// format 9 record refuses the same repeat and accepts a distinct one.
    /// The older plain shape control is in
    /// `typed_reviews_need_evidence_registered_by_their_revision_and_new_finding_ids`.
    #[test]
    fn legacy_sources_that_repeat_an_accepted_finding_identity_prove_nothing() {
        let duplicate = "differs from the live record at its revision: duplicate finding identity";
        let passes = "passes live validation at its revision";
        let mut store = Store::new();
        let stage = ChunkStage::new(&mut store, agy_review::POLICY);
        let chunk_evidence = stage.evidence(&store, "review-1");
        let unlinked = store.put(
            b"Synthetic object registered without a committed link",
            "operation/input-original",
        );
        let finding = |id: &str| {
            let mut finding = current_finding(false);
            finding["id"] = json!(id);
            finding
        };
        let native_owner = reviewer();
        let freehand_owner = freehand_reviewer(ID);
        let chunk_owner = stage.reviewer(false);
        let sources = [
            ("pass", "valid_structure_only", None),
            ("blocked", "incomplete", Some("review-1")),
        ];
        for (command, owner) in [
            (PLAIN, &native_owner),
            (FREEHAND, &freehand_owner),
            (CHUNKED, &chunk_owner),
        ] {
            let chunked = command == CHUNKED;
            let (artifact, packet) = if chunked {
                (stage.artifact.clone(), stage.packet.clone())
            } else {
                ("a1".to_owned(), "p1".to_owned())
            };
            let stage_record = || {
                if chunked {
                    stage.record()
                } else {
                    committed_stage()
                }
            };
            // A review of this stage by `assignment` that cites its artifact.
            let base = |assignment: &str, verdict: &str| {
                let mut review = current_review(assignment, verdict);
                review["artifact"] = json!(artifact);
                review["packet"] = json!(packet);
                review["verification"][0]["object"] = json!(artifact);
                review
            };
            // The `review-1` source with one finding `id`, which also cites
            // the unlinked object when `cite` is set. A chunked source echoes
            // every position witness of its plan.
            let source = |store: &Store, verdict: &str, id: &str, cite: bool| {
                let mut review = if chunked {
                    stage.review(store, verdict)
                } else {
                    base("review-1", verdict)
                };
                review["findings"] = json!([finding(id)]);
                if cite {
                    let entries = review["verification"].as_array_mut().unwrap();
                    entries.push(json!({"category": "verified_observation",
                        "description": "Synthetic cited", "object": unlinked}));
                }
                review
            };
            // Committed as live import commits it on this path; a current
            // chunked result names its evidence in either disposition.
            let commit = |store: &mut Store, review: &Value, validation: &str| {
                if command == FREEHAND {
                    Committed::freehand(store, owner, &encoded(review).unwrap(), validation)
                } else {
                    let mut import = Committed::review(store, command, review, validation);
                    if chunked {
                        import.chunk_evidence(store, chunk_evidence.clone());
                    }
                    import
                }
            };
            let first = [owner.target()];
            // `review-3` records the earlier finding; `review-2` is the later
            // rejection that relies only on the unlinked citation.
            let mut third = native("reviewer", "completed", &packet);
            third.id = "review-3".into();
            let earlier = [third.target()];
            let mut second = native("reviewer", "completed", &packet);
            second.id = "review-2".into();
            let later = [second.target()];
            let mut prior = base("review-3", "changes_required");
            prior["findings"] = json!([finding("shared-F1")]);
            let accepted = Committed::review(&mut store, PLAIN, &prior, "valid_structure_only");
            prior["verdict"] = json!("blocked");
            let blocked = Committed::review(&mut store, PLAIN, &prior, "incomplete");
            let mut citing = base("review-2", "pass");
            citing["verification"][0]["object"] = json!(unlinked);
            let rejected = Committed::review(&mut store, PLAIN, &citing, "rejected");
            let original = rejected.result["original"].as_str().unwrap().to_owned();

            for (verdict, validation, moved) in sources {
                let review = source(&store, verdict, "shared-F1", true);
                let repeat = commit(&mut store, &review, validation);
                let review = source(&store, verdict, "review-1-F1", true);
                let distinct = commit(&mut store, &review, validation);

                // Repeat of an accepted identity: refused before any change.
                let mut record = stage_record();
                let replayed = store.replay(&mut record, PLAIN, &accepted, false, &earlier);
                assert_eq!(replayed.unwrap(), None);
                assert!(record.findings.contains("shared-F1"));
                let findings = record.findings.clone();
                let registered = record.registered.clone();
                let outcome = store.replay(&mut record, command, &repeat, false, &first);
                refused(outcome.map(drop), duplicate);
                assert_eq!(record.reviews.len(), 1, "{command}");
                assert_eq!(record.findings, findings);
                assert_eq!(record.registered, registered);
                assert!(record.legacy_cited.is_empty() && record.streams.is_empty());
                assert!(record.continuation_reviews.is_empty());
                // The later legacy rejection stays preserved unconfirmed,
                // and `task check` lists it.
                let outcome = store.replay(&mut record, PLAIN, &rejected, false, &later);
                assert_eq!(outcome.unwrap(), None);
                assert_eq!(record.unresolved_rejections, vec![original.clone()]);
                let mut checked = json!({"evidence_limit": "Synthetic limit"});
                report_unconfirmed_rejections(&mut checked, &record.unresolved_rejections);
                assert_eq!(checked[UNCONFIRMED_REJECTIONS_FIELD], json!([original]));

                // Control, distinct identity: the citation is proven and the
                // later rejection is refused as live validation would.
                let mut record = stage_record();
                let replayed = store.replay(&mut record, PLAIN, &accepted, false, &earlier);
                assert_eq!(replayed.unwrap(), None);
                let changed = store.replay(&mut record, command, &distinct, false, &first);
                assert_eq!(changed.unwrap().as_deref(), moved, "{command}");
                assert!(record.legacy_cited.contains(&unlinked));
                let outcome = store.replay(&mut record, PLAIN, &rejected, false, &later);
                refused(outcome.map(drop), passes);

                // Control, incomplete earlier review: it adds no identity, so
                // the same repeat replays and proves its citation.
                let mut record = stage_record();
                let replayed = store.replay(&mut record, PLAIN, &blocked, false, &earlier);
                assert_eq!(replayed.unwrap().as_deref(), Some("review-3"));
                assert!(record.findings.is_empty());
                let changed = store.replay(&mut record, command, &repeat, false, &first);
                assert_eq!(changed.unwrap().as_deref(), moved, "{command}");
                assert!(record.legacy_cited.contains(&unlinked));
                let outcome = store.replay(&mut record, PLAIN, &rejected, false, &later);
                refused(outcome.map(drop), passes);

                // Format 9 keeps its strict rule: the repeat is refused and a
                // distinct identity replays. These sources cite only what
                // provenance registered.
                for (id, repeated) in [("shared-F1", true), ("review-1-F1", false)] {
                    let review = source(&store, verdict, id, false);
                    let import = commit(&mut store, &review, validation);
                    let mut record = stage_record();
                    let replayed = store.replay(&mut record, PLAIN, &accepted, true, &earlier);
                    assert_eq!(replayed.unwrap(), None);
                    let outcome = store.replay(&mut record, command, &import, true, &first);
                    if repeated {
                        refused(outcome.map(drop), duplicate);
                        assert_eq!(record.reviews.len(), 1);
                    } else {
                        assert_eq!(outcome.unwrap().as_deref(), moved, "{command}");
                    }
                    assert!(record.legacy_cited.is_empty());
                }
            }
        }
    }

    /// Disposition-level regression for final registry membership of the
    /// citations of legacy chunked originals. Live chunked prevalidation
    /// applied the cached registry citation check to every verification
    /// entry before either disposition, and registry writes only insert. In
    /// a record before format 9, every object that the entries chunked replay
    /// verified cite must therefore still be in the final registry, even when
    /// an unrelated structure rule keeps that original from teaching
    /// registration. Covered for an accepted, a current incomplete (linked
    /// evidence) and a historical incomplete (unlinked) result: valid
    /// witnesses alone, a well-shaped ordinary citation of an absent object,
    /// and an unrelated structure failure, alone and together. A failing
    /// import changes nothing. Controls: an original whose citations exist
    /// stays readable and, failing the structure, proves nothing; format 9
    /// keeps its structure refusal.
    #[test]
    fn legacy_chunked_citations_stay_in_the_final_registry_whatever_the_structure() {
        let absent_error = "final registry lacks";
        let structure_error = "differs from the live review structure";
        let mut store = Store::new();
        let stage = ChunkStage::new(&mut store, agy_review::POLICY);
        let owner = stage.reviewer(false);
        let first = [owner.target()];
        let evidence = stage.evidence(&store, "review-1");
        let unlinked = store.put(
            b"Synthetic object registered without a committed link",
            "review/agy-chunk-evidence",
        );
        let absent = hash(b"Synthetic object no operation registered");
        assert!(!store.objects.contains_key(&absent));
        let mut second = native("reviewer", "completed", &stage.packet);
        second.id = "review-2".into();
        let later = [second.target()];
        let mut citing = current_review("review-2", "pass");
        citing["artifact"] = json!(stage.artifact);
        citing["packet"] = json!(stage.packet);
        citing["verification"][0]["object"] = json!(unlinked);
        let rejected = Committed::review(&mut store, PLAIN, &citing, "rejected");
        let original = rejected.result["original"].as_str().unwrap().to_owned();
        // Accepted, current incomplete naming its evidence, and historical
        // incomplete naming none.
        let sources = [
            ("pass", "valid_structure_only", None, true),
            ("blocked", "incomplete", Some("review-1"), true),
            ("blocked", "incomplete", Some("review-1"), false),
        ];
        // Unrelated structure failures that the review alone decides.
        let failures = [("limits", json!(" ")), ("tool_boundary", json!(""))];
        for (verdict, validation, moved, linked) in sources {
            // A chunked original that echoes every position witness, also
            // cites `object` in a well-shaped ordinary entry when given, and
            // sets `field` to `value` when given.
            let chunked =
                |store: &mut Store, object: Option<&str>, defect: Option<&(&str, Value)>| {
                    let mut review = stage.review(store, verdict);
                    if let Some(object) = object {
                        let entries = review["verification"].as_array_mut().unwrap();
                        entries.push(json!({"category": "verified_observation",
                        "description": "Synthetic cited", "object": object}));
                    }
                    if let Some((field, value)) = defect {
                        review[*field] = value.clone();
                    }
                    let mut import = Committed::review(store, CHUNKED, &review, validation);
                    if linked {
                        import.chunk_evidence(store, evidence.clone());
                    }
                    import
                };

            // Control: valid witnesses alone replay in both formats.
            let witnessed = chunked(&mut store, None, None);
            for typed in [false, true] {
                let mut record = stage.record();
                let changed = store.replay(&mut record, CHUNKED, &witnessed, typed, &first);
                assert_eq!(changed.unwrap().as_deref(), moved);
            }
            // Control: a well-shaped absent citation with no other defect.
            let contradicted = chunked(&mut store, Some(absent.as_str()), None);
            let mut record = stage.record();
            let outcome = store.replay(&mut record, CHUNKED, &contradicted, false, &first);
            refused(outcome.map(drop), absent_error);
            assert!(record.legacy_cited.is_empty() && record.reviews.is_empty());

            for defect in &failures {
                // Witnesses alone, or a citation that exists, with an
                // unrelated structure failure: the older shape stays readable
                // before format 9 and proves nothing, so a later rejection
                // that relies on the citation stays unconfirmed.
                for object in [None, Some(unlinked.as_str())] {
                    let import = chunked(&mut store, object, Some(defect));
                    let mut record = stage.record();
                    let changed = store.replay(&mut record, CHUNKED, &import, false, &first);
                    assert_eq!(changed.unwrap().as_deref(), moved, "{}", defect.0);
                    assert!(record.legacy_cited.is_empty());
                    let outcome = store.replay(&mut record, PLAIN, &rejected, false, &later);
                    assert_eq!(outcome.unwrap(), None);
                    assert_eq!(record.unresolved_rejections, vec![original.clone()]);
                    // Format 9 keeps its structure refusal.
                    let mut record = stage.record();
                    let outcome = store.replay(&mut record, CHUNKED, &import, true, &first);
                    refused(outcome.map(drop), structure_error);
                    assert!(record.reviews.is_empty());
                }
                // An absent citation beside the unrelated failure: the final
                // registry contradicts the check live import passed, so the
                // import is refused before any replay state changes.
                let import = chunked(&mut store, Some(absent.as_str()), Some(defect));
                let mut record = stage.record();
                let registered = record.registered.clone();
                let outcome = store.replay(&mut record, CHUNKED, &import, false, &first);
                refused(outcome.map(drop), absent_error);
                assert!(record.legacy_cited.is_empty() && record.reviews.is_empty());
                assert_eq!(record.registered, registered);
                let outcome = store.replay(&mut record, PLAIN, &rejected, false, &later);
                assert_eq!(outcome.unwrap(), None);
                assert_eq!(record.unresolved_rejections, vec![original.clone()]);
                // Format 9 reports its own structure rule first.
                let mut record = stage.record();
                let outcome = store.replay(&mut record, CHUNKED, &import, true, &first);
                refused(outcome.map(drop), structure_error);
                assert!(record.reviews.is_empty());
            }
        }
    }

    /// `task check` keeps its earlier result shape for a record without a
    /// preserved unconfirmed rejection. Otherwise it lists the exact
    /// originals and states the validation limit, while integrity and
    /// committed status keep their verified values for dispatch.
    #[test]
    fn task_check_reports_unconfirmed_legacy_rejections_only_when_preserved() {
        let base = json!({
            "integrity": "verified",
            "committed_status": "verified",
            "evidence_limit": "Synthetic limit"
        });
        let mut unchanged = base.clone();
        report_unconfirmed_rejections(&mut unchanged, &[]);
        assert_eq!(unchanged, base);

        let original = hash(b"Synthetic preserved rejection");
        let mut reported = base.clone();
        report_unconfirmed_rejections(&mut reported, std::slice::from_ref(&original));
        assert_eq!(reported[UNCONFIRMED_REJECTIONS_FIELD], json!([original]));
        assert_eq!(reported["integrity"], "verified");
        assert_eq!(reported["committed_status"], "verified");
        let limit = reported["evidence_limit"].as_str().unwrap();
        assert!(limit.starts_with("Synthetic limit; "));
        assert!(limit.contains(UNCONFIRMED_REJECTIONS_FIELD));
        assert_eq!(
            reported.as_object().unwrap().len(),
            base.as_object().unwrap().len() + 1
        );
    }

    #[test]
    fn typed_reviews_need_evidence_registered_by_their_revision_and_new_finding_ids() {
        let needle = "differs from the live record at its revision";
        let native = reviewer();
        let mut second = reviewer();
        second.id = "review-2".into();
        let finding = |id: &str| {
            let mut finding = current_finding(false);
            finding["id"] = json!(id);
            finding
        };
        for (verdict, validation, moved) in [
            ("pass", "valid_structure_only", None),
            ("blocked", "incomplete", Some("review-1")),
        ] {
            let mut store = Store::new();
            // An object that no operation ever registered, and one that the
            // final registry holds because a later revision registered it,
            // though no committed provenance registered it by this revision.
            let missing = hash(b"Synthetic source never registered");
            let later = store.put(b"Synthetic source registered later", "artifact/source");
            for object in [&missing, &later] {
                let mut review = current_review("review-1", verdict);
                review["verification"][0]["object"] = json!(object);
                let import = Committed::review(&mut store, PLAIN, &review, validation);
                let replay = |record: &mut CommittedRecord, typed: bool| {
                    store.replay(record, PLAIN, &import, typed, &[native.target()])
                };
                // A format 9 record refuses the disposition before anything
                // changes.
                let mut record = committed_stage();
                let outcome = replay(&mut record, true);
                refused(outcome.map(drop), "evidence object not frozen");
                assert!(record.reviews.is_empty() && record.findings.is_empty());
                // Control: the same object registered by an earlier revision.
                let mut record = committed_stage();
                record.register(object);
                assert_eq!(replay(&mut record, true).unwrap().as_deref(), moved);
                // Legacy replay can infer membership from this successful
                // citation only when the final registry still holds the object.
                let mut record = committed_stage();
                let outcome = replay(&mut record, false);
                if object == &missing {
                    refused(outcome.map(drop), "final registry lacks");
                    assert!(record.reviews.is_empty() && record.legacy_cited.is_empty());
                } else {
                    assert_eq!(outcome.unwrap().as_deref(), moved);
                    assert!(record.legacy_cited.contains(object));
                }
            }

            // A finding identity of an earlier accepted review. Live
            // validation refused the repeat before either disposition in
            // every record format, so a current-specification original that
            // repeats it is refused by both replay branches.
            for (earlier, current, repeated) in [
                ("shared-F1", "shared-F1", true),
                ("shared-F1", "review-1-F1", false),
            ] {
                let mut prior = current_review("review-2", "changes_required");
                prior["findings"] = json!([finding(earlier)]);
                let first = Committed::review(&mut store, PLAIN, &prior, "valid_structure_only");
                let mut review = current_review("review-1", verdict);
                review["findings"] = json!([finding(current)]);
                let import = Committed::review(&mut store, PLAIN, &review, validation);
                for typed in [false, true] {
                    let mut record = committed_stage();
                    let targets = [second.target()];
                    store
                        .replay(&mut record, PLAIN, &first, typed, &targets)
                        .unwrap();
                    assert!(record.findings.contains(earlier));
                    let targets = [native.target()];
                    let outcome = store.replay(&mut record, PLAIN, &import, typed, &targets);
                    if repeated {
                        let error = outcome.err().unwrap().to_string();
                        assert!(
                            error.contains(needle) && error.contains("duplicate finding identity"),
                            "{error}"
                        );
                        // Only the earlier review was accepted.
                        assert_eq!(record.reviews.len(), 1);
                    } else {
                        assert_eq!(outcome.unwrap().as_deref(), moved);
                    }
                }
                // Genuine older shape: an original the current specification
                // cannot read keeps its recorded disposition before format 9,
                // whatever identity it repeats, and proves nothing.
                let mut historical = retained_review(verdict, json!([finding(current)]));
                historical["fresh_session"] = json!("Observed fresh session");
                let older = Committed::review(&mut store, PLAIN, &historical, validation);
                let mut record = committed_stage();
                store
                    .replay(&mut record, PLAIN, &first, false, &[second.target()])
                    .unwrap();
                let outcome = store.replay(&mut record, PLAIN, &older, false, &[native.target()]);
                assert_eq!(outcome.unwrap().as_deref(), moved);
                assert!(record.legacy_cited.is_empty());
            }
            // An incomplete earlier review adds no finding to the record, so
            // its identities stay available in both formats.
            let mut prior = current_review("review-2", "blocked");
            prior["findings"] = json!([finding("shared-F1")]);
            let first = Committed::review(&mut store, PLAIN, &prior, "incomplete");
            let mut review = current_review("review-1", verdict);
            review["findings"] = json!([finding("shared-F1")]);
            let import = Committed::review(&mut store, PLAIN, &review, validation);
            for typed in [false, true] {
                let mut record = committed_stage();
                let targets = [second.target()];
                store
                    .replay(&mut record, PLAIN, &first, typed, &targets)
                    .unwrap();
                assert!(record.findings.is_empty());
                let outcome = store.replay(&mut record, PLAIN, &import, typed, &[native.target()]);
                assert_eq!(outcome.unwrap().as_deref(), moved);
            }
        }
    }

    /// Narrow validation fixture for the citation rule that live typed
    /// validation and typed replay share. The final registry of a format 9
    /// record may hold an object that no committed result links, such as the
    /// transport evidence a historical incomplete chunked import registered
    /// without naming it. Live validation reads the registrations that replay
    /// derived, never that registry, so it refuses what replay refuses.
    #[test]
    fn live_typed_reviews_cite_only_registrations_that_replay_proves() {
        let needle = "evidence object not frozen";
        let citing = |object: &str| -> ReviewSpec {
            let mut review = current_review("review-1", "pass");
            review["verification"][0]["object"] = json!(object);
            serde_json::from_value(review).unwrap()
        };
        let unlinked = hash(b"Synthetic evidence a historical chunked import left unlinked");
        let own = hash(b"Synthetic object this import registered before validation");
        let never = hash(b"Synthetic object no operation registered");
        // Replay derived `a1` and `p1` from committed provenance.
        let record = committed_stage();
        let prior = Some(&record.registered);
        // The final registry holds every object except `never`.
        let cached: BTreeMap<String, String> = [
            ("a1", "artifact/manifest"),
            ("p1", "packet/common-body"),
            (unlinked.as_str(), "review/agy-chunk-evidence"),
            (own.as_str(), "review/freehand-evidence"),
        ]
        .into_iter()
        .map(|(id, kind)| (id.to_owned(), kind.to_owned()))
        .collect();
        let pending = [own.as_str()];
        // Format 9: the unlinked object is refused live, with or without
        // this import's pending objects, exactly as replay refuses it.
        for pending in [&[][..], &pending[..]] {
            refused(
                Citable::at(prior, &cached, pending).check(&citing(&unlinked)),
                needle,
            );
            refused(record.recorded(&citing(&unlinked), pending), needle);
        }
        // Controls: known prior evidence in both, and the legitimate pending
        // evidence of this import. Chunked prevalidation has none pending.
        for pending in [&[][..], &pending[..]] {
            Citable::at(prior, &cached, pending)
                .check(&citing("p1"))
                .unwrap();
            record.recorded(&citing("p1"), pending).unwrap();
        }
        Citable::at(prior, &cached, &pending)
            .check(&citing(&own))
            .unwrap();
        record.recorded(&citing(&own), &pending).unwrap();
        refused(
            Citable::at(prior, &cached, &[]).check(&citing(&own)),
            needle,
        );
        refused(record.recorded(&citing(&own), &[]), needle);
        // A record before format 9 keeps the cached registry rule.
        for object in [unlinked.as_str(), own.as_str(), "a1"] {
            Citable::at(None, &cached, &[])
                .check(&citing(object))
                .unwrap();
        }
        refused(
            Citable::at(None, &cached, &[]).check(&citing(&never)),
            needle,
        );
    }

    #[test]
    fn legacy_cached_continuation_reviews_keep_their_verified_fresh_session() {
        let needle = "fresh_session differs from its verified original";
        let mut replacement = reviewer();
        replacement.continuation = true;
        // A historical original of a continuation review, in its recorded
        // shape, which names the replacement's completed invocation.
        let mut original = retained_review("pass", json!([]));
        original["fresh_session"] = json!(SESSION);
        let mut record = committed_stage();
        record
            .accept_review("r1", original, Some(&replacement.target()))
            .unwrap();
        assert!(record.continuation_reviews.contains("r1"));
        // Control: the cached review names the same session.
        let mut named = current_review("review-1", "pass");
        named["fresh_session"] = json!(SESSION);
        record
            .check_cached_reviews(&[cached_review("r1", &named)], false)
            .unwrap();
        // Cache only: every field that decides eligibility still equals the
        // original, but the cached review names another session.
        let mut renamed = named.clone();
        for other in ["host-session-other", "Synthetic session"] {
            renamed["fresh_session"] = json!(other);
            let cached = [cached_review("r1", &renamed)];
            refused(record.check_cached_reviews(&cached, false), needle);
        }
        // Format 9 compares the complete original, session included.
        let mut full = committed_stage();
        full.accept_review("r1", named.clone(), Some(&replacement.target()))
            .unwrap();
        full.check_cached_reviews(&[cached_review("r1", &named)], true)
            .unwrap();
        let cached = [cached_review("r1", &renamed)];
        refused(full.check_cached_reviews(&cached, true), REVIEWS_ERROR);
        // Control: an ordinary historical review imposes no session
        // requirement, whether its original recorded another observation or
        // none at all.
        let ordinary = reviewer();
        for fresh in [None, Some("Observed fresh session"), Some(SESSION)] {
            let mut original = retained_review("pass", json!([]));
            if let Some(fresh) = fresh {
                original["fresh_session"] = json!(fresh);
            }
            let mut record = committed_stage();
            record
                .accept_review("r1", original, Some(&ordinary.target()))
                .unwrap();
            assert!(record.continuation_reviews.is_empty());
            for cached in [&named, &renamed, &current_review("review-1", "pass")] {
                record
                    .check_cached_reviews(&[cached_review("r1", cached)], false)
                    .unwrap();
            }
            // Membership stays bound for every review.
            refused(record.check_cached_reviews(&[], false), REVIEWS_ERROR);
        }
    }

    #[test]
    fn one_terminal_stream_per_freehand_assignment_and_invocation() {
        let mut record = CommittedRecord::default();
        record.retain_stream("review-1", ID, "stream-a").unwrap();
        // A genuine repeat of the same stream stays consistent.
        record.retain_stream("review-1", ID, "stream-a").unwrap();
        refused(
            record.retain_stream("review-1", ID, "stream-b"),
            "already retained a different terminal stream",
        );
        // A reconciled retry has a new invocation, and another assignment
        // keeps its own stream.
        let retry = "20261209-181503-aaaaba";
        record.retain_stream("review-1", retry, "stream-b").unwrap();
        record.retain_stream("review-2", ID, "stream-c").unwrap();
        // The refused stream replaced nothing.
        assert_eq!(record.streams.len(), 3);
        let key = ("review-1".to_owned(), ID.to_owned());
        assert_eq!(record.streams[&key], "stream-a");
    }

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

    fn tool(kind: &str) -> Value {
        json!({"type":kind,"tool":"edit_file"})
    }

    fn writer_result(calls: u64) -> Value {
        let mut last = result();
        last["usage"]["tool_calls"] = json!(calls);
        last
    }

    fn writer_rejected(events: &[Value], needle: &str) {
        let error = check_role_stream(&stream(events), MODEL, true)
            .err()
            .unwrap()
            .to_string();
        assert!(error.contains(needle), "{error}");
    }

    #[test]
    fn both_roles_reject_tool_activity_on_stream_boundaries() {
        let mut first = session();
        first["usage"]["tool_calls"] = json!(1);
        let opening = [first, result()];
        rejected(&opening, "opening session reports unexpected tool activity");
        writer_rejected(&opening, "opening session reports unexpected tool activity");
        let mut last = result();
        last["tool"] = json!("bash");
        let terminal = [session(), last];
        rejected(
            &terminal,
            "terminal result contains an unexpected tool field",
        );
        writer_rejected(
            &terminal,
            "terminal result contains an unexpected tool field",
        );
    }

    #[test]
    fn writer_streams_account_for_every_counted_tool_call() {
        let (start, end) = (tool("tool_start"), tool("tool_end"));
        let two = [
            session(),
            start.clone(),
            start.clone(),
            end.clone(),
            end.clone(),
            writer_result(2),
        ];
        let counted = check_role_stream(&stream(&two), MODEL, true).unwrap();
        assert_eq!(counted.tool_calls, 2);
        let zero = check_role_stream(&stream(&[session(), result()]), MODEL, true).unwrap();
        assert_eq!(zero.tool_calls, 0);
        // Reviewer rules are unchanged for the same stream.
        rejected(&two, "tool activity");
        let count = "do not match the reported tool call count";
        writer_rejected(&[session(), start.clone(), end.clone(), result()], count);
        writer_rejected(&[session(), start.clone(), writer_result(1)], count);
        let mut missing = result();
        missing["usage"] = json!({});
        writer_rejected(&[session(), missing], count);
        let unfinished = [session(), start.clone(), end.clone()];
        writer_rejected(&unfinished, "completed terminal");
        let early = [session(), end, start, writer_result(1)];
        writer_rejected(&early, "tool_end precedes its tool_start");
        let unknown = [session(), tool("tool_call"), writer_result(0)];
        writer_rejected(&unknown, "unrecognized tool event");
    }
}
