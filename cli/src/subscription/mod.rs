//! Shared wire types and report construction for the subscription status command.
pub mod antigravity;
pub mod claude;
pub mod codex;
pub mod cursor;
pub mod runner;

use runner::CommandOutput;
use serde::{Deserialize, Serialize};
use std::fmt::{self, Write};
use std::thread;

const MAX_CATALOG_IDS: usize = 128;

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Provider {
    Codex,
    Claude,
    Cursor,
    Antigravity,
}

impl Provider {
    pub const ALL: [Self; 4] = [Self::Codex, Self::Claude, Self::Cursor, Self::Antigravity];

    fn name(self) -> &'static str {
        match self {
            Self::Codex => "Codex",
            Self::Claude => "Claude CLI",
            Self::Cursor => "Cursor CLI",
            Self::Antigravity => "Antigravity",
        }
    }

    fn primary_surfaces(self) -> &'static [Surface] {
        match self {
            Self::Codex => &[Surface::CodexAccount, Surface::CodexRateLimits],
            Self::Claude => &[Surface::ClaudeAuthStatus],
            Self::Cursor => &[
                Surface::CursorStatus,
                Surface::CursorAbout,
                Surface::CursorModels,
            ],
            Self::Antigravity => &[Surface::AgyUsage],
        }
    }

    fn has_catalog(self) -> bool {
        self == Self::Cursor
    }

    fn has_quota(self) -> bool {
        matches!(self, Self::Codex | Self::Antigravity)
    }
}

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
pub enum Surface {
    #[serde(rename = "local.executable_lookup")]
    ExecutableLookup,
    #[serde(rename = "codex.version")]
    CodexVersion,
    #[serde(rename = "codex.account")]
    CodexAccount,
    #[serde(rename = "codex.rate_limits")]
    CodexRateLimits,
    #[serde(rename = "codex.login_status")]
    CodexLoginStatus,
    #[serde(rename = "claude.version")]
    ClaudeVersion,
    #[serde(rename = "claude.auth_status")]
    ClaudeAuthStatus,
    #[serde(rename = "cursor.version")]
    CursorVersion,
    #[serde(rename = "cursor.status")]
    CursorStatus,
    #[serde(rename = "cursor.about")]
    CursorAbout,
    #[serde(rename = "cursor.models")]
    CursorModels,
    #[serde(rename = "agy.version")]
    AgyVersion,
    #[serde(rename = "agy.usage")]
    AgyUsage,
}

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Reason {
    NotReported,
    InvalidReset,
    NotApplicable,
    NoUnattendedSurface,
    PrerequisiteFailed,
    FallbackNotNeeded,
    ExecutableMissing,
    SpawnFailed,
    Timeout,
    OutputLimit,
    ExitNonzero,
    ProtocolError,
    InvalidResponse,
}

#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
#[serde(tag = "state", rename_all = "snake_case")]
pub enum Evidence<T> {
    Observed {
        value: T,
        source: Surface,
    },
    Unknown {
        reason: Reason,
        #[serde(skip_serializing_if = "Option::is_none")]
        source: Option<Surface>,
    },
    Unsupported {
        reason: Reason,
    },
    Unavailable {
        reason: Reason,
        source: Surface,
    },
}

impl<T> Evidence<T> {
    pub fn observed(value: T, source: Surface) -> Self {
        Self::Observed { value, source }
    }

    pub fn not_reported(source: Surface) -> Self {
        Self::Unknown {
            reason: Reason::NotReported,
            source: Some(source),
        }
    }

    pub fn not_applicable(source: Surface) -> Self {
        Self::Unknown {
            reason: Reason::NotApplicable,
            source: Some(source),
        }
    }

    pub fn unsupported() -> Self {
        Self::Unsupported {
            reason: Reason::NoUnattendedSurface,
        }
    }

    pub fn unavailable(reason: Reason, source: Surface) -> Self {
        Self::Unavailable { reason, source }
    }
}

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum AuthenticationStatus {
    SignedIn,
    SignedOut,
    NotRequired,
}

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum AuthenticationMode {
    Chatgpt,
    ClaudeAccount,
    CursorAccount,
    ApiKey,
    OauthToken,
    Cloud,
}

#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
pub struct Authentication {
    pub status: AuthenticationStatus,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub mode: Option<AuthenticationMode>,
}

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum PercentageBasis {
    Used,
    Remaining,
}

#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
pub struct Percentage {
    basis: PercentageBasis,
    value: f64,
}

