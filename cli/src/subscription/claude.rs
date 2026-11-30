//! Read-only Claude CLI subscription and authentication adapter.

use super::{
    Authentication, AuthenticationMode, AuthenticationStatus, Evidence, Provider, ProviderFields,
    ProviderReport, Reason, Surface, command_probe,
    runner::{CommandOutput, ProbeRunner},
    version_probe,
};
use serde_json::Value;

const AUTH: Surface = Surface::ClaudeAuthStatus;

/// Read the current local authentication status without opening a model turn.
pub fn probe(runner: &mut dyn ProbeRunner) -> ProviderReport {
    let Some(executable) = runner.find_executable("claude") else {
        return ProviderReport::missing(Provider::Claude);
    };
    let (version, version_probe) = version_probe(
        Surface::ClaudeVersion,
        runner.one_shot(&executable, &["--version"]),
        |text| text.strip_suffix(" (Claude Code)"),
    );
    let (result, auth_probe) = command_probe(
        AUTH,
        runner.one_shot(&executable, &["auth", "status", "--json"]),
        parse_auth_status,
    );
    let (authentication, plan) = match result {
        Ok((authentication, plan)) => (
            Evidence::observed(authentication, AUTH),
            match plan {
                Some(plan) => Evidence::observed(plan.to_owned(), AUTH),
                None => Evidence::not_reported(AUTH),
            },
        ),
        Err(reason) => (
            Evidence::unavailable(reason, AUTH),
            Evidence::unavailable(reason, AUTH),
        ),
    };
    ProviderReport::new(
        Provider::Claude,
        vec![version_probe, auth_probe],
        ProviderFields {
            executable: Evidence::observed(true, Surface::ExecutableLookup),
            version,
            authentication,
            plan,
            catalog: Evidence::unsupported(),
            quota: Evidence::unsupported(),
        },
    )
}

fn parse_auth_status(
    output: &CommandOutput,
) -> Result<(Authentication, Option<&'static str>), Reason> {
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
        (Some(false), _) => Ok((
            Authentication {
                status: AuthenticationStatus::SignedOut,
                mode: None,
            },
            None,
        )),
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
            Ok((
                Authentication {
                    status: AuthenticationStatus::SignedIn,
                    mode,
                },
                plan,
            ))
        }
        _ => Err(malformed),
    }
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
