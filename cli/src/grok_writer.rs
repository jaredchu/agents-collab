//! Evidence contract for the tool-disabled Grok proposal and host approval.
use crate::{
    Assignment, Observation, Receipt, State, grok_acp::Phase, nonempty, profile, storage::*,
};
use anyhow::{Context, Result, ensure};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::{collections::BTreeMap, path::Path};

const PROPOSAL_FORMAT: u64 = 12;
pub const RECORD_FORMAT: u64 = 13;
const MAX_FILE: usize = 4096;
const MAX_FILES: usize = 8;

#[derive(Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Completion {
    pub packet: String,
    pub artifact: String,
    pub provider_json: String,
    pub approved_files: BTreeMap<String, String>,
    pub checks: BTreeMap<String, Check>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    acp: Option<crate::grok_acp::Witness>,
}

#[derive(Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Check {
    approved_files: BTreeMap<String, String>,
    output: String,
    exit_code: i32,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Proposal {
    assignment: String,
    packet: String,
    artifact: String,
    files: Vec<Replacement>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Replacement {
    path: String,
    content: String,
}

fn selected(a: &Assignment) -> bool {
    a.spec.role == "writer" && a.requested.transport == profile::GROK_WRITER
}

fn writer_format(format: u64) -> bool {
    matches!(format, PROPOSAL_FORMAT | RECORD_FORMAT)
}

fn acp_session(r: &Receipt) -> Option<&str> {
    Some(&r.grok_writer.as_ref()?.acp.as_ref()?.session)
}

fn check_invocation(s: &State, a: &Assignment, r: &Receipt) -> Result<()> {
    for session in r.invocation.as_deref().into_iter().chain(acp_session(r)) {
        ensure!(
            !s.assignments.iter().any(|other| {
                other.spec.id != a.spec.id
                    && (selected(a) || selected(other))
                    && other.observations.iter().any(|o| {
                        o.receipt.invocation.as_deref() == Some(session)
                            || acp_session(&o.receipt) == Some(session)
                    })
            }),
            "Grok writer invocation must be distinct from all other assignments"
        );
    }
    Ok(())
}

fn baseline<'a>(s: &'a State, a: &Assignment) -> Result<&'a crate::Artifact> {
    let packet = s
        .packets
        .iter()
        .find(|p| p.id == a.spec.packet)
        .context("Grok writer requires a retained packet")?;
    ensure!(
        packet.spec.purpose == "writer_context",
        "invalid Grok writer packet purpose"
    );
    s.artifacts
        .iter()
        .find(|artifact| artifact.id == packet.spec.artifact)
        .context("Grok writer requires a retained baseline artifact")
}

fn qualified_scope(s: &State, a: &Assignment, root: &Path) -> Result<()> {
    let base = baseline(s, a)?;
    ensure!(
        !a.spec.editable_scope.is_empty() && a.spec.editable_scope.len() <= MAX_FILES,
        "Grok writer supports one to eight exact editable files"
    );
    let mut has_nonempty = false;
    for path in &a.spec.editable_scope {
        let entry = base
            .manifest
            .entries
            .iter()
            .find(|entry| entry.path == *path)
            .context("Grok writer scope must name exact frozen files")?;
        ensure!(
            entry.kind == "file",
            "Grok writer scope requires regular files"
        );
        let body = object(
            root,
            entry.object.as_deref().context("missing frozen file")?,
        )?;
        ensure!(
            body.len() <= MAX_FILE && !body.contains(&0) && std::str::from_utf8(&body).is_ok(),
            "Grok writer scope requires bounded UTF-8 text files"
        );
        has_nonempty |= !body.is_empty();
    }
    ensure!(
        s.schema_version != RECORD_FORMAT || has_nonempty,
        "Grok ACP writer requires at least one nonempty editable file"
    );
    Ok(())
}

