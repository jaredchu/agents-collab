use anyhow::{Result, ensure};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};

pub const AGY_TRANSPORT: &str = "antigravity-cli";
pub const AGY_WRITER: &str = "antigravity-cli-writer";
// Historical records retain the original transport identity.
pub const RETIRED_CURSOR_TRANSPORT: &str = "cursor-cli";
pub const CURSOR_RETIREMENT: &str = "cursor-cli is retired. Explicitly configure an available reviewer such as grok-build-cli and update the profile's reviewer candidates and recipes. Historical records remain readable.";
pub const GROK_TRANSPORT: &str = "grok-build-cli";
pub const GROK_WRITER: &str = "grok-build-writer";
pub const FREEHAND_TRANSPORT: &str = "freehand-cli";
pub const REVIEW_ONLY_TRANSPORTS: [&str; 2] = [AGY_TRANSPORT, GROK_TRANSPORT];
/// Delegated writers that may appear in an ordered writer recipe.
pub const RECIPE_WRITER_TRANSPORTS: [&str; 3] = ["codex-native", "claude-cli", FREEHAND_TRANSPORT];
/// Effort names FreeHand accepts with `--effort`; `interface-default` omits it.
pub const FREEHAND_EFFORTS: [&str; 6] = ["none", "low", "medium", "high", "xhigh", "max"];

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Agent {
    pub model: String,
    pub transport: String,
    pub reasoning: String,
}
#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Routing {
    pub small_writer: String,
    pub substantial_writer: String,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub writer_recipes: BTreeMap<String, Vec<String>>,
}
#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Review {
    pub on_consequential_work: String,
    pub candidates: Vec<String>,
    pub prefer_different_model: bool,
    pub recipes: BTreeMap<String, Vec<String>>,
    pub max_followup_rounds: u64,
}
#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Bounds {
    pub enforcement: String,
    pub writer_minutes: u64,
    pub reviewer_minutes: u64,
    pub review_output_words: u64,
}
#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Profile {
    pub version: u64,
    pub name: String,
    pub agents: BTreeMap<String, Agent>,
    pub routing: Routing,
    pub review: Review,
    pub effort_check: String,
    pub access: String,
    pub bounds: Bounds,
    pub records_root: String,
}
pub fn name(s: &str) -> bool {
    !s.is_empty()
        && s.len() <= 40
        && s.as_bytes()[0].is_ascii_alphanumeric()
        && s.bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-')
}
pub fn effort_name(level: &str) -> bool {
    !level.is_empty()
        && level.len() <= 32
        && level.as_bytes()[0].is_ascii_lowercase()
        && level
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b"_-".contains(&b))
        && !["default", "current"].contains(&level)
}
fn members(p: &Profile, v: &[String], nonempty: bool) -> Result<()> {
    ensure!(!nonempty || !v.is_empty(), "review list must not be empty");
    let mut seen = BTreeSet::new();
    for n in v {
        ensure!(seen.insert(n), "duplicate reviewer");
        let a = p
            .agents
            .get(n)
            .ok_or_else(|| anyhow::anyhow!("unknown reviewer"))?;
        ensure!(a.transport != "host", "host cannot be reviewer");
        ensure!(
            !matches!(a.transport.as_str(), GROK_WRITER | AGY_WRITER),
            "writer transport cannot be reviewer"
        );
    }
    Ok(())
}
impl Profile {
    pub fn require_active_transports(&self) -> Result<()> {
        ensure!(
            self.agents
                .values()
                .all(|agent| agent.transport != RETIRED_CURSOR_TRANSPORT),
            "{CURSOR_RETIREMENT}"
        );
        Ok(())
    }