impl Percentage {
    pub fn new(basis: PercentageBasis, value: f64) -> Option<Self> {
        (0.0..=100.0)
            .contains(&value)
            .then_some(Self { basis, value })
    }
}

#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
pub struct QuotaRow {
    /// Adapter-normalized quota group or provider limit ID.
    pub scope: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub window: Option<String>,
    pub percentage: Percentage,
    /// An adapter-validated RFC 3339 UTC timestamp.
    pub reset_at: Evidence<String>,
    pub exhausted: Evidence<bool>,
}

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum ProbeOutcome {
    Success,
    Partial,
    Failed,
    Skipped,
}

#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
pub struct Probe {
    pub surface: Surface,
    pub outcome: ProbeOutcome,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub reason: Option<Reason>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub exit_code: Option<i32>,
}

fn status_probe(surface: Surface, outcome: ProbeOutcome, reason: Option<Reason>) -> Probe {
    Probe {
        surface,
        outcome,
        reason,
        exit_code: None,
    }
}

fn command_probe<T>(
    surface: Surface,
    output: Result<CommandOutput, Reason>,
    parse: impl FnOnce(&CommandOutput) -> Result<T, Reason>,
) -> (Result<T, Reason>, Probe) {
    let exit_code = output
        .as_ref()
        .ok()
        .map(|output| output.exit_code)
        .filter(|&code| code != 0);
    let result = output.and_then(|output| parse(&output));
    let mut probe = match result {
        Ok(_) => status_probe(surface, ProbeOutcome::Success, None),
        Err(reason) => status_probe(surface, ProbeOutcome::Failed, Some(reason)),
    };
    // A documented nonzero exit can carry usable evidence (such as sign-out).
    probe.exit_code = exit_code;
    (result, probe)
}

fn version_probe(
    surface: Surface,
    output: Result<CommandOutput, Reason>,
    token: impl FnOnce(&str) -> Option<&str>,
) -> (Evidence<String>, Probe) {
    let (result, probe) = command_probe(surface, output, |output| {
        if output.exit_code != 0 {
            return Err(Reason::ExitNonzero);
        }
        std::str::from_utf8(&output.stdout)
            .ok()
            .and_then(|text| token(text.trim()))
            .filter(|value| valid_version_token(surface, value))
            .map(str::to_owned)
            .ok_or(Reason::InvalidResponse)
    });
    let evidence = match result {
        Ok(version) => Evidence::observed(version, surface),
        Err(reason) => Evidence::unavailable(reason, surface),
    };
    (evidence, probe)
}

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Coverage {
    Complete,
    Partial,
    Unavailable,
}

#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
pub struct ProviderFields {
    pub executable: Evidence<bool>,
    /// Version token validated by the provider adapter.
    pub version: Evidence<String>,
    pub authentication: Evidence<Authentication>,
    /// Recognized tier label selected by the adapter.
    pub plan: Evidence<String>,
    /// Only adapter-validated IDs belong here.
    pub catalog: Evidence<Vec<String>>,
    pub quota: Evidence<Vec<QuotaRow>>,
}

#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
pub struct ProviderReport {
    provider: Provider,
    outcome: Coverage,
    probes: Vec<Probe>,
    #[serde(flatten)]
    fields: ProviderFields,
}

impl ProviderReport {
    pub fn new(provider: Provider, mut probes: Vec<Probe>, mut fields: ProviderFields) -> Self {
        if let Evidence::Observed { value, source } = &fields.version
            && !valid_version_token(*source, value)
        {
            let source = *source;
            fields.version = Evidence::unavailable(Reason::InvalidResponse, source);
            if let Some(probe) = probes.iter_mut().find(|probe| probe.surface == source) {
                probe.outcome = ProbeOutcome::Failed;
                probe.reason = Some(Reason::InvalidResponse);
            }
        }
        if let Evidence::Observed { value, .. } = &mut fields.catalog {
            value.sort_unstable();
            value.dedup();
            value.truncate(MAX_CATALOG_IDS);
        }
        let outcome = provider_coverage(provider, &probes);
        Self {
            provider,
            outcome,
            probes,
            fields,
        }
    }

