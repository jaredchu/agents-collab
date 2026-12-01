//! Antigravity's headless, CLI-handled quota report.

use super::{
    Authentication, AuthenticationStatus, Evidence, Percentage, PercentageBasis, ProbeOutcome,
    Provider, ProviderFields, ProviderReport, QuotaRow, Reason, Surface, command_probe,
    runner::{CommandOutput, ProbeRunner},
    status_probe, version_probe,
};
use std::collections::{BTreeMap, btree_map::Entry};

const USAGE: Surface = Surface::AgyUsage;
const STATUS_LINE: Surface = Surface::AgyStatusLine;
const VERIFIED_USAGE_VERSIONS: &[&str] = &["1.5.20", "1.5.21"];

/// Read the local version and selected windows from the built-in quota report.
pub fn probe(runner: &mut dyn ProbeRunner, gemini_only: bool) -> ProviderReport {
    probe_with_account(runner, gemini_only, false)
}

pub(super) fn probe_with_account(
    runner: &mut dyn ProbeRunner,
    gemini_only: bool,
    include_account: bool,
) -> ProviderReport {
    // Use the same resolved target for the version check, quota, and account probes.
    let Some(executable) = runner
        .find_executable("agy")
        .and_then(|path| path.canonicalize().ok())
    else {
        return ProviderReport::missing(Provider::Antigravity);
    };
    let (version, version_probe) = version_probe(
        Surface::AgyVersion,
        runner.one_shot(&executable, &["--version"]),
        |text| Some(text),
    );
    let (usage, mut usage_probe) = match &version {
        Evidence::Observed { value, .. } if VERIFIED_USAGE_VERSIONS.contains(&value.as_str()) => {
            command_probe(
                USAGE,
                runner.one_shot(
                    &executable,
                    &["--disable-slash-commands=false", "--print", "/usage"],
                ),
                |output| parse_usage(output, gemini_only),
            )
        }
        _ => (
            Err(Reason::PrerequisiteFailed),
            status_probe(
                USAGE,
                ProbeOutcome::Skipped,
                Some(Reason::PrerequisiteFailed),
            ),
        ),
    };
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
    let mut probes = vec![version_probe, usage_probe];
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

struct Usage {
    rows: Vec<QuotaRow>,
    malformed_rows: bool,
}

fn parse_usage(output: &CommandOutput, gemini_only: bool) -> Result<Usage, Reason> {
    if output.exit_code != 0 {
        return Err(Reason::ExitNonzero);
    }
    let report = std::str::from_utf8(&output.stdout).map_err(|_| Reason::InvalidResponse)?;
    let mut keyed = BTreeMap::new();
    let mut malformed_rows = false;
    for line in report.lines().filter(|line| !line.trim().is_empty()) {
        let (group, fields) = line.split_once('\t').unwrap_or((line, ""));
        let scope = match group.trim() {
            "Gemini Models" => "gemini_models",
            "Claude and GPT models" if gemini_only => continue,
            "Claude and GPT models" => "claude_and_gpt_models",
            _ => {
                malformed_rows = true;
                continue;
            }
        };
        let Some((window, row)) = quota_row(scope, fields) else {
            malformed_rows = true;
            continue;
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
    let rows: Vec<_> = keyed.into_values().flatten().collect();
    if rows.is_empty() && malformed_rows {
        return Err(Reason::InvalidResponse);
    }
    Ok(Usage {
        rows,
        malformed_rows,
    })
}

fn quota_row(scope: &str, line: &str) -> Option<(&'static str, QuotaRow)> {
    let mut fields = line.splitn(3, '\t').map(str::trim);
    let window = match fields.next()? {
        "Weekly Limit Remaining" => "weekly",
        "Five Hour Limit Remaining" => "five_hour",
        _ => return None,
    };
    let percentage = fields.next()?.strip_suffix('%')?;
    if !percentage
        .bytes()
        .all(|byte| byte.is_ascii_digit() || byte == b'.')
    {
        return None;
    }
    let percentage = Percentage::new(PercentageBasis::Remaining, percentage.parse().ok()?)?;
    let reset_at = match fields.next().filter(|text| !text.is_empty()) {
        None => Evidence::not_reported(USAGE),
        Some(reset) => match utc_reset(reset) {
            Some(reset) => Evidence::observed(reset, USAGE),
            None => Evidence::Unknown {
                reason: Reason::InvalidReset,
                source: Some(USAGE),
            },
        },
    };
    Some((
        window,
        QuotaRow {
            scope: scope.into(),
            window: Some(window.into()),
            percentage,
            reset_at,
            exhausted: Evidence::not_reported(USAGE),
            observed_at_unix: None,
        },
    ))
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