fn check_evidence(
    s: &State,
    root: &Path,
    a: &Assignment,
    r: &Receipt,
    e: &Completion,
    checkpoint: Option<&Completion>,
) -> Result<()> {
    let interrupted = r.state == "interrupted";
    let base = baseline(s, a)?;
    ensure!(
        e.packet == a.spec.packet
            && e.artifact == base.id
            && r.exit_code == Some(if interrupted { -9 } else { 0 }),
        "Grok writer completion differs from its frozen packet or expected process exit"
    );
    let provider: Value = parse(e.provider_json.as_bytes())?;
    let session = provider["sessionId"]
        .as_str()
        .context("missing Grok provider session")?;
    let models = provider["modelUsage"]
        .as_object()
        .context("missing Grok model receipt")?;
    ensure!(
        Some(session) == r.invocation.as_deref()
            && r.interface_model.as_deref() == Some(&a.requested.model)
            && r.interface_effort.as_deref() == Some(&a.requested.reasoning)
            && provider["type"] == "result"
            && provider["subtype"] == "success"
            && provider["is_error"] == false
            && provider["stopReason"] == "end_turn"
            && provider["num_turns"] == 1
            && provider["requestId"]
                .as_str()
                .is_some_and(|id| !id.is_empty())
            && provider["usage"]["input_tokens"]
                .as_u64()
                .is_some_and(|count| count > 0)
            && provider["usage"]["output_tokens"]
                .as_u64()
                .is_some_and(|count| count > 0)
            && models.len() == 1
            && (models.contains_key("grok-4.7") || models.contains_key("grok-4.7-build")),
        "Grok provider receipt differs from the assigned invocation or qualified inference"
    );
    let proposal: Proposal = parse(
        provider["result"]
            .as_str()
            .context("missing Grok proposal")?
            .as_bytes(),
    )?;
    ensure!(
        proposal.assignment == a.spec.id
            && proposal.packet == e.packet
            && proposal.artifact == e.artifact,
        "Grok proposal differs from the writer assignment, packet or artifact"
    );
    ensure!(!proposal.files.is_empty(), "empty Grok writer proposal");
    let mut replacements = BTreeMap::new();
    let mut acp_files = BTreeMap::new();
    for file in proposal.files {
        let entry = base
            .manifest
            .entries
            .iter()
            .find(|entry| entry.path == file.path)
            .context("Grok replacement is outside frozen source")?;
        let digest = hash(file.content.as_bytes());
        ensure!(
            a.spec.editable_scope.contains(&file.path)
                && entry.kind == "file"
                && file.content.len() <= MAX_FILE
                && !file.content.contains('\0')
                && entry.object.as_deref() != Some(digest.as_str())
                && replacements.insert(file.path.clone(), digest).is_none(),
            "Grok replacement is out of scope, invalid or duplicated"
        );
        if s.schema_version == RECORD_FORMAT {
            let original = object(
                root,
                entry
                    .object
                    .as_deref()
                    .context("missing ACP baseline file")?,
            )?;
            acp_files.insert(file.path, (String::from_utf8(original)?, file.content));
        }
    }
    ensure!(
        replacements == e.approved_files,
        "Grok proposal differs from host-approved file digests"
    );
    if s.schema_version == RECORD_FORMAT {
        let witness = e
            .acp
            .as_ref()
            .context("Grok writer completion requires the approved ACP session")?;
        ensure!(
            s.spec
                .decision_authorities
                .contains(&witness.approval_actor),
            "ACP approval requires a declared task authority"
        );
        let digest = hash(e.provider_json.as_bytes());
        let phase = if interrupted {
            Phase::Interrupted
        } else if let Some(prior) = checkpoint {
            let prefix = prior
                .acp
                .as_ref()
                .context("missing interrupted ACP witness")?;
            ensure!(
                prior.provider_json == e.provider_json
                    && prior.approved_files == replacements
                    && prefix.session != witness.session
                    && prefix.approval_actor == witness.approval_actor,
                "ACP recovery requires the original proposal, approvals and a fresh session"
            );
            let confirmed =
                crate::grok_acp::verify(prefix, session, &digest, &acp_files, Phase::Interrupted)?;
            acp_files.retain(|path, _| !confirmed.contains(path));
            Phase::Resumed
        } else {
            Phase::Ordinary
        };
        crate::grok_acp::verify(witness, session, &digest, &acp_files, phase)?;
        if interrupted {
            ensure!(
                e.checks.is_empty(),
                "interrupted ACP cannot claim completed checks"
            );
            return Ok(());
        }
    } else {
        ensure!(
            e.acp.is_none(),
            "Legacy Grok writer record cannot retain ACP evidence"
        );
    }
    ensure!(
        e.checks.len() == s.spec.required_checks.len() && !e.checks.is_empty(),
        "Grok writer completion requires exact host check coverage"
    );
    for name in &s.spec.required_checks {
        let check = e
            .checks
            .get(name)
            .context("missing required Grok writer check")?;
        ensure!(
            check.exit_code == 0 && check.approved_files == replacements,
            "Grok writer check failed or evaluated different bytes"
        );
        nonempty(&check.output, "Grok writer check output")?;
    }
    Ok(())
}