    pub fn missing(provider: Provider) -> Self {
        let source = Surface::ExecutableLookup;
        let reason = Reason::ExecutableMissing;
        let fields = ProviderFields {
            executable: Evidence::observed(false, source),
            version: Evidence::unavailable(reason, source),
            authentication: Evidence::unavailable(reason, source),
            plan: Evidence::unavailable(reason, source),
            catalog: if provider.has_catalog() {
                Evidence::unavailable(reason, source)
            } else {
                Evidence::unsupported()
            },
            quota: if provider.has_quota() {
                Evidence::unavailable(reason, source)
            } else {
                Evidence::unsupported()
            },
        };
        Self::new(
            provider,
            vec![Probe {
                surface: source,
                outcome: ProbeOutcome::Failed,
                reason: Some(reason),
                exit_code: None,
            }],
            fields,
        )
    }
}

fn valid_version_token(surface: Surface, value: &str) -> bool {
    if value.len() > 128 {
        return false;
    }
    let (base, suffix) = value
        .split_once('-')
        .map_or((value, None), |(base, suffix)| (base, Some(suffix)));
    let mut parts = base.split('.');
    let (Some(major), Some(minor), Some(patch), None) =
        (parts.next(), parts.next(), parts.next(), parts.next())
    else {
        return false;
    };
    if ![major, minor, patch].into_iter().all(version_number) {
        return false;
    }
    match (surface, suffix) {
        (Surface::CodexVersion | Surface::ClaudeVersion | Surface::AgyVersion, None) => true,
        (Surface::CodexVersion, Some(suffix)) => {
            let mut parts = suffix.split('.');
            matches!(parts.next(), Some("alpha" | "beta" | "rc")) && parts.all(version_number)
        }
        (Surface::CursorVersion, Some(hash)) => {
            major.len() == 4
                && minor.len() == 2
                && patch.len() == 2
                && minor
                    .parse::<u8>()
                    .is_ok_and(|month| (1..=12).contains(&month))
                && patch.parse::<u8>().is_ok_and(|day| (1..=31).contains(&day))
                && hash.len() == 7
                && hash.bytes().all(|byte| byte.is_ascii_hexdigit())
        }
        _ => false,
    }
}

fn version_number(value: &str) -> bool {
    (1..=6).contains(&value.len()) && value.bytes().all(|byte| byte.is_ascii_digit())
}

fn provider_coverage(provider: Provider, probes: &[Probe]) -> Coverage {
    let primaries = provider.primary_surfaces();
    let usable = probes.iter().any(|probe| {
        let status = primaries.contains(&probe.surface)
            || (provider == Provider::Codex && probe.surface == Surface::CodexLoginStatus);
        status && matches!(probe.outcome, ProbeOutcome::Success | ProbeOutcome::Partial)
    });
    if !usable {
        return Coverage::Unavailable;
    }
    let complete = primaries.iter().all(|surface| {
        probes.iter().any(|probe| {
            probe.surface == *surface
                && (probe.outcome == ProbeOutcome::Success
                    || (probe.outcome == ProbeOutcome::Skipped
                        && probe.reason == Some(Reason::NotApplicable)))
        })
    });
    if complete {
        Coverage::Complete
    } else {
        Coverage::Partial
    }
}

#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
pub struct Report {
    coverage: Coverage,
    providers: [ProviderReport; 4],
}

/// A report-production error is safe to expose without leaking process data.
#[derive(Debug)]
pub struct ReportError;

impl fmt::Display for ReportError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("could not produce subscription status report")
    }
}

impl std::error::Error for ReportError {}

impl Report {
    /// Run each provider independently. Join workers in their display order.
    /// OS-level executable lookup and spawning are synchronous.
    pub fn collect(probe: impl Fn(Provider) -> ProviderReport + Sync) -> Result<Self, ReportError> {
        thread::scope(|scope| {
            let mut workers = Vec::with_capacity(Provider::ALL.len());
            for provider in Provider::ALL {
                let probe = &probe;
                workers.push(thread::Builder::new().spawn_scoped(scope, move || probe(provider)));
            }
            // Join all workers even if a sibling fails, so scope won't rethrow a worker panic.
            let mut reports = Vec::with_capacity(Provider::ALL.len());
            for worker in workers {
                reports.push(
                    worker
                        .map_err(|_| ReportError)
                        .and_then(|w| w.join().map_err(|_| ReportError)),
                );
            }
            let reports = reports.into_iter().collect::<Result<Vec<_>, _>>()?;
            let reports = reports.try_into().map_err(|_| ReportError)?;
            Self::from_providers(reports)
        })
    }

