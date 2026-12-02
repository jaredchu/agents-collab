//! Antigravity's headless, CLI-handled quota report.

use super::{
    Authentication, AuthenticationStatus, Evidence, Percentage, PercentageBasis, Probe,
    ProbeOutcome, Provider, ProviderFields, ProviderReport, QuotaRow, Reason, Surface,
    command_probe,
    runner::{CommandOutput, ProbeRunner},
    status_probe, version_probe,
};
use serde_json::Value;
use std::collections::{BTreeMap, btree_map::Entry};
use std::path::Path;

const USAGE: Surface = Surface::AgyUsage;
const STATUS_LINE: Surface = Surface::AgyStatusLine;

/// Read the local version and selected windows from the built-in quota report.
pub fn probe(runner: &mut dyn ProbeRunner, gemini_only: bool) -> ProviderReport {
    probe_with_account(runner, gemini_only, false)
}

pub(super) fn probe_with_account(
    runner: &mut dyn ProbeRunner,
    gemini_only: bool,
    include_account: bool,
) -> ProviderReport {
    // Use the same resolved target for help, quota, account, and version probes.
    let Some(executable) = runner
        .find_executable("agy")
        .and_then(|path| path.canonicalize().ok())
    else {
        return ProviderReport::missing(Provider::Antigravity);
    };
    let (usage, mut usage_probe) = probe_json_usage(runner, &executable, gemini_only);
    let (mut authentication, mut plan, quota) = match usage {
        Ok(usage) => {
            if usage.malformed_rows {
                usage_probe.outcome = ProbeOutcome::Partial;
                usage_probe.reason = Some(Reason::InvalidResponse);
            }
            let quota = if usage.rows.is_empty() {
                Evidence::not_reported(USAGE)
            } else {
                Evidence::observed(usage.rows, USAGE)
            };
            (
                Evidence::not_reported(USAGE),
                Evidence::not_reported(USAGE),
                quota,
            )
        }
        Err(reason) => (
            Evidence::unavailable(reason, USAGE),
            Evidence::unavailable(reason, USAGE),
            Evidence::unavailable(reason, USAGE),
        ),
    };
    let mut probes = vec![usage_probe];
    if include_account && matches!(quota, Evidence::Observed { .. } | Evidence::Unknown { .. }) {
        match runner.agy_account(&executable) {
            Ok(Some(account)) => {
                authentication = Evidence::observed(
                    Authentication {
                        status: AuthenticationStatus::SignedIn,
                        mode: None,
                    },
                    STATUS_LINE,
                );
                plan = account.plan().map_or_else(
                    || Evidence::not_reported(STATUS_LINE),
                    |plan| Evidence::observed(plan.into(), STATUS_LINE),
                );
                probes.push(status_probe(STATUS_LINE, ProbeOutcome::Success, None));
            }
            Ok(None) => {
                authentication = Evidence::not_reported(STATUS_LINE);
                plan = Evidence::not_reported(STATUS_LINE);
                probes.push(status_probe(
                    STATUS_LINE,
                    ProbeOutcome::Skipped,
                    Some(Reason::NotReported),
                ));
            }
            Err(reason) => {
                authentication = Evidence::unavailable(reason, STATUS_LINE);
                plan = Evidence::unavailable(reason, STATUS_LINE);
                probes.push(status_probe(
                    STATUS_LINE,
                    ProbeOutcome::Failed,
                    Some(reason),
                ));
            }
        }
    }
    // Version is diagnostic. Give usage and account checks the probe budget first.
    let (version, version_probe) = version_probe(
        Surface::AgyVersion,
        runner.one_shot(&executable, &["--version"]),
        |text| Some(text),
    );
    probes.insert(0, version_probe);
    ProviderReport::new(
        Provider::Antigravity,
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

fn probe_json_usage(
    runner: &mut dyn ProbeRunner,
    executable: &Path,
    gemini_only: bool,
) -> (Result<Usage, Reason>, Probe) {
    // An unrecognized positional argument can be treated as a prompt. Confirm
    // that usage is a built-in subcommand before invoking it.
    let checks = [
        (&["--help"][..], advertises_usage as fn(&str) -> bool),
        (&["usage", "--help"][..], advertises_json_usage),
    ];
    for (args, advertised) in checks {
        let (available, help_probe) =
            command_probe(USAGE, runner.one_shot(executable, args), |output| {
                if output.exit_code != 0 {
                    return Err(Reason::ExitNonzero);
                }
                // agy 1.5.22 prints its help to stderr.
                Ok([&output.stdout, &output.stderr]
                    .into_iter()
                    .filter_map(|stream| std::str::from_utf8(stream).ok())
                    .any(advertised))
            });
        match available {
            Ok(true) => {}
            Ok(false) => return skipped_usage(),
            Err(reason) => return (Err(reason), help_probe),
        }
    }
    command_probe(
        USAGE,
        runner.one_shot(executable, &["usage", "--json"]),
        |output| parse_json_usage(output, gemini_only),
    )
}

fn advertises_usage(help: &str) -> bool {
    help.lines()
        .skip_while(|line| line.trim() != "Available subcommands:")
        .skip(1)
        .take_while(|line| line.starts_with("  "))
        .any(|line| line.split_whitespace().next() == Some("usage"))
}

fn advertises_json_usage(help: &str) -> bool {
    help.lines().any(|line| {
        line.split_whitespace()
            .take(3)
            .eq(["Usage:", "agy", "usage"])
    }) && help
        .lines()
        .skip_while(|line| line.trim() != "Flags:")
        .skip(1)
        .take_while(|line| line.starts_with("  "))
        .any(|line| line.split_whitespace().next() == Some("--json"))
}

fn skipped_usage() -> (Result<Usage, Reason>, Probe) {
    let reason = Reason::PrerequisiteFailed;
    (
        Err(reason),
        status_probe(USAGE, ProbeOutcome::Skipped, Some(reason)),
    )
}

struct Usage {
    rows: Vec<QuotaRow>,
    malformed_rows: bool,
}

fn parse_json_usage(output: &CommandOutput, gemini_only: bool) -> Result<Usage, Reason> {
    let report: Value = match serde_json::from_slice(&output.stdout) {
        Ok(report) => report,
        Err(_) if output.exit_code != 0 => return Err(Reason::ExitNonzero),
        Err(_) => return Err(Reason::InvalidResponse),
    };
    if report["num_turns"].as_u64().is_some_and(|turns| turns > 0)
        || report["conversation_id"]
            .as_str()
            .is_some_and(|id| !id.is_empty())
    {
        return Err(Reason::UnexpectedModelActivity);
    }
    if output.exit_code != 0 {
        return Err(Reason::ExitNonzero);
    }
    let command = &report["command"];
    if report["status"].as_str() != Some("SUCCESS")
        || report["num_turns"].as_u64() != Some(0)
        || command["name"].as_str() != Some("usage")
    {
        return Err(Reason::InvalidResponse);
    }
    let groups = command["data"]["groups"]
        .as_array()
        .ok_or(Reason::InvalidResponse)?;
    let mut keyed = BTreeMap::new();
    let mut malformed_rows = false;
    for group in groups {
        let Some(buckets) = group["buckets"].as_array() else {
            malformed_rows = true;
            continue;
        };
        for bucket in buckets {
            let (scope, window, provider_window) = match bucket["id"].as_str() {
                Some("gemini-weekly") => ("gemini_models", "weekly", "weekly"),
                Some("gemini-5h") => ("gemini_models", "five_hour", "5h"),
                Some("3p-weekly" | "3p-5h") if gemini_only => continue,
                Some("3p-weekly") => ("claude_and_gpt_models", "weekly", "weekly"),
                Some("3p-5h") => ("claude_and_gpt_models", "five_hour", "5h"),
                _ => {
                    malformed_rows = true;
                    continue;
                }
            };
            let percentage = bucket["remaining_fraction"]
                .as_f64()
                .and_then(|fraction| Percentage::new(PercentageBasis::Remaining, fraction * 100.0));
            let Some(percentage) =
                percentage.filter(|_| bucket["window"].as_str() == Some(provider_window))
            else {
                malformed_rows = true;
                continue;
            };
            let reset_at = match &bucket["reset_time"] {
                Value::Null => reset_evidence(None),
                Value::String(reset) => reset_evidence(Some(reset)),
                _ => invalid_reset(),
            };
            let row = QuotaRow {
                scope: scope.into(),
                window: Some(window.into()),
                percentage,
                reset_at,
                exhausted: Evidence::not_reported(USAGE),
                observed_at_unix: None,
            };
            match keyed.entry((scope, window)) {
                Entry::Vacant(entry) => {
                    entry.insert(Some(row));
                }
                Entry::Occupied(mut entry) if entry.get().as_ref() != Some(&row) => {
                    // Conflicting observations for one limit leave its row unknown.
                    entry.insert(None);
                    malformed_rows = true;
                }
                Entry::Occupied(_) => {}
            }
        }
    }
    let rows: Vec<_> = keyed.into_values().flatten().collect();
    if rows.is_empty() && malformed_rows {
        return Err(Reason::InvalidResponse);
    }
    Ok(Usage {
        rows,
        malformed_rows,
    })
}

fn reset_evidence(reset: Option<&str>) -> Evidence<String> {
    match reset.filter(|text| !text.is_empty()) {
        None => Evidence::not_reported(USAGE),
        Some(reset) => {
            utc_reset(reset).map_or_else(invalid_reset, |value| Evidence::observed(value, USAGE))
        }
    }
}

fn invalid_reset() -> Evidence<String> {
    Evidence::Unknown {
        reason: Reason::InvalidReset,
        source: Some(USAGE),
    }
}

pub(super) fn utc_reset(reset: &str) -> Option<String> {
    // The CLI emits timestamps in UTC. Accept the equivalent zero offset.
    let timestamp = reset
        .strip_suffix('Z')
        .or_else(|| reset.strip_suffix("+00:00"))?;
    let (whole, fraction) = timestamp.split_once('.').unwrap_or((timestamp, ""));
    if timestamp.contains('.')
        && (!(1..=9).contains(&fraction.len())
            || !fraction.bytes().all(|digit| digit.is_ascii_digit()))
    {
        return None;
    }
    let bytes = whole.as_bytes();
    if bytes.len() != 19 || [bytes[4], bytes[7], bytes[10], bytes[13], bytes[16]] != *b"--T::" {
        return None;
    }
    let year = digits(&bytes[..4])?;
    let month = digits(&bytes[5..7])?;
    let day = digits(&bytes[8..10])?;
    let hour = digits(&bytes[11..13])?;
    let minute = digits(&bytes[14..16])?;
    let second = digits(&bytes[17..19])?;
    let last_day = match month {
        4 | 6 | 9 | 11 => 30,
        2 => {
            28 + u32::from(
                year.is_multiple_of(4) && (!year.is_multiple_of(100) || year.is_multiple_of(400)),
            )
        }
        1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
        _ => return None,
    };
    let epoch = whole == "1970-01-01T00:00:00" && fraction.bytes().all(|digit| digit == b'0');
    if year == 0
        || !(1..=last_day).contains(&day)
        || hour > 23
        || minute > 59
        || second > 59
        || epoch
    {
        return None;
    }
    Some(format!("{timestamp}Z"))
}

fn digits(bytes: &[u8]) -> Option<u32> {
    bytes.iter().try_fold(0, |value, &byte| {
        byte.is_ascii_digit()
            .then(|| value * 10 + u32::from(byte - b'0'))
    })
}

#[cfg(test)]
mod tests;
