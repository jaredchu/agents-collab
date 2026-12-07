mod frame;

use super::super::{
    Authentication, AuthenticationStatus, Coverage, Evidence, Probe, ProbeOutcome, Provider,
    ProviderReport, QuotaRow, Reason, Surface, codex::utc_timestamp, label, reset,
};
use super::claude_schedule::ScheduleStatus;
use crossterm::style::Color;
use frame::{Ink, Row, Span, align, wrap};
use std::{
    io,
    time::{Duration, Instant},
};

const HEALTHY: Color = Color::AnsiValue(114);
const WARNING: Color = Color::AnsiValue(221);
const ERROR: Color = Color::AnsiValue(210);

pub(super) struct ProviderView {
    provider: Provider,
    checked_at: Option<Instant>,
    summary: Option<(&'static str, Ink)>,
    authentication: Field<Authentication>,
    plan: Field<String>,
    quota: Field<Vec<QuotaRow>>,
    issues: Vec<Probe>,
    claude_schedule: Option<ScheduleStatus>,
}

impl ProviderView {
    pub(super) fn new(provider: Provider) -> Self {
        Self {
            provider,
            checked_at: None,
            summary: Some(("Checking", Ink::Accent(WARNING))),
            authentication: Field::new(),
            plan: Field::new(),
            quota: Field::new(),
            issues: Vec::new(),
            claude_schedule: None,
        }
    }

    pub(super) fn set_claude_schedule(&mut self, status: ScheduleStatus) {
        self.claude_schedule = Some(status);
    }

    pub(super) fn agy_usage_paused(&self) -> bool {
        self.issues.iter().any(|probe| {
            probe.surface == Surface::AgyUsage
                && probe.outcome == ProbeOutcome::Failed
                && matches!(
                    probe.reason,
                    Some(Reason::UnexpectedModelActivity | Reason::InvalidResponse)
                )
        })
    }

    pub(super) fn checked(&mut self, report: Option<ProviderReport>, now: Instant) {
        self.checked_at = Some(now);
        self.issues.clear();
        let Some(report) = report else {
            self.summary = Some(("Check failed", Ink::Accent(ERROR)));
            self.authentication.update(None, now, true);
            self.plan.update(None, now, true);
            self.quota
                .update(None, now, self.provider != Provider::Claude);
            return;
        };
        let fields = report.fields;
        self.issues.extend(
            report.probes.into_iter().filter(|probe| {
                matches!(probe.outcome, ProbeOutcome::Failed | ProbeOutcome::Partial)
            }),
        );
        let installed = matches!(fields.executable, Evidence::Observed { value: true, .. });
        let paused = self.agy_usage_paused();
        self.summary = if paused {
            Some(("Paused", Ink::Accent(ERROR)))
        } else if installed {
            match report.outcome {
                Coverage::Complete => None,
                Coverage::Partial => Some(("Partial", Ink::Accent(WARNING))),
                Coverage::Unavailable => Some(("Unavailable", Ink::Accent(ERROR))),
            }
        } else if matches!(fields.executable, Evidence::Observed { value: false, .. }) {
            Some(("CLI missing", Ink::Muted))
        } else {
            Some(("Unavailable", Ink::Accent(ERROR)))
        };

        // A transient version failure leaves the last verified Grok account
        // observation stale. An unrecognized executable clears that evidence.
        let transient_version_failure = matches!(
            fields.executable,
            Evidence::Unavailable {
                source: Surface::GrokVersion,
                reason: Reason::SpawnFailed | Reason::Timeout | Reason::ExitNonzero,
            }
        );
        let retain_on_failure = (installed || transient_version_failure) && !paused;
        // A new sign-out or credential mode invalidates old account evidence.
        let same_session = retain_on_failure
            && match &fields.authentication {
                Evidence::Observed { value, .. } => {
                    value.status == AuthenticationStatus::SignedIn
                        && self
                            .authentication
                            .last
                            .as_ref()
                            .is_none_or(|(prior, _)| prior == value)
                }
                _ => true,
            };
        self.authentication
            .update(Some(fields.authentication), now, retain_on_failure);
        self.plan.update(Some(fields.plan), now, same_session);
        // Claude windows are age-marked and validated at read time. A failed
        // read must not resurrect an expired window from view state.
        self.quota.update(
            Some(fields.quota),
            now,
            same_session && self.provider != Provider::Claude,
        );
    }