    pub fn from_providers(providers: [ProviderReport; 4]) -> Result<Self, ReportError> {
        if providers.iter().map(|p| p.provider).ne(Provider::ALL) {
            return Err(ReportError);
        }
        let coverage = if providers.iter().all(|p| p.outcome == Coverage::Complete) {
            Coverage::Complete
        } else if providers.iter().all(|p| p.outcome == Coverage::Unavailable) {
            Coverage::Unavailable
        } else {
            Coverage::Partial
        };
        Ok(Self {
            coverage,
            providers,
        })
    }

    pub fn json(&self) -> serde_json::Value {
        serde_json::json!({"schema_version":1,"ok":true,"data":self})
    }

    pub fn json_error(error: ReportError) -> serde_json::Value {
        serde_json::json!({"schema_version":1,"ok":false,"error":{
            "kind":"subscription_report_failed","message":error.to_string()
        }})
    }

    pub fn human(&self) -> String {
        let mut out = format!("Subscription status ({})\n", label(self.coverage));
        for provider in &self.providers {
            let f = &provider.fields;
            writeln!(
                out,
                "\n{} ({})",
                provider.provider.name(),
                label(provider.outcome)
            )
            .unwrap();
            writeln!(
                out,
                "  CLI installed   {}",
                display_evidence(&f.executable, |v| if *v {
                    "yes".into()
                } else {
                    "no".into()
                })
            )
            .unwrap();
            writeln!(
                out,
                "  Version         {}",
                display_evidence(&f.version, String::clone)
            )
            .unwrap();
            writeln!(
                out,
                "  Authentication  {}",
                display_evidence(&f.authentication, |v| {
                    let status = label(v.status).replace('_', " ");
                    match v.mode {
                        Some(mode) => format!("{status}, {}", label(mode)),
                        None => status,
                    }
                })
            )
            .unwrap();
            writeln!(
                out,
                "  Plan            {}",
                display_evidence(&f.plan, String::clone)
            )
            .unwrap();
            writeln!(
                out,
                "  Catalog         {}",
                display_evidence(&f.catalog, |ids| list_summary(ids.len(), "model"))
            )
            .unwrap();
            if let Evidence::Observed { value, .. } = &f.catalog {
                for id in value {
                    writeln!(out, "    {id}").unwrap();
                }
            }
            writeln!(
                out,
                "  Quota           {}",
                display_evidence(&f.quota, |rows| list_summary(rows.len(), "row"))
            )
            .unwrap();
            if let Evidence::Observed { value, .. } = &f.quota {
                for row in value {
                    let window = row
                        .window
                        .as_deref()
                        .map_or(String::new(), |w| format!(" ({w})"));
                    let reset = display_evidence(&row.reset_at, String::clone);
                    let exhausted = display_evidence(&row.exhausted, ToString::to_string);
                    writeln!(
                        out,
                        "    {}{window}: {}% {}, reset {reset}, exhausted {exhausted}",
                        row.scope,
                        row.percentage.value,
                        label(row.percentage.basis)
                    )
                    .unwrap();
                }
            }
            for probe in &provider.probes {
                write!(
                    out,
                    "  Check {}: {}",
                    label(probe.surface),
                    label(probe.outcome)
                )
                .unwrap();
                if let Some(reason) = probe.reason {
                    write!(out, " ({})", label(reason)).unwrap();
                }
                if let Some(code) = probe.exit_code {
                    write!(out, " [exit {code}]").unwrap();
                }
                out.push('\n');
            }
        }
        out
    }
}

fn label(value: impl Serialize) -> String {
    match serde_json::to_value(value).expect("wire label must serialize") {
        serde_json::Value::String(label) => label,
        _ => unreachable!("wire label must be a string enum"),
    }
}

fn display_evidence<T>(value: &Evidence<T>, format: impl FnOnce(&T) -> String) -> String {
    match value {
        Evidence::Observed { value, source } => format!("{} [{}]", format(value), label(source)),
        Evidence::Unknown {
            reason,
            source: Some(source),
        } => format!("unknown ({}) [{}]", label(reason), label(source)),
        Evidence::Unknown {
            reason,
            source: None,
        } => format!("unknown ({})", label(reason)),
        Evidence::Unsupported { reason } => format!("unsupported ({})", label(reason)),
        Evidence::Unavailable { reason, source } => {
            format!("unavailable ({}) [{}]", label(reason), label(source))
        }
    }
}

fn list_summary(count: usize, item: &str) -> String {
    let plural = if count == 1 { "" } else { "s" };
    format!("{count} {item}{plural}")
}
