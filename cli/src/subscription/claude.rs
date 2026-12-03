//! Read-only Claude CLI subscription and authentication adapter.

use super::{
    Authentication, AuthenticationMode, AuthenticationStatus, Evidence, ProbeOutcome, Provider,
    ProviderFields, ProviderReport, Reason, Surface, command_probe,
    runner::{CommandOutput, ProbeRunner},
    snapshot_file::SnapshotFile,
    status_probe, statusline, version_probe,
};
use serde_json::Value;
use std::path::Path;

const AUTH: Surface = Surface::ClaudeAuthStatus;

#[derive(PartialEq, Eq)]
pub(super) struct Account {
    email: String,
    organization: String,
}

impl Account {
    pub(super) fn fingerprint(&self, salt: &str) -> String {
        use sha2::{Digest, Sha256};
        let mut hash = Sha256::new();
        hash.update(b"agents-collab-claude-quota-v1\0");
        hash.update(salt);
        hash.update(b"\0");
        hash.update(&self.email);
        hash.update(b"\0");
        hash.update(&self.organization);
        hex::encode(hash.finalize())
    }
}

struct AuthStatus {
    authentication: Authentication,
    plan: Option<&'static str>,
    account: Option<Account>,
}

pub(super) fn credential_override() -> bool {
    [
        "ANTHROPIC_API_KEY",
        "ANTHROPIC_AUTH_TOKEN",
        "ANTHROPIC_BASE_URL",
        "ANTHROPIC_CUSTOM_HEADERS",
        "CLAUDE_CODE_OAUTH_TOKEN",
        "CLAUDE_CODE_OAUTH_REFRESH_TOKEN",
        "CLAUDE_CODE_USE_BEDROCK",
        "CLAUDE_CODE_USE_VERTEX",
        "CLAUDE_CODE_USE_FOUNDRY",
    ]
    .iter()
    .any(|key| std::env::var_os(key).is_some_and(|value| !value.is_empty()))
}

pub(super) fn subscription_account(runner: &mut dyn ProbeRunner) -> Option<Account> {
    if credential_override() {
        return None;
    }
    let exe = runner.find_executable("claude")?;
    let result = runner.one_shot(&exe, &["auth", "status", "--json"]).ok()?;
    eligible_account(&result)
}

pub(super) fn eligible_account(result: &CommandOutput) -> Option<Account> {
    parse_auth_status(result).ok()?.account
}

/// Read the current local authentication status without opening a model turn.
pub fn probe(runner: &mut dyn ProbeRunner, snapshot: Option<&Path>) -> ProviderReport {
    probe_with_config(runner, snapshot, false)
}