    fn rows(&self, width: usize, now: Instant, wall_now: u64) -> Vec<Row> {
        let accent = match self.provider {
            Provider::Codex => HEALTHY,
            Provider::Claude => Color::AnsiValue(215),
            Provider::GrokBuild | Provider::Cursor => Color::AnsiValue(117),
            Provider::Antigravity => Color::AnsiValue(183),
        };
        let title = vec![Span::new(self.provider.name(), Ink::Accent(accent))];
        let show_account = self.checked_at.is_some()
            && !self
                .summary
                .is_some_and(|(label, _)| label == "CLI missing");
        let (account, stale_at) = if show_account {
            self.account_row(width)
        } else {
            (Vec::new(), None)
        };
        let mut rows = if let Some((label, ink)) = self.summary {
            let mut badge = vec![Span::new(label, ink)];
            if let Some(at) = self.checked_at {
                badge.push(Span::new(format!(" {}s ago", age(now, at)), Ink::Muted));
            }
            let mut rows = align(width, title, badge);
            if show_account {
                rows.push(account);
            }
            rows
        } else {
            align(width, title, account)
        };
        if let Some(at) = stale_at {
            let stale = format!("Account stale ({}s old)", age(now, at));
            rows.push(vec![Span::new(
                frame::truncate(&stale, width),
                Ink::Accent(WARNING),
            )]);
        }
        let as_of = if self.provider == Provider::Claude {
            i64::try_from(wall_now).ok().and_then(utc_timestamp)
        } else {
            None
        };
        let visible = |row: &&QuotaRow| as_of.as_deref().is_none_or(|at| !row.reset_passed(at));
        let snapshot = match &self.quota.latest {
            Some(Evidence::Observed { value, .. }) => {
                let times = value
                    .iter()
                    .filter(visible)
                    .filter_map(|row| row.observed_at_unix);
                snapshot_age(times, wall_now)
            }
            _ => None,
        };
        if let Some(status) =
            claude_status(width, snapshot.as_deref(), self.claude_schedule.as_ref())
        {
            rows.push(vec![Span::new(status, Ink::Muted)]);
        }
        if !show_account {
            return rows;
        }
        let manual_usage = match self.provider {
            Provider::Claude => Some("Manual: Claude Code /usage"),
            Provider::GrokBuild => Some("Manual: Grok Build /usage"),
            _ => None,
        };
        let show_manual_instead = manual_usage.is_some()
            && matches!(self.quota.latest, Some(Evidence::Unsupported { .. }));
        if !show_manual_instead {
            self.quota
                .append(&mut rows, width, "Quota", now, |quota, stale| {
                    let mut rows = Vec::new();
                    for window in quota.iter().filter(visible) {
                        // Keep the stale age with its first window.
                        if stale.is_none() || !rows.is_empty() {
                            rows.push(Vec::new());
                        }
                        rows.extend(quota_rows(window, width, stale, wall_now));
                    }
                    if rows.is_empty() {
                        field(
                            width,
                            "Quota",
                            "No windows reported",
                            stale.unwrap_or(Ink::Muted),
                        )
                    } else {
                        rows
                    }
                });
        }
        if let Some(hint) = manual_usage
            && (show_manual_instead
                || (self.provider == Provider::GrokBuild
                    && matches!(
                        self.quota.latest,
                        Some(
                            Evidence::Unavailable { .. }
                                | Evidence::Unknown {
                                    reason: Reason::NotReported,
                                    ..
                                }
                        )
                    )))
        {
            rows.extend(field(
                width,
                if show_manual_instead { "Quota" } else { "" },
                hint,
                Ink::Muted,
            ));
        }
        for probe in &self.issues {
            let mut outcome = probe.reason.map_or_else(
                || label(probe.outcome),
                |reason| label(reason).replace('_', " "),
            );
            if let Some(code) = probe.exit_code {
                if probe.reason == Some(Reason::ExitNonzero) {
                    outcome = format!("exit {code}");
                } else {
                    outcome.push_str(&format!(", exit {code}"));
                }
            }
            let details = format!("{} ({outcome})", label(probe.surface));
            rows.extend(field(width, "Check", &details, Ink::Accent(WARNING)));
        }
        rows
    }

