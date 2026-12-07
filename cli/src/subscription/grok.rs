//! Read-only Grok Build subscription evidence from the CLI's ACP billing extension.

use super::{
    Authentication, AuthenticationStatus, Evidence, Percentage, PercentageBasis, ProbeOutcome,
    Provider, ProviderFields, ProviderReport, QuotaRow, Reason, Surface,
    reset::{period_is_active, utc_reset},
    runner::{ProbeRunner, RpcReply, RpcSession, SystemRunner},
    status_probe, version_probe,
};
use serde_json::{Value, json};
use std::{path::Path, time::Duration};

const VERSION: Surface = Surface::GrokVersion;
const BILLING: Surface = Surface::GrokBilling;

pub(super) fn probe(runner: &mut SystemRunner) -> ProviderReport {
    let Some(executable) = runner
        .find_executable("grok")
        .and_then(|path| path.canonicalize().ok())
    else {
        return ProviderReport::missing(Provider::GrokBuild);
    };
    let (version, check) = version_probe(VERSION, runner.grok_version(&executable), version_token);
    let (executable_status, billing_outcome, billing_reason, fields) =
        if let Evidence::Unavailable { reason, .. } = &version {
            (
                Evidence::unavailable(*reason, VERSION),
                ProbeOutcome::Skipped,
                Some(Reason::PrerequisiteFailed),
                Billing::unavailable(Reason::PrerequisiteFailed),
            )
        } else {
            let (outcome, reason, fields) = match billing(runner, &executable) {
                Ok((billing, Some(reason))) => (ProbeOutcome::Partial, Some(reason), billing),
                Ok((billing, None)) if matches!(billing.quota, Evidence::Unavailable { .. }) => (
                    ProbeOutcome::Partial,
                    Some(Reason::InvalidResponse),
                    billing,
                ),
                Ok((billing, None)) => (ProbeOutcome::Success, None, billing),
                Err(reason) => (
                    ProbeOutcome::Failed,
                    Some(reason),
                    Billing::unavailable(reason),
                ),
            };
            (
                Evidence::observed(true, Surface::ExecutableLookup),
                outcome,
                reason,
                fields,
            )
        };
    ProviderReport::new(
        Provider::GrokBuild,
        vec![
            check,
            status_probe(BILLING, billing_outcome, billing_reason),
        ],
        ProviderFields {
            executable: executable_status,
            version,
            authentication: fields.authentication,
            plan: fields.plan,
            catalog: Evidence::unsupported(),
            quota: fields.quota,
        },
    )
}

fn version_token(text: &str) -> Option<&str> {
    let (version, metadata) = text.strip_prefix("grok ")?.split_once(" (")?;
    let commit = if let Some(commit) = metadata.strip_suffix(')') {
        commit
    } else {
        let (commit, channel) = metadata.split_once(") [")?;
        if !matches!(channel, "stable]" | "beta]" | "nightly]" | "canary]") {
            return None;
        }
        commit
    };
    ((7..=64).contains(&commit.len()) && commit.bytes().all(|byte| byte.is_ascii_hexdigit()))
        .then_some(version)
}

fn billing(
    runner: &mut SystemRunner,
    executable: &Path,
) -> Result<(Billing, Option<Reason>), Reason> {
    let mut session = runner.grok_rpc(executable)?;
    let init = session.request(
        "initialize",
        Some(json!({"protocolVersion": 1, "clientCapabilities": {}})),
    )?;
    if init["protocolVersion"].as_u64() != Some(1) {
        return Err(Reason::InvalidResponse);
    }
    let billing = session.request_with("_x.ai/billing", Some(json!({})), |reply| match reply {
        RpcReply::Success(result) => Billing::parse(&result),
        RpcReply::Error(error)
            if error["code"].as_i64() == Some(-32000)
                && error["message"].as_str() == Some("Authentication required")
                && error["data"].as_str()
                    == Some("Authentication required to fetch billing data") =>
        {
            Ok(Billing {
                authentication: authentication(AuthenticationStatus::SignedOut),
                plan: Evidence::not_applicable(BILLING),
                quota: Evidence::not_applicable(BILLING),
            })
        }
        RpcReply::Error(_) => Err(Reason::ProtocolError),
    })?;
    let shutdown_failure = session.finish_child().err();
    // An accepted sign-out reply invalidates cached account data even if the
    // child fails during shutdown. Keep that failure in the probe report.
    if let Some(reason) = shutdown_failure
        && !matches!(
            billing.authentication,
            Evidence::Observed {
                value: Authentication {
                    status: AuthenticationStatus::SignedOut,
                    ..
                },
                ..
            }
        )
    {
        return Err(reason);
    }
    Ok((billing, shutdown_failure))
}

