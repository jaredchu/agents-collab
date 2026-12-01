//! Read-only Codex account and rate-limit adapter.

use super::{
    Authentication, AuthenticationMode, AuthenticationStatus, Evidence, Percentage,
    PercentageBasis, Probe, ProbeOutcome, Provider, ProviderFields, ProviderReport, QuotaRow,
    Reason, Surface, command_probe,
    runner::{CommandOutput, ProbeRunner, RpcSession},
    status_probe, version_probe,
};
use serde_json::{Value, json};
use std::{collections::BTreeMap, path::Path};

const ACCOUNT: Surface = Surface::CodexAccount;
const QUOTA: Surface = Surface::CodexRateLimits;
const LOGIN: Surface = Surface::CodexLoginStatus;
const VERSION: Surface = Surface::CodexVersion;

/// Query only the local CLI's version, account, and subscription quota.
pub fn probe(runner: &mut dyn ProbeRunner) -> ProviderReport {
    let Some(executable) = runner.find_executable("codex") else {
        return ProviderReport::missing(Provider::Codex);
    };
    let (version, version_probe) = version_probe(
        VERSION,
        runner.one_shot(&executable, &["--version"]),
        |text| text.strip_prefix("codex-cli "),
    );
    let (authentication, plan, quota, status) = match rpc_status(runner, &executable) {
        Ok((account, quota, quota_probe)) => (
            Evidence::observed(account.authentication, ACCOUNT),
            account.plan,
            quota,
            [
                status_probe(ACCOUNT, ProbeOutcome::Success, None),
                quota_probe,
                skipped(LOGIN, Reason::FallbackNotNeeded),
            ],
        ),
        Err(reason) => {
            let (fallback, login_probe) = command_probe(
                LOGIN,
                runner.one_shot(&executable, &["login", "status"]),
                parse_login_status,
            );
            // If the fallback fails, the account probe is the primary source
            // for unavailable authentication. Both probe failures remain visible.
            let authentication = match fallback {
                Ok(authentication) => Evidence::observed(authentication, LOGIN),
                Err(_) => Evidence::unavailable(reason, ACCOUNT),
            };
            (
                authentication,
                Evidence::unavailable(reason, ACCOUNT),
                Evidence::unavailable(Reason::PrerequisiteFailed, QUOTA),
                [
                    status_probe(ACCOUNT, ProbeOutcome::Failed, Some(reason)),
                    skipped(QUOTA, Reason::PrerequisiteFailed),
                    login_probe,
                ],
            )
        }
    };
    let mut probes = vec![version_probe];
    probes.extend(status);
    ProviderReport::new(
        Provider::Codex,
        probes,
        ProviderFields {
            executable: Evidence::observed(true, Surface::ExecutableLookup),
            version,
            authentication,
            plan,
            catalog: Evidence::unsupported(),
            quota,
        },
    )
}

fn skipped(surface: Surface, reason: Reason) -> Probe {
    status_probe(surface, ProbeOutcome::Skipped, Some(reason))
}

fn parse_login_status(output: &CommandOutput) -> Result<Authentication, Reason> {
    let mut observed = None;
    for bytes in [&output.stdout, &output.stderr] {
        for line in bytes.split(|&b| b == b'\n') {
            let Ok(line) = std::str::from_utf8(line) else {
                continue;
            };
            let (status, mode) = match (output.exit_code, line.trim()) {
                (0 | 1, "Not logged in") => (AuthenticationStatus::SignedOut, None),
                (0, "Logged in using ChatGPT") => (
                    AuthenticationStatus::SignedIn,
                    Some(AuthenticationMode::Chatgpt),
                ),
                (0, "Logged in using an API key") => (
                    AuthenticationStatus::SignedIn,
                    Some(AuthenticationMode::ApiKey),
                ),
                (
                    0,
                    "Logged in using Amazon Bedrock API key"
                    | "Logged in using Amazon Bedrock AWS access keys",
                ) => (
                    AuthenticationStatus::SignedIn,
                    Some(AuthenticationMode::Cloud),
                ),
                (0, "Logged in using access token" | "Logged in using personal access token") => {
                    (AuthenticationStatus::SignedIn, None)
                }
                _ => continue,
            };
            let authentication = Authentication { status, mode };
            if observed
                .as_ref()
                .is_some_and(|prior| prior != &authentication)
            {
                return Err(Reason::InvalidResponse);
            }
            observed = Some(authentication);
        }
    }
    observed.ok_or(if output.exit_code == 0 {
        Reason::InvalidResponse
    } else {
        Reason::ExitNonzero
    })
}