pub(crate) fn check_retry_time(a: &Assignment, r: &Receipt, at: u64) -> Result<()> {
    if r.grok_proposal_retry.is_some() {
        ensure!(
            at < a.deadline.context("missing Grok writer deadline")?,
            "original Grok writer deadline expired"
        );
    }
    Ok(())
}

// The record can prove the exact interruption and the authority's decision.
// Absence and empty local output are host checks, not provider attestations.
fn check_retry(
    a: &Assignment,
    history: &[Observation],
    r: &Receipt,
    reference: &str,
) -> Result<()> {
    let [launch, first, stop] = history else {
        anyhow::bail!("Grok proposal retry requires one interrupted first attempt");
    };
    let failed = &stop.receipt;
    ensure!(
        launch.receipt.state == "launching"
            && first.receipt.state == "running"
            && first.receipt.invocation.is_some()
            && failed.state == "interrupted"
            && failed.invocation == first.receipt.invocation
            && failed.grok_writer.is_none()
            && failed.exit_code.is_none()
            && failed.reconciled
            && failed.absence_established
            && reference == stop.raw
            && r.reconciled
            && r.absence_established
            && r.invocation.is_some()
            && r.invocation != failed.invocation
            && r.exit_code.is_none()
            && [&first.receipt, failed, r]
                .iter()
                .all(
                    |receipt| receipt.interface_model.as_ref() == Some(&a.requested.model)
                        && receipt.interface_effort.as_ref() == Some(&a.requested.reasoning)
                ),
        "Grok proposal retry requires the exact reconciled interruption and a fresh session"
    );
    Ok(())
}

// Live mutations and replay validate the same historical prefix. A proposal
// retry changes the inference ID. An ACP resume must keep that ID.
fn check_step(
    s: &State,
    root: &Path,
    a: &Assignment,
    history: &[Observation],
    r: &Receipt,
) -> Result<()> {
    if writer_format(s.schema_version) {
        check_invocation(s, a, r)?;
    }
    let recovery = selected(a) && s.schema_version == RECORD_FORMAT;
    let interrupted = recovery && r.state == "interrupted" && r.grok_writer.is_some();
    if let Some(reference) = &r.grok_proposal_retry {
        ensure!(
            recovery && r.state == "running" && r.grok_resume.is_none() && r.grok_writer.is_none(),
            "unexpected Grok proposal retry"
        );
        return check_retry(a, history, r, reference);
    }
    if let Some(session) = acp_session(r) {
        ensure!(
            !history
                .iter()
                .any(|obs| obs.receipt.invocation.as_deref() == Some(session)),
            "Grok ACP cannot reuse an inference session"
        );
    }
    ensure!(
        r.grok_resume.is_none() || recovery && r.state == "running",
        "unexpected Grok recovery reference"
    );
    ensure!(
        r.grok_writer.is_none() || interrupted || selected(a) && r.state == "completed",
        "unexpected Grok writer evidence"
    );
    if !selected(a) {
        return Ok(());
    }
    let previous = history.last().context("missing prior Grok observation");
    if r.state == "running" {
        let prior = previous?;
        if let Some(reference) = &r.grok_resume {
            ensure!(
                prior.receipt.state == "interrupted"
                    && prior.receipt.grok_writer.is_some()
                    && reference == &prior.raw
                    && r.invocation == prior.receipt.invocation
                    && r.reconciled
                    && r.absence_established
                    && r.exit_code.is_none()
                    && r.interface_model.as_ref() == Some(&a.requested.model)
                    && r.interface_effort.as_ref() == Some(&a.requested.reasoning),
                "ACP resume requires the committed interruption and original inference session"
            );
        } else {
            ensure!(
                prior.receipt.state == "launching",
                "Grok writer requires a fresh launch intent"
            );
        }
    } else if r.state == "completed" || interrupted {
        let running = &previous?.receipt;
        ensure!(
            writer_format(s.schema_version)
                && running.state == "running"
                && running.invocation == r.invocation,
            "Grok writer completion requires the original running invocation"
        );
        let checkpoint = if running.grok_resume.is_some() {
            Some(
                history
                    .iter()
                    .rev()
                    .nth(1)
                    .and_then(|o| o.receipt.grok_writer.as_ref())
                    .context("missing committed interruption")?,
            )
        } else {
            None
        };
        ensure!(
            !interrupted || (checkpoint.is_none() && r.reconciled && r.absence_established),
            "ACP interruption requires first-attempt reconciled absence"
        );
        qualified_scope(s, a, root)?;
        check_evidence(
            s,
            root,
            a,
            r,
            r.grok_writer
                .as_ref()
                .context("Grok writer requires original proposal, exact approvals and checks")?,
            checkpoint,
        )?;
    }
    Ok(())
}