    fn account_row(&self, width: usize) -> (Row, Option<Instant>) {
        let (sign_in, sign_in_ink, auth_stale_at) =
            self.authentication.account_value("Sign-in", |auth| {
                let (text, ink) = match auth.status {
                    AuthenticationStatus::SignedIn => ("Signed in", Ink::Accent(HEALTHY)),
                    AuthenticationStatus::SignedOut => ("Signed out", Ink::Accent(WARNING)),
                    AuthenticationStatus::NotRequired => ("Not required", Ink::Plain),
                };
                (text.into(), ink)
            });
        let (plan, plan_ink, plan_stale_at) = self.plan.account_value("Plan", |plan| {
            let mut title = plan.replace('_', " ");
            if let Some(first) = title.get_mut(..1) {
                first.make_ascii_uppercase();
            }
            (title, Ink::Plain)
        });
        let separator = " | ";
        let available = width.saturating_sub(separator.len());
        let plan_share = plan.len().min(available / 2);
        let sign_in_width = sign_in.len().min(available - plan_share);
        let row = vec![
            Span::new(frame::truncate(&sign_in, sign_in_width), sign_in_ink),
            Span::new(separator, Ink::Muted),
            Span::new(frame::truncate(&plan, available - sign_in_width), plan_ink),
        ];
        (row, auth_stale_at.into_iter().chain(plan_stale_at).min())
    }
}

fn snapshot_age(times: impl Iterator<Item = u64>, wall_now: u64) -> Option<String> {
    let mut ages = times.map(|at| wall_now.saturating_sub(at));
    let first = ages.next()?;
    let (youngest, oldest) = ages.fold((first, first), |(min, max), age| {
        (min.min(age), max.max(age))
    });
    Some(if youngest == oldest {
        format!("{youngest}s")
    } else {
        format!("{youngest}-{oldest}s")
    })
}

fn claude_status(
    width: usize,
    age: Option<&str>,
    schedule: Option<&ScheduleStatus>,
) -> Option<String> {
    let line = match (age, schedule) {
        (Some(age), Some(schedule)) => {
            let full = format!("Snapshot observed {age} ago | {}", schedule.detail);
            let shorter = format!("{age} ago | {}", schedule.detail);
            let compact = format!("{age} ago | {}", schedule.compact);
            [full, shorter, compact]
                .into_iter()
                .find(|line| line.len() <= width)
                .unwrap_or_else(|| schedule.compact.clone())
        }
        (Some(age), None) => {
            let short = format!("{age} ago");
            let full = format!("Snapshot observed {short}");
            if full.len() <= width { full } else { short }
        }
        (None, Some(schedule)) => {
            let full = format!("Scheduled Claude refresh: {}", schedule.detail);
            if full.len() <= width {
                full
            } else if schedule.detail.len() <= width {
                schedule.detail.clone()
            } else {
                schedule.compact.clone()
            }
        }
        (None, None) => return None,
    };
    Some(frame::truncate(&line, width))
}

struct Field<T> {
    latest: Option<Evidence<T>>,
    last: Option<(T, Instant)>,
}

impl<T: Clone> Field<T> {
    fn new() -> Self {
        Self {
            latest: None,
            last: None,
        }
    }

