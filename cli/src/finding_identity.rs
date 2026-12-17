//! Finding identity v1: reviewer-local finding IDs, engine-derived qualified
//! keys and explicit references to earlier findings.
//!
//! A review under this contract declares review `schema_version` 2. Its
//! finding IDs are local to that review, and the engine derives each finding
//! key from the immutable assignment ID and the local ID as
//! `assignment-id/local-id`, each component percent-encoded. A reference to a
//! finding of an accepted earlier review of the same task goes in `prior_refs`
//! as a qualified key and creates no finding. A review with `schema_version` 1
//! keeps the legacy contract: no `prior_refs`, and finding IDs that are unique
//! across the task. Its original bytes are never rewritten; its findings get
//! the same derived key for lookup.
//!
//! Live import and retained replay share every rule here. A prompt prefix
//! is advice to a reviewer; only these checks decide identity.
use crate::{Disposition, Finding, ReviewSpec, State};
use anyhow::{Context, Result, bail, ensure};
use serde_json::{Value, json};
use std::collections::BTreeSet;

/// Version advertised as `finding_identity` by `backend capabilities`. The
/// skill renders and imports the contract only when both sides agree on it.
pub const CAPABILITY: u64 = 1;
/// Review `schema_version` that selects this contract.
pub const REVIEW_SCHEMA: u64 = 2;
/// Record format that fences a record holding an accepted review under this
/// contract from engines that would read its local IDs as task-wide ones.
/// This format keeps the replay of records before format 9.
pub const RECORD_FORMAT: u64 = 10;
/// The same fence for a record that already needed the format 9 writer fence;
/// it keeps the format 9 replay.
pub const WRITER_RECORD_FORMAT: u64 = 11;
/// Field that every review import result commits with `CAPABILITY`, in each
/// disposition. An engine without finding identity commits none, and refuses
/// a review that declares the contract for its schema alone.
pub const JUDGED_FIELD: &str = "finding_identity";
/// Shown wherever the legacy contract refuses a repeated finding ID.
pub const LEGACY_UPGRADE: &str = "this review uses the legacy contract (schema_version 1), whose \
    finding IDs must be unique across the task. Update the agents-collab skill to one that renders \
    finding identity 1 (schema_version 2): finding IDs are then local to each review and earlier \
    findings are cited in prior_refs. Existing records stay readable";

/// Whether a record format carries the finding identity fence.
pub fn fenced(format: u64) -> bool {
    format >= RECORD_FORMAT
}

/// Whether a record format replays with the format 9 (writer fence) rules.
pub fn writer_replay(format: u64) -> bool {
    matches!(format, 9 | WRITER_RECORD_FORMAT)
}

/// The fenced format that keeps the replay rules of `format`. `writer` says
/// that the record needs the format 9 writer fence, whichever was set first.
pub fn fence(format: u64, writer: bool) -> u64 {
    let identity = if writer || writer_replay(format) {
        WRITER_RECORD_FORMAT
    } else {
        RECORD_FORMAT
    };
    format.max(identity)
}

/// Percent-encode one key component. Only RFC 3986 unreserved characters stay
/// literal, so `/` and `%` never appear unencoded inside a component.
pub fn encode(component: &str) -> String {
    let mut out = String::with_capacity(component.len());
    for byte in component.bytes() {
        if byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'.' | b'_' | b'~') {
            out.push(char::from(byte));
        } else {
            out.push_str(&format!("%{byte:02X}"));
        }
    }
    out
}

/// Decode one component, accepting only the canonical encoding `encode`
/// produces, so one finding has exactly one key.
fn decode(component: &str) -> Option<String> {
    let bytes = component.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut index = 0;
    while index < bytes.len() {
        if bytes[index] == b'%' {
            let digits = component.get(index + 1..index + 3)?;
            out.push(u8::from_str_radix(digits, 16).ok()?);
            index += 3;
        } else {
            out.push(bytes[index]);
            index += 1;
        }
    }
    let decoded = String::from_utf8(out).ok()?;
    (!decoded.is_empty() && encode(&decoded) == component).then_some(decoded)
}

/// The qualified key of the finding `local` reported under `assignment`.
pub fn key(assignment: &str, local: &str) -> String {
    format!("{}/{}", encode(assignment), encode(local))
}

/// Split a canonical qualified key into its assignment and local ID.
pub fn parse(key: &str) -> Result<(String, String)> {
    const ERROR: &str =
        "finding key must be ASSIGNMENT/LOCAL-ID with each component percent-encoded";
    let (assignment, local) = key.split_once('/').context(ERROR)?;
    match (decode(assignment), decode(local)) {
        (Some(assignment), Some(local)) => Ok((assignment, local)),
        _ => bail!("{ERROR}: {key:?}"),
    }
}