pub(crate) fn check_next(s: &State, root: &Path, r: &Receipt) -> Result<()> {
    let a = s
        .assignments
        .iter()
        .find(|a| a.spec.id == r.assignment)
        .context("unknown assignment")?;
    if selected(a) {
        ensure!(
            writer_format(s.schema_version) && s.state == "active",
            "Grok writer observation requires an active versioned record"
        );
        if r.state == "launching" {
            qualified_scope(s, a, root)?;
        }
        if r.grok_resume.is_some() || r.grok_proposal_retry.is_some() {
            ensure!(
                a.state == "interrupted"
                    && s.current_artifact.as_ref() == Some(&baseline(s, a)?.id),
                "Grok recovery requires the current frozen baseline and interrupted writer"
            );
        }
    }
    check_step(s, root, a, &a.observations, r)
}

pub(crate) fn verify_history(s: &State, root: &Path) -> Result<()> {
    // Legacy replay binds assignments by ID. The latest Grok writer also
    // depends on preparation order, so verify that order from the ledger.
    if writer_format(s.schema_version) {
        let writers: Vec<_> = s
            .assignments
            .iter()
            .filter(|a| selected(a))
            .map(|a| &a.spec.id)
            .collect();
        let mut recorded = Vec::new();
        for event in s
            .events
            .iter()
            .filter(|event| event.command == "assignment prepare")
        {
            let spec: crate::AssignmentSpec = parse(&object(root, &event.input_hash)?)?;
            if writers.contains(&&spec.id) {
                recorded.push(spec.id);
            }
        }
        ensure!(
            recorded.iter().eq(writers.into_iter()),
            "Grok writer assignment order differs from committed preparation"
        );
    }
    for a in &s.assignments {
        for (i, o) in a.observations.iter().enumerate() {
            check_step(s, root, a, &a.observations[..i], &o.receipt)?;
            if o.receipt.grok_proposal_retry.is_some() {
                let event = s
                    .events
                    .iter()
                    .find(|event| {
                        event.command == "assignment observe" && event.input_hash == o.raw
                    })
                    .context("missing Grok proposal retry event")?;
                ensure!(
                    s.spec.decision_authorities.contains(&event.actor),
                    "unauthorized Grok proposal retry"
                );
                check_retry_time(a, &o.receipt, o.at)?;
            }
        }
    }
    if s.state == "completed" {
        check_final_artifact(s, root)?;
    }
    Ok(())
}

pub(crate) fn check_final_artifact(s: &State, root: &Path) -> Result<()> {
    if s.profile.agent(&s.spec.writer)?.transport != profile::GROK_WRITER {
        return Ok(());
    }
    let a = s
        .assignments
        .iter()
        .rev()
        .find(|a| selected(a))
        .context("missing Grok writer assignment")?;
    let e = a
        .observations
        .last()
        .filter(|o| o.receipt.state == "completed")
        .and_then(|o| o.receipt.grok_writer.as_ref())
        .context("missing completed Grok writer evidence")?;
    let base = baseline(s, a)?;
    let current = s
        .current_artifact
        .as_ref()
        .context("missing final Grok artifact")?;
    let final_snapshot = crate::snapshot::verify_registered(root, current, &s.objects)?;
    ensure!(
        final_snapshot.head == base.manifest.head,
        "Grok writer final HEAD differs from frozen base"
    );
    for path in &a.spec.editable_scope {
        let original = base
            .manifest
            .entries
            .iter()
            .find(|entry| entry.path == *path)
            .context("missing original file")?;
        let actual = final_snapshot
            .entries
            .iter()
            .find(|entry| entry.path == *path)
            .context("missing scoped file in final artifact")?;
        ensure!(
            actual.kind == "file"
                && actual.mode == original.mode
                && actual.object.as_ref()
                    == e.approved_files.get(path).or(original.object.as_ref()),
            "Grok writer final scoped file differs from approved bytes or mode"
        );
    }
    Ok(())
}