    pub fn validate(&self) -> Result<()> {
        ensure!(self.version == 1, "unsupported profile version");
        ensure!(
            !self.name.trim().is_empty()
                && self.name.chars().count() <= 100
                && !self
                    .name
                    .chars()
                    .any(|c| (c as u32) < 32 || c as u32 == 127),
            "invalid profile name"
        );
        ensure!(!self.agents.is_empty(), "agents cannot be empty");
        let mut hosts = 0;
        for (n, a) in &self.agents {
            ensure!(name(n) && n != "current-session", "invalid agent name");
            ensure!(
                !a.model.is_empty()
                    && a.model.len() <= 128
                    && a.model.as_bytes()[0].is_ascii_alphanumeric()
                    && a.model
                        .bytes()
                        .all(|b| b.is_ascii_alphanumeric() || b"._:/@+[]-".contains(&b)),
                "invalid model identifier"
            );
            ensure!(
                [
                    "host",
                    "codex-native",
                    "claude-cli",
                    AGY_TRANSPORT,
                    AGY_WRITER,
                    GROK_TRANSPORT,
                    GROK_WRITER,
                    FREEHAND_TRANSPORT
                ]
                .contains(&a.transport.as_str()),
                "invalid transport"
            );
            ensure!(
                (a.transport == "host") == (a.model == "current"),
                "host/current mismatch"
            );
            hosts += usize::from(a.transport == "host");
            ensure!(effort_name(&a.reasoning), "invalid reasoning");
            ensure!(
                a.transport != GROK_TRANSPORT || a.model != "auto",
                "grok-build-cli requires an exact model identifier, not auto"
            );
            ensure!(
                a.transport != GROK_WRITER || (a.model == "grok-4.7" && a.reasoning == "medium"),
                "grok-build-writer requires qualified model grok-4.7 and medium effort"
            );
            ensure!(
                a.transport != AGY_WRITER
                    || (a.model == "gemini-4-neon" && a.reasoning == "medium"),
                "antigravity-cli-writer requires Gemini 4 Neon and medium effort"
            );
            ensure!(
                a.transport != FREEHAND_TRANSPORT || a.model != "auto",
                "freehand-cli requires an exact model identifier, not auto"
            );
            ensure!(
                a.transport != FREEHAND_TRANSPORT
                    || ["inherit", "auto", "interface-default"].contains(&a.reasoning.as_str())
                    || FREEHAND_EFFORTS.contains(&a.reasoning.as_str()),
                "freehand-cli reasoning must be inherit, auto, interface-default, none, low, medium, high, xhigh or max"
            );
        }
        ensure!(hosts <= 1, "multiple hosts");
        for n in [&self.routing.small_writer, &self.routing.substantial_writer] {
            let writer = self
                .agent(n)
                .map_err(|_| anyhow::anyhow!("unknown routing agent"))?;
            ensure!(
                !REVIEW_ONLY_TRANSPORTS.contains(&writer.transport.as_str()),
                "{} is available only for reviewers",
                writer.transport
            );
        }
        for (label, writers) in &self.routing.writer_recipes {
            ensure!(
                name(label) && !writers.is_empty(),
                "invalid or empty writer recipe"
            );
            let mut seen = BTreeSet::new();
            for writer in writers {
                ensure!(seen.insert(writer), "duplicate writer in ordered recipe");
                let agent = self
                    .agents
                    .get(writer)
                    .ok_or_else(|| anyhow::anyhow!("unknown writer recipe agent"))?;
                ensure!(
                    RECIPE_WRITER_TRANSPORTS.contains(&agent.transport.as_str()),
                    "writer recipes require delegated writers"
                );
            }
        }
        ensure!(
            ["single", "none"].contains(&self.review.on_consequential_work.as_str()),
            "invalid review mode"
        );
        members(
            self,
            &self.review.candidates,
            self.review.on_consequential_work == "single",
        )?;
        for (n, v) in &self.review.recipes {
            ensure!(name(n), "invalid recipe name");
            members(self, v, true)?;
        }
        if self.review.on_consequential_work == "none" && self.review.candidates.is_empty() { /* allowed */
        }
        ensure!(
            ["supported-control", "runtime-attestation"].contains(&self.effort_check.as_str()),
            "invalid effort policy"
        );
        ensure!(
            ["existing-subscriptions", "existing-authorized-access"]
                .contains(&self.access.as_str()),
            "invalid access policy"
        );
        ensure!(
            ["required", "advisory"].contains(&self.bounds.enforcement.as_str())
                && self.bounds.writer_minutes > 0
                && self.bounds.reviewer_minutes > 0
                && self.bounds.review_output_words > 0,
            "invalid bounds"
        );
        let r = &self.records_root;
        ensure!(
            r.trim() == r && !r.chars().any(|c| c.is_control()),
            "invalid records root"
        );
        ensure!(
            r.starts_with('/') || r.starts_with("~/"),
            "records root must be absolute or ~/..."
        );
        let tail = if let Some(t) = r.strip_prefix("~/") {
            t
        } else {
            &r[1..]
        };
        ensure!(
            tail.split('/').any(|c| !c.is_empty())
                && !tail.split('/').any(|c| c == "." || c == ".."),
            "invalid records root components"
        );
        Ok(())
    }
    pub fn agent(&self, n: &str) -> Result<Agent> {
        if n == "current-session" {
            return Ok(Agent {
                model: "current".into(),
                transport: "host".into(),
                reasoning: "inherit".into(),
            });
        }
        self.agents
            .get(n)
            .cloned()
            .ok_or_else(|| anyhow::anyhow!("unknown agent"))
    }
}