/// Whether a lookup or ID is written as a qualified key rather than a bare ID.
pub fn qualified(lookup: &str) -> bool {
    lookup.contains('/')
}

/// Whether a retained original in its recorded shape declares this contract.
pub fn declared(original: &Value) -> bool {
    original["schema_version"] == json!(REVIEW_SCHEMA)
}

/// Whether a committed review import result records that an engine with this
/// finding identity version judged it.
pub fn judged(result: &Value) -> bool {
    result[JUDGED_FIELD] == json!(CAPABILITY)
}

/// Reads `prior_refs` when a review carries the field, which must then be an
/// array of strings. Only a missing field is absence. An engine without
/// finding identity refused the field itself, null included, as unknown, so a
/// legacy review with `"prior_refs": null` stays refused and its historical
/// rejection keeps replaying as one.
pub(crate) fn present_array<'de, D>(deserializer: D) -> Result<Option<Vec<String>>, D::Error>
where
    D: serde::Deserializer<'de>,
{
    serde::Deserialize::deserialize(deserializer).map(Some)
}

/// An engine with finding identity requires a review of either schema, and
/// each of its verification and finding entries, to be a JSON object with
/// named fields. Derived deserialization also reads a positional array as a
/// struct, which the engine would cache as an object that differs from the
/// retained original replay reads: a schema 2 original is compared whole,
/// and a schema 1 original in a record before format 9 is read by field
/// name, so a positional finding would record no ID. Live import and the
/// replay of every import that commits the identity agreement apply this
/// through `parse_review`. An earlier engine accepted such a schema 1 review,
/// and its replay reads the typed specification that engine cached.
pub(crate) fn check_objects(original: &Value) -> Result<()> {
    ensure!(
        named(original),
        "a review and each verification and finding entry must be a JSON object with named \
         fields, not a positional array"
    );
    Ok(())
}

/// Whether a review and each of its verification and finding entries are
/// JSON objects (`check_objects`).
pub(crate) fn named(original: &Value) -> bool {
    let entries = |field: &str| {
        original[field]
            .as_array()
            .is_none_or(|items| items.iter().all(Value::is_object))
    };
    original.is_object() && entries("verification") && entries("findings")
}

/// The identity structure that a review alone decides, for either contract.
/// The caller then limits every finding ID to a plain component and refuses
/// a local ID repeated within the review, as it always has.
pub(crate) fn check_structure(r: &ReviewSpec) -> Result<()> {
    if r.schema_version != REVIEW_SCHEMA {
        ensure!(r.schema_version == 1, "unsupported review schema");
        ensure!(
            r.prior_refs.is_none(),
            "prior_refs requires review schema_version 2 (finding identity 1)"
        );
        return Ok(());
    }
    let refs = r.prior_refs.as_ref().context(
        "unsupported review schema: schema_version 2 requires prior_refs (an empty array when \
         the review cites no earlier finding)",
    )?;
    let mut seen = BTreeSet::new();
    for reference in refs {
        let (assignment, _) = parse(reference)
            .map_err(|e| anyhow::anyhow!("invalid prior finding reference: {e}"))?;
        ensure!(
            assignment != r.assignment,
            "prior finding reference {reference} names this review's own assignment; report a \
             new finding under its local id in findings instead"
        );
        ensure!(
            seen.insert(reference),
            "duplicate prior finding reference {reference}"
        );
    }
    for finding in &r.findings {
        ensure!(
            !qualified(&finding.id),
            "finding id {:?} is a qualified key: a new finding uses an id local to this review, \
             and a finding of an earlier assignment is cited in prior_refs, never reported as new",
            finding.id
        );
    }
    Ok(())
}

/// The identity rule that reads the record at one revision. `local` reports
/// whether an accepted earlier review recorded a finding with that bare ID,
/// and `recorded` whether one recorded that qualified key. An incomplete or
/// rejected review records none. The legacy contract keeps task-wide IDs. This
/// contract requires every prior reference to name a recorded finding, which
/// an unknown key or a key from another task never does, and derives new keys
/// that no accepted review recorded.
pub(crate) fn check_recorded(
    r: &ReviewSpec,
    local: impl Fn(&str) -> bool,
    recorded: impl Fn(&str) -> bool,
) -> Result<()> {
    if r.schema_version != REVIEW_SCHEMA {
        ensure!(
            !r.findings.iter().any(|f| local(f.id.as_str())),
            "duplicate finding identity: {LEGACY_UPGRADE}"
        );
        return Ok(());
    }
    for reference in r.prior_refs.iter().flatten() {
        ensure!(
            recorded(reference),
            "unknown prior finding reference {reference}: prior_refs may name only findings of \
             accepted earlier reviews of this task"
        );
    }
    ensure!(
        !r.findings
            .iter()
            .any(|f| recorded(&key(&r.assignment, &f.id))),
        "duplicate finding identity"
    );
    Ok(())
}