    fn update(&mut self, evidence: Option<Evidence<T>>, now: Instant, retain_on_failure: bool) {
        match &evidence {
            Some(Evidence::Observed { value, .. }) => self.last = Some((value.clone(), now)),
            Some(Evidence::Unavailable { .. }) | None if retain_on_failure => {}
            _ => self.last = None,
        }
        self.latest = evidence;
    }

    fn account_value(
        &self,
        name: &str,
        render: impl FnOnce(&T) -> (String, Ink),
    ) -> (String, Ink, Option<Instant>) {
        if let Some(Evidence::Observed { value, .. }) = &self.latest {
            let (text, ink) = render(value);
            return (text, ink, None);
        }
        let warning = Ink::Accent(WARNING);
        if let Some((value, at)) = &self.last {
            return (render(value).0, warning, Some(*at));
        }
        let (status, ink) = match &self.latest {
            Some(Evidence::Unknown {
                reason: Reason::NotApplicable,
                ..
            }) => ("n/a", Ink::Muted),
            Some(Evidence::Unavailable { .. }) | None => ("unavailable", warning),
            _ => ("unknown", Ink::Muted),
        };
        (format!("{name} {status}"), ink, None)
    }

    fn append(
        &self,
        rows: &mut Vec<Row>,
        width: usize,
        name: &str,
        now: Instant,
        render: impl FnOnce(&T, Option<Ink>) -> Vec<Row>,
    ) {
        let warning = Ink::Accent(WARNING);
        let (text, ink) = match &self.latest {
            Some(Evidence::Observed { value, .. }) => {
                rows.extend(render(value, None));
                return;
            }
            Some(Evidence::Unknown {
                reason: Reason::NotApplicable,
                ..
            }) => ("Not applicable".into(), Ink::Muted),
            Some(Evidence::Unknown {
                reason: Reason::NotReported,
                source:
                    Some(
                        crate::subscription::Surface::ClaudeStatusLine
                        | crate::subscription::Surface::ClaudeDelegateStream,
                    ),
            }) => ("Waiting for Claude quota snapshot".into(), Ink::Muted),
            Some(Evidence::Unknown { .. }) => ("Unknown".into(), Ink::Muted),
            Some(Evidence::Unsupported { .. }) => ("Not exposed by CLI".into(), Ink::Muted),
            Some(Evidence::Unavailable { reason, .. }) => (
                format!("Unavailable ({})", label(*reason).replace('_', " ")),
                warning,
            ),
            None => ("Unavailable".into(), warning),
        };
        rows.extend(field(width, name, &text, ink));
        if let Some((last, at)) = &self.last {
            rows.push(vec![Span::new(
                format!("Stale ({}s old)", age(now, *at)),
                warning,
            )]);
            rows.extend(render(last, Some(warning)));
        }
    }
}

fn field(width: usize, name: &str, value: &str, ink: Ink) -> Vec<Row> {
    let label_width = name.len() + usize::from(!name.is_empty());
    wrap(value, width.saturating_sub(label_width).max(1))
        .into_iter()
        .enumerate()
        .map(|(index, text)| {
            let label = if index == 0 { name } else { "" };
            vec![
                Span::new(format!("{label:<label_width$}"), Ink::Muted),
                Span::new(text, ink),
            ]
        })
        .collect()
}

fn quota_rows(row: &QuotaRow, width: usize, stale: Option<Ink>, wall_now: u64) -> Vec<Row> {
    let remaining = row.percentage.remaining();
    let exhausted = matches!(row.exhausted, Evidence::Observed { value: true, .. });
    let color = if exhausted || remaining <= 10.0 {
        ERROR
    } else if remaining <= 25.0 {
        WARNING
    } else {
        HEALTHY
    };
    let ink = stale.unwrap_or(Ink::Accent(color));
    let scope = match row.scope.as_str() {
        "codex" => "Codex".into(),
        "gemini_models" => "Gemini models".into(),
        "claude_and_gpt_models" => "Claude + GPT models".into(),
        "claude_subscription" => "Claude subscription".into(),
        "grok_shared" => "Grok shared pool".into(),
        "grok_build" => "Grok Build".into(),
        "grok_subscription" => "Grok subscription".into(),
        scope => scope.replace('_', " "),
    };
    let scope = match row.window.as_deref() {
        Some("five_hour") => format!("{scope} / 5-hour"),
        Some("seven_day") => format!("{scope} / 7-day"),
        Some(window) => format!("{scope} / {}", window.replace('_', " ")),
        None => scope,
    };
    let mut quantity = row.percentage.remaining_label();
    if exhausted {
        quantity.push_str(" (exhausted)");
    }
    let mut rows = align(
        width,
        vec![Span::new(frame::clean(&scope), Ink::Plain)],
        vec![Span::new(quantity, ink)],
    );

    let countdown = match &row.reset_at {
        Evidence::Observed { value, .. } => {
            reset::countdown(value, wall_now, reset::CountdownFormat::Compact)
        }
        _ => None,
    };
    let reset = format!("Reset {}", countdown.as_deref().unwrap_or("unknown"));
    const RESET_WIDTH: usize = "Reset in 99d 23h".len();
    let inline = width >= RESET_WIDTH + frame::INLINE_GAP + 8;
    let bar_width = if inline {
        width - RESET_WIDTH - frame::INLINE_GAP
    } else {
        width
    };
    // An unusually long countdown gets its own line without shrinking the bar.
    let reset_width = if inline && reset.len() <= RESET_WIDTH {
        RESET_WIDTH
    } else {
        width
    };
    let reset = frame::truncate(&reset, reset_width);
    let reset = format!("{reset:>reset_width$}");
    let filled = ((remaining * bar_width as f64 / 100.0).round() as usize).min(bar_width);
    let meter = match ink {
        Ink::Accent(fg) => Ink::Meter(fg),
        _ => ink,
    };
    let bar = vec![
        Span::new("━".repeat(filled), meter),
        Span::new("─".repeat(bar_width - filled), Ink::Track),
    ];
    rows.extend(align(width, bar, vec![Span::new(reset, Ink::Muted)]));
    rows
}

fn age(now: Instant, checked: Instant) -> u64 {
    now.saturating_duration_since(checked).as_secs()
}

pub(super) fn dashboard(
    providers: &[ProviderView; 4],
    now: Instant,
    interval: Duration,
    remaining: Option<Duration>,
    checking: bool,
    size: (u16, u16),
    scroll: &mut usize,
) -> io::Result<Vec<u8>> {
    let width = usize::from(size.0).saturating_sub(1);
    let height = usize::from(size.1);
    let body_height = height.saturating_sub(3);
    let title = frame::banner(width, interval.as_secs());
    let status = if width < 24 || body_height == 0 {
        "Enlarge the terminal to see providers".into()
    } else if checking {
        "Checking providers...".into()
    } else {
        remaining.map_or(String::new(), |left| {
            let seconds = left
                .as_secs()
                .saturating_add(u64::from(left.subsec_nanos() != 0));
            let checked = interval.saturating_sub(left).as_secs();
            format!("Last refresh {checked}s ago | Next in {seconds}s")
        })
    };
    let status = vec![Span::new(status, Ink::Muted)];

    let body = if width >= 24 && body_height > 0 {
        let [codex, claude, grok, antigravity] = providers;
        let panels = if width >= frame::TWO_COLUMN_WIDTH {
            [codex, antigravity, claude, grok]
        } else {
            [codex, claude, grok, antigravity]
        };
        let wall_now = crate::storage::now();
        frame::grid(&panels, width, |provider, inner| {
            provider.rows(inner, now, wall_now)
        })
    } else {
        Vec::new()
    };
    let max_scroll = body.len().saturating_sub(body_height);
    *scroll = (*scroll).min(max_scroll);
    let help = if max_scroll > 0 {
        "Up/Down scroll | q or Ctrl+C quit"
    } else {
        "q or Ctrl+C quit"
    };
    let footer = vec![Span::new(help, Ink::Muted)];
    let content = body.iter().skip(*scroll).take(body_height);
    frame::paint(
        width,
        [&title, &status]
            .into_iter()
            .chain(content)
            .chain([&footer])
            .take(height),
        std::env::var_os("NO_COLOR").is_none(),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::subscription::{Percentage, PercentageBasis, ProviderFields, status_probe};

    #[test]
    fn quota_reset_labels_align_right_without_resizing_the_bar() {
        let source = Surface::GrokBilling;
        let mut quota = QuotaRow {
            scope: "grok_shared".into(),
            window: Some("weekly".into()),
            percentage: Percentage::new(PercentageBasis::Remaining, 75.0).unwrap(),
            reset_at: Evidence::not_reported(source),
            exhausted: Evidence::not_reported(source),
            observed_at_unix: None,
        };
        for (width, expected_bar_width) in [(20, 20), (45, 28)] {
            for (timestamp, expected) in [
                (Some("1970-04-16T23:10:01Z"), "Reset in 105d 23h"),
                (Some("1970-01-04T04:05:01Z"), "Reset in 3d 4h"),
                (Some("1970-01-01T02:03:01Z"), "Reset in 2h 3m"),
                (Some("1970-01-01T00:01:01Z"), "Reset in 1m"),
                (Some("1970-01-01T00:00:01Z"), "Reset due"),
                (None, "Reset unknown"),
            ] {
                quota.reset_at = timestamp.map_or_else(
                    || Evidence::not_reported(source),
                    |value| Evidence::observed(value.into(), source),
                );
                let rows = quota_rows(&quota, width, None, 1);
                let rendered =
                    String::from_utf8(frame::paint(width, rows.iter(), false).unwrap()).unwrap();
                let (_, line) = rendered.rsplit_once('H').unwrap();
                assert!(line.ends_with(expected));
                assert_eq!(line.chars().count(), width);
                assert_eq!(
                    rendered
                        .chars()
                        .filter(|ch| matches!(ch, '━' | '─'))
                        .count(),
                    expected_bar_width
                );
            }
        }
    }

    #[test]
    fn grok_keeps_stale_values_only_during_transient_version_failures() {
        let now = Instant::now();
        let source = Surface::GrokBilling;
        let observed = ProviderFields {
            executable: Evidence::observed(true, Surface::ExecutableLookup),
            version: Evidence::observed("1.0.96".into(), Surface::GrokVersion),
            authentication: Evidence::observed(
                Authentication {
                    status: AuthenticationStatus::SignedIn,
                    mode: None,
                },
                source,
            ),
            plan: Evidence::observed("SuperGrok".into(), source),
            catalog: Evidence::unsupported(),
            quota: Evidence::observed(
                vec![QuotaRow {
                    scope: "grok_shared".into(),
                    window: Some("weekly".into()),
                    percentage: Percentage::new(PercentageBasis::Used, 25.0).unwrap(),
                    reset_at: Evidence::not_reported(source),
                    exhausted: Evidence::not_reported(source),
                    observed_at_unix: None,
                }],
                source,
            ),
        };
        let success = ProviderReport::new(
            Provider::GrokBuild,
            vec![status_probe(source, ProbeOutcome::Success, None)],
            observed.clone(),
        );
        let fail_version = |reason| {
            ProviderReport::new(
                Provider::GrokBuild,
                vec![status_probe(
                    Surface::GrokVersion,
                    ProbeOutcome::Failed,
                    Some(reason),
                )],
                ProviderFields {
                    executable: Evidence::unavailable(reason, Surface::GrokVersion),
                    version: Evidence::unavailable(reason, Surface::GrokVersion),
                    authentication: Evidence::unavailable(Reason::PrerequisiteFailed, source),
                    plan: Evidence::unavailable(Reason::PrerequisiteFailed, source),
                    quota: Evidence::unavailable(Reason::PrerequisiteFailed, source),
                    catalog: Evidence::unsupported(),
                },
            )
        };
        let render = |view: &ProviderView| {
            String::from_utf8(frame::paint(50, view.rows(50, now, 1000).iter(), false).unwrap())
                .unwrap()
        };
        let mut view = ProviderView::new(Provider::GrokBuild);
        view.checked(Some(success.clone()), now);
        for reason in [Reason::SpawnFailed, Reason::Timeout, Reason::ExitNonzero] {
            view.checked(Some(fail_version(reason)), now);
            let stale = render(&view);
            assert!(stale.contains("Stale") && stale.contains("75% remaining"));
        }
        view.checked(Some(fail_version(Reason::InvalidResponse)), now);
        assert!(!render(&view).contains("75% remaining"));
        assert!(view.authentication.last.is_none() && view.plan.last.is_none());

        view.checked(Some(success.clone()), now);
        view.checked(Some(ProviderReport::missing(Provider::GrokBuild)), now);
        assert!(view.quota.last.is_none());

        view.checked(Some(success), now);
        view.checked(Some(fail_version(Reason::Timeout)), now);
        let signed_out = ProviderReport::new(
            Provider::GrokBuild,
            vec![status_probe(source, ProbeOutcome::Success, None)],
            ProviderFields {
                authentication: Evidence::observed(
                    Authentication {
                        status: AuthenticationStatus::SignedOut,
                        mode: None,
                    },
                    source,
                ),
                plan: Evidence::not_applicable(source),
                quota: Evidence::not_applicable(source),
                ..observed
            },
        );
        view.checked(Some(signed_out), now);
        assert!(view.quota.last.is_none() && view.plan.last.is_none());
        assert!(render(&view).contains("Signed out"));
    }

    #[test]
    fn cached_claude_windows_expire_independently_between_refreshes() {
        let now = Instant::now();
        let source = Surface::ClaudeDelegateStream;
        let row = |window: &str, used, reset, observed| QuotaRow {
            scope: "claude_subscription".into(),
            window: Some(window.into()),
            percentage: Percentage::new(PercentageBasis::Used, used).unwrap(),
            reset_at: Evidence::observed(utc_timestamp(reset).unwrap(), source),
            exhausted: Evidence::not_reported(source),
            observed_at_unix: Some(observed),
        };
        let mut view = ProviderView::new(Provider::Claude);
        view.checked_at = Some(now);
        view.quota.update(
            Some(Evidence::observed(
                vec![
                    row("five_hour", 35.0, 1001, 990),
                    row("seven_day", 17.0, 1063, 980),
                ],
                source,
            )),
            now,
            false,
        );
        let render = |at| {
            String::from_utf8(frame::paint(45, view.rows(45, now, at).iter(), false).unwrap())
                .unwrap()
        };
        let first = render(1000);
        assert!(first.contains("65% remaining"));
        assert!(first.contains("Reset in 2m"));
        assert!(first.contains("Snapshot observed 10-20s ago"));
        let at_reset = render(1001);
        assert!(!at_reset.contains("65% remaining"));
        assert!(at_reset.contains("83% remaining"));
        assert!(at_reset.contains("Snapshot observed 21s ago"));
        let one_minute = render(1003);
        assert!(one_minute.contains("Reset in 1m"));
        assert!(!one_minute.contains("Reset in 2m"));
        let expired = render(1063);
        assert!(expired.contains("No windows reported"));
        assert!(!expired.contains("Snapshot observed"));
    }
}