pub(super) fn probe_with_config(
    runner: &mut dyn ProbeRunner,
    path: Option<&Path>,
    configured: bool,
) -> ProviderReport {
    // Keep the validated directory open across both Claude child processes.
    let snapshot = path
        .map(|path| SnapshotFile::pin(path, None))
        .filter(|file| !configured || file.is_ok());
    let Some(executable) = runner.find_executable("claude") else {
        return ProviderReport::missing(Provider::Claude);
    };
    let (result, auth_probe) = command_probe(
        AUTH,
        runner.one_shot(&executable, &["auth", "status", "--json"]),
        parse_auth_status,
    );
    let (authentication, plan, account) = match result {
        Ok(status) => (
            Evidence::observed(status.authentication, AUTH),
            match status.plan {
                Some(plan) => Evidence::observed(plan.to_owned(), AUTH),
                None => Evidence::not_reported(AUTH),
            },
            status.account.filter(|_| !credential_override()),
        ),
        Err(reason) => (
            Evidence::unavailable(reason, AUTH),
            Evidence::unavailable(reason, AUTH),
            None,
        ),
    };
    let mut probes = vec![auth_probe];
    let quota = match snapshot {
        None => Evidence::unsupported(),
        Some(file)
            if matches!(
                &authentication,
                Evidence::Observed {
                    value: Authentication {
                        status: AuthenticationStatus::SignedIn,
                        mode: Some(AuthenticationMode::ClaudeAccount),
                    },
                    ..
                }
            ) && matches!(&plan, Evidence::Observed { value, .. } if matches!(value.as_str(), "pro" | "max" | "ultra")) =>
        {
            let quota = match file {
                Ok(file) => statusline::quota(&file, account.as_ref()),
                Err(_) => Evidence::unavailable(Reason::InvalidResponse, statusline::SOURCE),
            };
            let (source, outcome, reason) = match &quota {
                Evidence::Unavailable { reason, source } => {
                    (*source, ProbeOutcome::Failed, Some(*reason))
                }
                Evidence::Observed { source, .. }
                | Evidence::Unknown {
                    source: Some(source),
                    ..
                } => (*source, ProbeOutcome::Success, None),
                _ => (statusline::SOURCE, ProbeOutcome::Success, None),
            };
            probes.push(status_probe(source, outcome, reason));
            quota
        }
        Some(_)
            if matches!(&authentication, Evidence::Unavailable { .. })
                || matches!(&plan, Evidence::Unavailable { .. }) =>
        {
            Evidence::unavailable(Reason::PrerequisiteFailed, AUTH)
        }
        Some(_) => Evidence::not_applicable(statusline::SOURCE),
    };
    let (version, version_probe) = version_probe(
        Surface::ClaudeVersion,
        runner.one_shot(&executable, &["--version"]),
        |text| text.strip_suffix(" (Claude Code)"),
    );
    probes.insert(0, version_probe);
    ProviderReport::new(
        Provider::Claude,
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

fn parse_auth_status(output: &CommandOutput) -> Result<AuthStatus, Reason> {
    let malformed = if output.exit_code == 0 {
        Reason::InvalidResponse
    } else {
        Reason::ExitNonzero
    };
    if !matches!(output.exit_code, 0 | 1) {
        return Err(Reason::ExitNonzero);
    }

    let payload: Value = serde_json::from_slice(&output.stdout).map_err(|_| malformed)?;
    match (payload["loggedIn"].as_bool(), output.exit_code) {
        (Some(false), _) => Ok(AuthStatus {
            authentication: Authentication {
                status: AuthenticationStatus::SignedOut,
                mode: None,
            },
            plan: None,
            account: None,
        }),
        (Some(true), 0) => {
            let mode = match payload["authMethod"].as_str() {
                Some("claude.ai") => Some(AuthenticationMode::ClaudeAccount),
                Some("oauth_token") => Some(AuthenticationMode::OauthToken),
                Some("api_key" | "api_key_helper") => Some(AuthenticationMode::ApiKey),
                Some("third_party") => Some(AuthenticationMode::Cloud),
                _ => None,
            };
            let plan = if matches!(
                mode,
                Some(AuthenticationMode::ClaudeAccount | AuthenticationMode::OauthToken)
            ) && (payload["apiProvider"].is_null()
                || payload["apiProvider"].as_str() == Some("firstParty"))
            {
                subscription_plan(payload["subscriptionType"].as_str())
            } else {
                None
            };
            let account = if mode == Some(AuthenticationMode::ClaudeAccount)
                && payload["apiProvider"].as_str() == Some("firstParty")
                && matches!(plan, Some("pro" | "max" | "ultra"))
            {
                account_from_payload(&payload)
            } else {
                None
            };
            Ok(AuthStatus {
                authentication: Authentication {
                    status: AuthenticationStatus::SignedIn,
                    mode,
                },
                plan,
                account,
            })
        }
        _ => Err(malformed),
    }
}

pub(super) fn account_from_payload(payload: &Value) -> Option<Account> {
    let field = |name: &str| {
        payload[name].as_str().filter(|value| {
            !value.is_empty() && value.len() <= 320 && value.bytes().all(|b| b.is_ascii_graphic())
        })
    };
    Some(Account {
        email: field("email")?.to_ascii_lowercase(),
        organization: field("orgId")?.to_owned(),
    })
}

fn subscription_plan(label: Option<&str>) -> Option<&'static str> {
    match label? {
        "free" => Some("free"),
        "pro" => Some("pro"),
        "max" => Some("max"),
        "ultra" => Some("ultra"),
        "team" => Some("team"),
        "enterprise" => Some("enterprise"),
        _ => None,
    }
}

#[cfg(test)]
mod tests;