struct Account {
    authentication: Authentication,
    plan: Evidence<String>,
}

fn parse_account(value: &Value) -> Result<Account, Reason> {
    let requires_auth = value["requiresOpenaiAuth"]
        .as_bool()
        .ok_or(Reason::InvalidResponse)?;
    let account = value.get("account").ok_or(Reason::InvalidResponse)?;
    let (status, mode) = if account.is_null() {
        let state = if requires_auth {
            AuthenticationStatus::SignedOut
        } else {
            AuthenticationStatus::NotRequired
        };
        (state, None)
    } else {
        match account["type"].as_str() {
            Some("chatgpt") => (
                AuthenticationStatus::SignedIn,
                Some(AuthenticationMode::Chatgpt),
            ),
            Some("apiKey") => (
                AuthenticationStatus::SignedIn,
                Some(AuthenticationMode::ApiKey),
            ),
            Some("amazonBedrock" | "gcp") => (
                AuthenticationStatus::NotRequired,
                Some(AuthenticationMode::Cloud),
            ),
            _ => return Err(Reason::InvalidResponse),
        }
    };
    let plan = if mode == Some(AuthenticationMode::Chatgpt) {
        match account["planType"]
            .as_str()
            .filter(|name| recognized_plan(name))
        {
            Some(name) => Evidence::observed(name.to_owned(), ACCOUNT),
            None => Evidence::not_reported(ACCOUNT),
        }
    } else {
        Evidence::not_reported(ACCOUNT)
    };
    Ok(Account {
        authentication: Authentication { status, mode },
        plan,
    })
}

fn recognized_plan(name: &str) -> bool {
    matches!(
        name,
        "free"
            | "go"
            | "plus"
            | "pro"
            | "prolite"
            | "promax"
            | "team"
            | "self_serve_business_prolite"
            | "self_serve_business_usage_based"
            | "business"
            | "ent26"
            | "enterprise_cbp_automation"
            | "enterprise_cbp_usage_based"
            | "enterprise"
            | "edu"
            | "edu_plus"
            | "edu_pro"
            | "sci"
            | "sci_plus"
    )
}

type QuotaEvidence = (Evidence<Vec<QuotaRow>>, Probe);

fn rpc_status(
    runner: &mut dyn ProbeRunner,
    executable: &Path,
) -> Result<(Account, Evidence<Vec<QuotaRow>>, Probe), Reason> {
    let mut session = runner.rpc(executable, &["app-server", "--listen", "stdio://"])?;
    let account = read_account(session.as_mut())?;
    let (quota, quota_probe) = if account.authentication.mode == Some(AuthenticationMode::Chatgpt) {
        match session.request("account/rateLimits/read", None) {
            Ok(value) => quota_evidence(&value),
            Err(reason) => failed_quota(reason),
        }
    } else {
        (
            Evidence::not_applicable(QUOTA),
            skipped(QUOTA, Reason::NotApplicable),
        )
    };
    // A transport error during shutdown does not invalidate earlier replies.
    let _ = session.finish();
    Ok((account, quota, quota_probe))
}

fn read_account(session: &mut dyn RpcSession) -> Result<Account, Reason> {
    let initialized = session.request(
        "initialize",
        Some(json!({"clientInfo": {"name":"agents_collab_status","version":env!("CARGO_PKG_VERSION")}})),
    )?;
    if !initialized.is_object() {
        return Err(Reason::InvalidResponse);
    }
    session.notify("initialized", None)?;
    parse_account(&session.request("account/read", Some(json!({"refreshToken":false})))?)
}

fn failed_quota(reason: Reason) -> QuotaEvidence {
    (
        Evidence::unavailable(reason, QUOTA),
        status_probe(QUOTA, ProbeOutcome::Failed, Some(reason)),
    )
}

#[derive(Default)]
struct BucketViews<'a> {
    legacy: Option<&'a Value>,
    indexed: Option<&'a Value>,
}