/// The assignment whose accepted review recorded this finding.
fn assignment<'a>(s: &'a State, finding: &Finding) -> Option<&'a str> {
    s.reviews
        .iter()
        .find(|review| review.id == finding.review)
        .map(|review| review.spec.assignment.as_str())
}

/// The qualified key of one recorded finding.
pub(crate) fn recorded_key(s: &State, finding: &Finding) -> Option<String> {
    assignment(s, finding).map(|assignment| key(assignment, &finding.spec.id))
}

/// How a blocker names a finding: its qualified key in a fenced record, and
/// its bare ID, as before, in every earlier format.
pub(crate) fn label(s: &State, finding: &Finding) -> String {
    match recorded_key(s, finding) {
        Some(key) if fenced(s.schema_version) => key,
        _ => finding.spec.id.clone(),
    }
}

/// Every recorded finding with its qualified key, for `task show`.
pub(crate) fn listing(s: &State) -> Value {
    let rows = s.findings.iter().map(|finding| {
        json!({
            "key": recorded_key(s, finding),
            "assignment": assignment(s, finding),
            "id": finding.spec.id,
            "review": finding.review,
            "artifact": finding.artifact,
            "material": finding.spec.material,
            "decision": finding.disposition.as_ref().map(|d| d.decision.as_str()),
        })
    });
    Value::Array(rows.collect())
}