struct Billing {
    authentication: Evidence<Authentication>,
    plan: Evidence<String>,
    quota: Evidence<Vec<QuotaRow>>,
}

impl Billing {
    fn unavailable(reason: Reason) -> Self {
        Self {
            authentication: Evidence::unavailable(reason, BILLING),
            plan: Evidence::unavailable(reason, BILLING),
            quota: Evidence::unavailable(reason, BILLING),
        }
    }

    fn parse(value: &Value) -> Result<Self, Reason> {
        // The authenticated extension supplies a config object or an explicit null.
        // Retain independently reported tier data when only the quota is malformed.
        let config = value.get("config").ok_or(Reason::InvalidResponse)?;
        let plan = value
            .get("subscription_tier")
            .or_else(|| value.get("subscriptionTier"))
            .and_then(Value::as_str)
            .and_then(plan_label)
            .map_or_else(
                || Evidence::not_reported(BILLING),
                |plan| Evidence::observed(plan.into(), BILLING),
            );
        Ok(Self {
            authentication: authentication(AuthenticationStatus::SignedIn),
            plan,
            quota: if config.is_object() || config.is_null() {
                quota(config, crate::storage::now_since_epoch())
            } else {
                Evidence::unavailable(Reason::InvalidResponse, BILLING)
            },
        })
    }
}

fn authentication(status: AuthenticationStatus) -> Evidence<Authentication> {
    Evidence::observed(Authentication { status, mode: None }, BILLING)
}

fn plan_label(tier: &str) -> Option<&'static str> {
    match tier.trim().to_ascii_lowercase().as_str() {
        "free" => Some("Free"),
        "supergrok lite" | "supergrok_lite" => Some("SuperGrok Lite"),
        "supergrok" => Some("SuperGrok"),
        "supergrok heavy" | "supergrok_heavy" => Some("SuperGrok Heavy"),
        "the x subscription" | "the_x_subscription" => Some("The X Subscription"),
        "premium" => Some("Premium"),
        "premium+" | "premium_plus" => Some("Premium+"),
        _ => None,
    }
}