fn quota_evidence(value: &Value) -> QuotaEvidence {
    if !value.is_object() {
        return failed_quota(Reason::InvalidResponse);
    }
    let mut buckets: BTreeMap<&str, BucketViews<'_>> = BTreeMap::new();
    let mut invalid = false;
    let explicit_empty = match value.get("rateLimitsByLimitId") {
        Some(Value::Object(index)) => {
            for (scope, bucket) in index {
                if !scope.is_empty() {
                    buckets.entry(scope).or_default().indexed = Some(bucket);
                } else {
                    invalid = true;
                }
            }
            index.is_empty()
        }
        Some(Value::Null) | None => false,
        Some(_) => {
            invalid = true;
            false
        }
    };
    if let Some(legacy) = value.get("rateLimits").filter(|v| !v.is_null()) {
        let scope = match legacy.get("limitId") {
            Some(Value::Null) | None => Some("codex"),
            Some(id) => id.as_str().filter(|id| !id.is_empty()),
        };
        match scope {
            Some(scope) if legacy.is_object() => {
                buckets.entry(scope).or_default().legacy = Some(legacy);
            }
            _ => invalid = true,
        }
    }
    let mut rows = Vec::new();
    let mut unknown_scope = 0;
    for (wire_scope, views) in buckets {
        let public_scope = match wire_scope {
            "codex" | "codex_other" => wire_scope.to_owned(),
            _ => {
                unknown_scope += 1;
                format!("other_{unknown_scope}")
            }
        };
        let [legacy, indexed] = [views.legacy, views.indexed].map(|view| {
            view.filter(|bucket| {
                let valid = bucket.is_object()
                    && bucket
                        .get("limitId")
                        .is_none_or(|id| id.is_null() || id.as_str() == Some(wire_scope));
                invalid |= !valid;
                valid
            })
        });
        for window in ["primary", "secondary"] {
            let mut selected = None;
            // Validate each view independently. Prefer a valid indexed window.
            for view in [legacy, indexed].into_iter().flatten() {
                if let Some(window_data) = view.get(window).filter(|value| !value.is_null()) {
                    match quota_row(&public_scope, window, window_data) {
                        Some(row) => selected = Some(row),
                        None => invalid = true,
                    }
                }
            }
            rows.extend(selected);
        }
    }
    if invalid && rows.is_empty() {
        return failed_quota(Reason::InvalidResponse);
    }
    let evidence = if explicit_empty || !rows.is_empty() {
        Evidence::observed(rows, QUOTA)
    } else {
        Evidence::not_reported(QUOTA)
    };
    let outcome = if invalid {
        status_probe(QUOTA, ProbeOutcome::Partial, Some(Reason::InvalidResponse))
    } else {
        status_probe(QUOTA, ProbeOutcome::Success, None)
    };
    (evidence, outcome)
}

fn quota_row(scope: &str, window: &str, value: &Value) -> Option<QuotaRow> {
    let percentage = Percentage::new(PercentageBasis::Used, value["usedPercent"].as_f64()?)?;
    let reset_at = match value.get("resetsAt") {
        Some(Value::Null) | None => Evidence::not_reported(QUOTA),
        Some(value) => match value.as_i64().and_then(utc_timestamp) {
            Some(reset) => Evidence::observed(reset, QUOTA),
            None => Evidence::Unknown {
                reason: Reason::InvalidReset,
                source: Some(QUOTA),
            },
        },
    };
    Some(QuotaRow {
        scope: scope.to_owned(),
        window: Some(window.to_owned()),
        percentage,
        reset_at,
        // Codex's reached-limit signal applies to a bucket. It does not
        // identify the exhausted window, and percentages can be rounded.
        exhausted: Evidence::not_reported(QUOTA),
        observed_at_unix: None,
    })
}

pub(super) fn utc_timestamp(seconds: i64) -> Option<String> {
    // Exclude the epoch sentinel and years outside RFC 3339's four digits.
    if !(1..=253_402_300_799).contains(&seconds) {
        return None;
    }
    let mut fields = std::mem::MaybeUninit::<libc::tm>::uninit();
    // gmtime_r writes to this caller-owned buffer on success.
    let result = unsafe { libc::gmtime_r(&seconds, fields.as_mut_ptr()) };
    if result.is_null() {
        return None;
    }
    let fields = unsafe { fields.assume_init() };
    Some(format!(
        "{:04}-{:02}-{:02}T{:02}:{:02}:{:02}Z",
        fields.tm_year + 1900,
        fields.tm_mon + 1,
        fields.tm_mday,
        fields.tm_hour,
        fields.tm_min,
        fields.tm_sec,
    ))
}

#[cfg(test)]
mod tests;