/// Index of the one finding a disposition names. A qualified key selects
/// exactly its finding. A bare ID is the legacy lookup and is accepted only
/// when one recorded finding has it; otherwise the error lists the qualified
/// keys to choose from.
pub(crate) fn resolve(s: &State, disposition: &Disposition) -> Result<usize> {
    let lookup = disposition.finding.as_str();
    let keys = || {
        let keys: Vec<_> = s
            .findings
            .iter()
            .filter_map(|finding| recorded_key(s, finding))
            .collect();
        keys.join(", ")
    };
    if qualified(lookup) {
        let (assignment, local) = parse(lookup)?;
        let canonical = key(&assignment, &local);
        return s
            .findings
            .iter()
            .position(|finding| recorded_key(s, finding).as_deref() == Some(canonical.as_str()))
            .with_context(|| format!("unknown finding {lookup}; recorded keys: {}", keys()));
    }
    let mut matches = s
        .findings
        .iter()
        .enumerate()
        .filter(|(_, finding)| finding.spec.id == lookup);
    let (index, _) = matches.next().context("unknown finding")?;
    if matches.next().is_some() {
        let same: Vec<_> = s
            .findings
            .iter()
            .filter(|finding| finding.spec.id == lookup)
            .filter_map(|finding| recorded_key(s, finding))
            .collect();
        bail!(
            "ambiguous finding {lookup}: {} recorded findings share this id; name one \
             qualified key: {}",
            same.len(),
            same.join(", ")
        );
    }
    Ok(index)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keys_are_canonical_percent_encoded_pairs() {
        // The same vectors as the skill helper test.
        for (assignment, local, expected) in [
            ("review-1", "F1", "review-1/F1"),
            ("a.b_c~d", "F-2", "a.b_c~d/F-2"),
            ("a/b", "50%", "a%2Fb/50%25"),
            ("r 1", "é", "r%201/%C3%A9"),
        ] {
            let derived = key(assignment, local);
            assert_eq!(derived, expected);
            assert_eq!(
                parse(&derived).unwrap(),
                (assignment.to_owned(), local.to_owned())
            );
        }
        // One finding has one key: aliases and malformed keys are refused.
        for alias in [
            "review-1",
            "review-1/",
            "/F1",
            "review-1/F1/x",
            "review%2d1/F1",
            "review-1/%46%31",
            "review-1/F%2",
            "review-1/F%ZZ",
            "review-1/F%+1",
            "review-1/%FF",
            "review 1/F1",
        ] {
            assert!(parse(alias).is_err(), "{alias}");
        }
    }

    #[test]
    fn fenced_formats_keep_their_replay_rules() {
        for (format, target, writer) in [
            (1, 10, false),
            (8, 10, false),
            (9, 11, true),
            (10, 10, false),
            (11, 11, true),
        ] {
            assert_eq!(fence(format, false), target);
            assert_eq!(writer_replay(target), writer);
            assert_eq!(writer_replay(format), writer);
            assert!(fenced(target));
            // A record that needs the writer fence gets it whichever came first.
            assert_eq!(fence(format, true), WRITER_RECORD_FORMAT);
        }
        assert!(!fenced(9));
    }

    fn review(schema: u64, assignment: &str, ids: &[&str], refs: Option<&[&str]>) -> ReviewSpec {
        let finding = |id: &&str| {
            json!({"id": id, "location": "file.txt", "scenario": "Synthetic",
                "evidence": "Synthetic", "uncertainty": "Synthetic", "material": false,
                "recommendation": "Synthetic"})
        };
        let mut value = json!({"schema_version": schema, "assignment": assignment,
            "artifact": "a1", "packet": "p1", "verdict": "pass",
            "verification": [{"category": "unknown", "description": "Synthetic", "object": "a1"}],
            "limits": "Synthetic", "findings": ids.iter().map(finding).collect::<Vec<_>>(),
            "fresh_session": "Synthetic", "automatic_context": "Synthetic",
            "tool_boundary": "Synthetic"});
        if let Some(refs) = refs {
            value["prior_refs"] = json!(refs);
        }
        serde_json::from_value(value).unwrap()
    }

    fn refused(outcome: Result<()>, needle: &str) {
        let error = outcome.unwrap_err().to_string();
        assert!(error.contains(needle), "{error}");
    }

    #[test]
    fn each_contract_keeps_its_own_structure() {
        check_structure(&review(1, "B", &["B-F1"], None)).unwrap();
        check_structure(&review(2, "B", &["F1"], Some(&[]))).unwrap();
        check_structure(&review(2, "B", &["F1"], Some(&["A/F1"]))).unwrap();
        refused(
            check_structure(&review(1, "B", &[], Some(&[]))),
            "prior_refs requires review schema_version 2",
        );
        refused(
            check_structure(&review(2, "B", &[], None)),
            "schema_version 2 requires prior_refs",
        );
        refused(
            check_structure(&review(3, "B", &[], Some(&[]))),
            "unsupported review schema",
        );
        // An explicit null is a present field, not absence, so neither
        // contract reads it: a legacy review stays refused for the field.
        for schema in [1, 2] {
            let mut value = serde_json::to_value(review(schema, "B", &[], Some(&[]))).unwrap();
            value["prior_refs"] = Value::Null;
            assert!(serde_json::from_value::<ReviewSpec>(value).is_err());
        }
        refused(
            check_structure(&review(2, "B", &[], Some(&["F1"]))),
            "invalid prior finding reference",
        );
        refused(
            check_structure(&review(2, "B", &[], Some(&["A/F1", "A/F1"]))),
            "duplicate prior finding reference",
        );
        refused(
            check_structure(&review(2, "B", &[], Some(&["B/F1"]))),
            "names this review's own assignment",
        );
        // A reference presented as a new finding under an earlier assignment.
        refused(
            check_structure(&review(2, "B", &["A/F1"], Some(&[]))),
            "never reported as new",
        );
    }

    #[test]
    fn recorded_rules_separate_references_from_new_findings() {
        let recorded = |known: &'static [&'static str]| move |key: &str| known.contains(&key);
        let local = |known: &'static [&'static str]| move |id: &str| known.contains(&id);
        // Legacy: a bare ID that any accepted review recorded is refused.
        refused(
            check_recorded(
                &review(1, "B", &["F1"], None),
                local(&["F1"]),
                recorded(&["A/F1"]),
            ),
            "duplicate finding identity",
        );
        check_recorded(
            &review(1, "B", &["B-F1"], None),
            local(&["F1"]),
            recorded(&["A/F1"]),
        )
        .unwrap();
        // Identity: the same local ID under another assignment is a new key.
        let both = review(2, "B", &["F1"], Some(&["A/F1"]));
        check_recorded(&both, local(&["F1"]), recorded(&["A/F1"])).unwrap();
        refused(
            check_recorded(&both, local(&[]), recorded(&[])),
            "unknown prior finding reference A/F1",
        );
        refused(
            check_recorded(&both, local(&["F1"]), recorded(&["A/F1", "B/F1"])),
            "duplicate finding identity",
        );
    }
}