fn quota(config: &Value, now: Duration) -> Evidence<Vec<QuotaRow>> {
    let period = &config["currentPeriod"];
    let window = match period["type"].as_str() {
        Some("USAGE_PERIOD_TYPE_WEEKLY") => Some("weekly"),
        Some("USAGE_PERIOD_TYPE_MONTHLY") => Some("monthly"),
        _ => None,
    };
    let used = match config.get("creditUsagePercent") {
        Some(raw) if !raw.is_null() => raw.as_f64(),
        // Grok can omit zero usage while still reporting a complete active period.
        None if window.is_some()
            && period["start"]
                .as_str()
                .zip(period["end"].as_str())
                .is_some_and(|(start, end)| period_is_active(start, end, now)) =>
        {
            Some(0.0)
        }
        _ => return Evidence::not_reported(BILLING),
    };
    let Some(percentage) = used.and_then(|used| Percentage::new(PercentageBasis::Used, used))
    else {
        return Evidence::unavailable(Reason::InvalidResponse, BILLING);
    };
    let scope = match config["isUnifiedBillingUser"].as_bool() {
        Some(true) => "grok_shared",
        Some(false) => "grok_build",
        None => "grok_subscription",
    };
    let reset_at = match period.get("end").filter(|value| !value.is_null()) {
        None => Evidence::not_reported(BILLING),
        Some(end) => end.as_str().and_then(utc_reset).map_or(
            Evidence::Unknown {
                reason: Reason::InvalidReset,
                source: Some(BILLING),
            },
            |end| Evidence::observed(end, BILLING),
        ),
    };
    Evidence::observed(
        vec![QuotaRow {
            scope: scope.into(),
            window: window.map(str::to_owned),
            percentage,
            reset_at,
            exhausted: Evidence::not_reported(BILLING),
            observed_at_unix: None,
        }],
        BILLING,
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::subscription::runner::CommandOutput;

    #[test]
    fn missing_usage_defaults_to_zero_only_during_a_known_period() {
        let start = Duration::from_secs(86_400);
        let end = Duration::from_secs(8 * 86_400) + Duration::from_millis(123);
        let mut config = json!({
            "currentPeriod": {
                "type": "USAGE_PERIOD_TYPE_WEEKLY",
                "start": "1970-01-02T00:00:00Z",
                "end": "1970-01-09T00:00:00.123+00:00"
            },
            "isUnifiedBillingUser": true,
        });
        for at in [start, end - Duration::from_nanos(1)] {
            let Evidence::Observed { value, .. } = quota(&config, at) else {
                panic!("active period should report quota");
            };
            assert_eq!(value[0].scope, "grok_shared");
            assert_eq!(value[0].window.as_deref(), Some("weekly"));
            assert_eq!(value[0].percentage.remaining(), 100.0);
            assert_eq!(
                value[0].reset_at,
                Evidence::observed("1970-01-09T00:00:00.123Z".into(), BILLING)
            );
        }
        assert_eq!(
            quota(&config, start - Duration::from_nanos(1)),
            Evidence::not_reported(BILLING)
        );
        assert_eq!(quota(&config, end), Evidence::not_reported(BILLING));

        config["currentPeriod"]["type"] = json!("USAGE_PERIOD_TYPE_MONTHLY");
        assert!(matches!(quota(&config, start), Evidence::Observed { .. }));
        config["currentPeriod"]["type"] = json!("unknown");
        assert_eq!(quota(&config, start), Evidence::not_reported(BILLING));
        config["currentPeriod"]["type"] = json!("USAGE_PERIOD_TYPE_WEEKLY");
        config["currentPeriod"]["start"] = Value::Null;
        assert_eq!(quota(&config, start), Evidence::not_reported(BILLING));
        config["currentPeriod"]["start"] = json!("1970-01-02T00:00:00Z");
        config["currentPeriod"]["end"] = json!("1970-02-30T00:00:00Z");
        assert_eq!(quota(&config, start), Evidence::not_reported(BILLING));
    }

    #[test]
    fn active_period_preserves_explicit_usage_and_null() {
        let mut config = json!({
            "currentPeriod": {
                "type": "USAGE_PERIOD_TYPE_WEEKLY",
                "start": "1970-01-02T00:00:00Z",
                "end": "1970-01-09T00:00:00Z"
            },
            "creditUsagePercent": 25.0,
        });
        let now = Duration::from_secs(2 * 86_400);
        let Evidence::Observed { value, .. } = quota(&config, now) else {
            panic!("explicit percentage should be reported");
        };
        assert_eq!(value[0].percentage.remaining(), 75.0);

        config["creditUsagePercent"] = Value::Null;
        assert_eq!(quota(&config, now), Evidence::not_reported(BILLING));
        config["creditUsagePercent"] = json!("0");
        assert_eq!(
            quota(&config, now),
            Evidence::unavailable(Reason::InvalidResponse, BILLING)
        );
    }

    #[test]
    fn recognizes_the_same_build_banners_as_the_reviewer() {
        let cases: Vec<(String, Option<String>)> =
            serde_json::from_str(include_str!("../../../tests/grok-version-banners.json")).unwrap();
        for (banner, expected) in cases {
            let (found, _) = version_probe(
                VERSION,
                Ok(CommandOutput {
                    stdout: banner.as_bytes().to_vec(),
                    stderr: Vec::new(),
                    exit_code: 0,
                }),
                version_token,
            );
            let token = match found {
                Evidence::Observed { value, .. } => Some(value),
                Evidence::Unavailable {
                    reason: Reason::InvalidResponse,
                    ..
                } => None,
                other => panic!("unexpected version evidence: {other:?}"),
            };
            assert_eq!(token, expected, "banner {banner:?}");
        }
    }
}
