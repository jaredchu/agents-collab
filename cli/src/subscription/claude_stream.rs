//! Quota capture from a Claude Code print-mode stream.

use super::{
    Surface, claude,
    runner::{ProbeRunner, SystemRunner},
    snapshot_file::SnapshotFile,
    statusline::{self, Sample, Window, merge_sample},
    valid_version_token,
    watch::StopSignals,
};
use crate::storage;
use serde_json::Value;
use std::{
    collections::BTreeMap,
    env,
    fs::{File, TryLockError},
    io::{self, BufRead, Read, Seek, Write},
    path::Path,
    sync::{Arc, atomic::AtomicBool},
    time::Duration,
};

const MAX_EVENT: u64 = 16 * 1024 * 1024;

#[derive(Default)]
struct Stream {
    session: Option<String>,
    session_conflict: bool,
    version: Option<String>,
    samples: BTreeMap<Window, Sample>,
    result: Option<Vec<u8>>,
    invalid_event: bool,
    model: Option<String>,
    tools_disabled: bool,
    tool_used: bool,
    rejected: bool,
    using_credits: bool,
}

impl Stream {
    fn terminal_result(&self) -> Option<&[u8]> {
        if self.session_conflict || self.invalid_event {
            return None;
        }
        self.result.as_deref()
    }

    fn observe(&mut self, event: Value, original: &[u8], now: Duration) {
        let session = event["session_id"].as_str();
        let kind = event["type"].as_str();
        if !matches!(kind, Some("result" | "rate_limit_event")) {
            // A later turn may begin after a result. It needs its own intact
            // result before the host can treat the stream as complete.
            self.result = None;
        }
        match kind {
            Some("system") if event["subtype"].as_str() == Some("init") => {
                let accepted = session.filter(|id| {
                    !id.is_empty() && id.len() <= 128 && id.bytes().all(|b| b.is_ascii_graphic())
                });
                if accepted.is_none()
                    || self
                        .session
                        .as_deref()
                        .is_some_and(|id| Some(id) != accepted)
                {
                    self.session_conflict = true;
                } else if self.session.is_none() {
                    self.session = accepted.map(str::to_owned);
                    self.version = event["claude_code_version"]
                        .as_str()
                        .filter(|version| valid_version_token(Surface::ClaudeVersion, version))
                        .map(str::to_owned);
                    self.model = event["model"]
                        .as_str()
                        .filter(|model| supported_model(model))
                        .map(str::to_owned);
                    self.tools_disabled = event["tools"].as_array().is_some_and(Vec::is_empty);
                }
            }
            Some("rate_limit_event")
                if !self.session_conflict
                    && self.session.is_some()
                    && session == self.session.as_deref() =>
            {
                let info = &event["rate_limit_info"];
                self.using_credits |= info["isUsingOverage"].as_bool() == Some(true);
                for window in [Window::FiveHour, Window::SevenDay] {
                    let name = window.name();
                    let unified = &info["unifiedWindows"][name];
                    let recognized_single = info["rateLimitType"].as_str() == Some(name);
                    let sample = if recognized_single && info["status"].as_str() == Some("rejected")
                    {
                        // A rejected event can omit utilization. Use the reset for its window.
                        let reset = if info["resetsAt"].is_null() {
                            unified
                        } else {
                            info
                        };
                        let sample = Sample::from_rejection(window, reset, now);
                        self.rejected |= sample.is_some();
                        sample
                    } else {
                        Sample::from_utilization(window, unified, now).or_else(|| {
                            recognized_single
                                .then(|| Sample::from_utilization(window, info, now))
                                .flatten()
                        })
                    };
                    if let Some(sample) = sample {
                        merge_sample(&mut self.samples, window, sample);
                    }
                }
            }
            Some("result") => {
                if self.session.is_none() || session != self.session.as_deref() {
                    self.session_conflict = true;
                    self.result = None;
                    return;
                }
                self.result = Some(original.to_vec());
            }
            Some("assistant") => {
                self.tool_used |= event["message"]["content"]
                    .as_array()
                    .is_some_and(|blocks| {
                        blocks
                            .iter()
                            .any(|block| block["type"].as_str() == Some("tool_use"))
                    });
            }
            _ => {}
        }
    }
}

pub const DEFAULT_MODEL: &str = "claude-haiku-5-5";

pub fn refresh_model(model: &str) -> io::Result<&str> {
    match model {
        "default" | "haiku" => Ok(DEFAULT_MODEL),
        id if supported_model(id) => Ok(id),
        _ => Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "choose default or an exact Claude model ID that supports low effort",
        )),
    }
}

fn supported_model(model: &str) -> bool {
    // First-party model IDs with documented low-effort support.
    matches!(
        model,
        DEFAULT_MODEL
            | "claude-sonnet-5-5"
            | "claude-opus-5-5"
            | "claude-sonnet-5"
            | "claude-opus-5"
            | "claude-fable-5"
            | "claude-fable-5-1"
            | "claude-fable-5-2"
            | "claude-opus-4-8"
            | "claude-opus-4-7"
            | "claude-opus-4-6"
            | "claude-sonnet-4-6"
    )
}

pub(super) struct RefreshPolicy {
    pub interval: Duration,
    pub retry_delay: Duration,
}

pub(super) enum RefreshOutcome {
    Deferred(Duration),
    Updated {
        windows: String,
        delay: Duration,
        using_credits: bool,
    },
}

#[derive(Debug)]
pub(super) enum RefreshError {
    Pause(io::Error),
    Retry(io::Error),
}

impl From<io::Error> for RefreshError {
    fn from(error: io::Error) -> Self {
        Self::Pause(error)
    }
}

/// Run one manual probe with an explicit cost notice and signal handling.
pub fn refresh(path: &Path, model: &str) -> io::Result<()> {
    let model = refresh_model(model)?;
    let stop = Arc::new(AtomicBool::new(false));
    let _signals = StopSignals::register(&stop)?;
    match refresh_quota(path, model, stop, None, || {
        eprintln!(
            "Refreshing Claude quota with one {model} turn. This uses subscription allowance or available usage credits."
        )
    }) {
        Ok(RefreshOutcome::Updated {
            windows,
            using_credits,
            ..
        }) => {
            if using_credits {
                eprintln!("Claude reported usage credits for this turn.");
            }
            println!("Claude quota refreshed with {model}: {windows}");
            Ok(())
        }
        Ok(RefreshOutcome::Deferred(_)) => {
            Err(io::Error::other("another Claude quota refresh is running"))
        }
        Err(RefreshError::Pause(error) | RefreshError::Retry(error)) => Err(error),
    }
}

pub(super) fn refresh_quota(
    path: &Path,
    model: &str,
    stop: Arc<AtomicBool>,
    policy: Option<RefreshPolicy>,
    before_turn: impl FnOnce(),
) -> Result<RefreshOutcome, RefreshError> {
    let model = refresh_model(model)?;
    if claude::credential_override()
        || env::var_os("CLAUDE_CONFIG_DIR")
            .is_some_and(|value| !value.is_empty() && !Path::new(&value).is_absolute())
    {
        return Err(io::Error::other(
            "Claude refresh requires first-party subscription credentials and an absolute config directory if overridden",
        ).into());
    }
    if !path.is_absolute()
        || path
            .ancestors()
            .any(|parent| parent.join(".git").symlink_metadata().is_ok())
    {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "use an absolute private Claude snapshot path outside Git",
        )
        .into());
    }
    let file = SnapshotFile::pin(path, None)?;
    let mut lease = file.refresh_lock()?;
    match lease.try_lock() {
        Ok(()) => {}
        Err(TryLockError::WouldBlock) => {
            return Ok(RefreshOutcome::Deferred(
                policy
                    .as_ref()
                    .map_or(Duration::ZERO, |policy| policy.interval),
            ));
        }
        Err(TryLockError::Error(error)) => return Err(error.into()),
    }

    let mut runner = SystemRunner::cancellable(Arc::clone(&stop));
    let executable = runner
        .find_executable("claude")
        .and_then(|path| path.canonicalize().ok())
        .ok_or_else(|| {
            io::Error::new(io::ErrorKind::NotFound, "Claude Code executable not found")
        })?;
    let before = subscription_account(&mut runner, &executable)?;
    if let Some(policy) = policy.as_ref() {
        let now = storage::now_since_epoch();
        let delay = statusline::stream_delay(&file, &before, policy.interval, now)?
            .max(read_deadline(&mut lease)?.saturating_sub(now));
        if !delay.is_zero() {
            return Ok(RefreshOutcome::Deferred(delay));
        }
        // Persist the earliest next attempt before spending quota. This also
        // covers process termination during a request or before its result.
        write_deadline(&mut lease, policy.interval)?;
    } else {
        statusline::check_stream_target(&file, &before)?;
    }
    before_turn();

    let mut using_credits = false;
    let result = run_turn(&mut runner, &executable, model).and_then(|(stream, exit_code)| {
        using_credits = stream.using_credits;
        stream.validate_probe(model, exit_code)?;
        // Give account reverification its own budget after the model request.
        let after = subscription_account(&mut SystemRunner::cancellable(stop), &executable)?;
        if after != before {
            return Err(io::Error::other(
                "Claude account could not be reverified after the quota probe",
            )
            .into());
        }
        let now = storage::now_since_epoch();
        let delay = stream
            .samples
            .values()
            .map(|sample| sample.exhausted_delay(now))
            .max()
            .unwrap_or_default();
        let windows = stream
            .samples
            .keys()
            .map(|window| window.name())
            .collect::<Vec<_>>()
            .join(", ");
        statusline::capture_delegation(
            &file,
            &before,
            stream.version.as_deref().unwrap_or_default(),
            stream.samples,
        )
        .map_err(RefreshError::Retry)?;
        Ok(RefreshOutcome::Updated {
            windows,
            delay,
            using_credits,
        })
    });

    if let Some(policy) = policy {
        let delay = match &result {
            Ok(RefreshOutcome::Updated { delay, .. }) => policy.interval.max(*delay),
            Err(RefreshError::Retry(_)) => policy.retry_delay,
            _ => policy.interval,
        };
        if using_credits {
            write_deadline(&mut lease, delay.max(Duration::from_secs(4 * 3600)))?;
            if result.is_err() {
                return Err(io::Error::other(
                    "Claude reported usage credits and the snapshot could not be updated",
                )
                .into());
            }
        } else {
            write_deadline(&mut lease, delay)?;
        }
    }
    result
}

fn subscription_account(
    runner: &mut SystemRunner,
    executable: &Path,
) -> Result<claude::Account, RefreshError> {
    let result = runner
        .claude_command(executable, &["auth", "status", "--json"])
        .map_err(|reason| {
            RefreshError::Retry(io::Error::other(format!(
                "Claude sign-in check failed: {reason:?}"
            )))
        })?;
    claude::eligible_account(&result).ok_or_else(|| {
        io::Error::other("Claude refresh requires an eligible signed-in subscription account")
            .into()
    })
}

fn run_turn(
    runner: &mut SystemRunner,
    executable: &Path,
    model: &str,
) -> Result<(Stream, i32), RefreshError> {
    let output = runner
        .claude_command(
            executable,
            &[
                "--print",
                "--no-session-persistence",
                "--output-format",
                "stream-json",
                "--verbose",
                "--model",
                model,
                "--effort",
                "low",
                "--max-turns",
                "1",
                "--safe-mode",
                "--disable-slash-commands",
                "--strict-mcp-config",
                "--tools",
                "",
                "--system-prompt",
                "Respond with OK.",
                "--settings",
                r#"{"disableAllHooks":true,"remoteControlAtStartup":false,"fallbackModel":[]}"#,
                "--",
                "OK",
            ],
        )
        .map_err(|reason| {
            RefreshError::Retry(io::Error::other(format!(
                "Claude quota probe failed: {reason:?}"
            )))
        })?;
    let stream = read_stream(output.stdout.as_slice()).map_err(RefreshError::Retry)?;
    if output.exit_code != 0 && !stream.rejected {
        let stderr = String::from_utf8_lossy(&output.stderr);
        let terminal = stream
            .terminal_result()
            .map(String::from_utf8_lossy)
            .unwrap_or_default();
        let diagnostic = format!("{stderr} {terminal}").to_ascii_lowercase();
        if [
            "unknown option",
            "invalid effort",
            "does not support",
            "invalid model",
            "unsupported model",
            "no access to",
            "not available for",
            "model not found",
            "authentication required",
        ]
        .iter()
        .any(|message| diagnostic.contains(message))
        {
            return Err(io::Error::other(
                "Claude rejected the low-effort model or account settings",
            )
            .into());
        }
    }
    Ok((stream, output.exit_code))
}

fn read_deadline(file: &mut File) -> io::Result<Duration> {
    let mut marker = Vec::with_capacity(9);
    file.take(9).read_to_end(&mut marker)?;
    match marker.len() {
        0 => Ok(Duration::ZERO),
        8 => Ok(Duration::from_secs(u64::from_le_bytes(
            marker.try_into().unwrap(),
        ))),
        _ => Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "invalid Claude refresh schedule marker",
        )),
    }
}

fn write_deadline(file: &mut File, delay: Duration) -> io::Result<()> {
    let until = storage::now_since_epoch().saturating_add(delay);
    let rounded = until
        .as_secs()
        .saturating_add(u64::from(until.subsec_nanos() != 0));
    file.rewind()?;
    file.write_all(&rounded.to_le_bytes())?;
    file.set_len(8)?;
    file.sync_data()
}

impl Stream {
    fn validate_probe(&self, requested: &str, exit_code: i32) -> Result<(), RefreshError> {
        let result = self
            .terminal_result()
            .and_then(|bytes| storage::parse::<Value>(bytes).ok());
        let Some(result) = result else {
            return Err(RefreshError::Retry(io::Error::other(
                "Claude returned no intact result for the quota probe",
            )));
        };
        if self.session.is_some()
            && (self.model.as_deref() != Some(requested)
                || result["modelUsage"]
                    .as_object()
                    .is_some_and(|models| models.keys().any(|used| used != requested)))
        {
            return Err(
                io::Error::other("Claude reported a different model for the quota probe").into(),
            );
        }
        let turns = result["num_turns"].as_u64();
        let success = exit_code == 0
            && turns == Some(1)
            && result["subtype"].as_str() == Some("success")
            && result["is_error"].as_bool() == Some(false);
        let rejected = self.rejected
            && turns.is_some_and(|count| count <= 1)
            && result["is_error"].as_bool() == Some(true);
        if !self.tools_disabled || self.tool_used {
            return Err(io::Error::other("Claude did not honor the tool-free quota probe").into());
        }
        if !(success || rejected) || self.samples.is_empty() {
            return Err(RefreshError::Retry(io::Error::other(
                "Claude returned no usable shared quota windows",
            )));
        }
        Ok(())
    }
}

/// Drain one Claude stream and emit its last result envelope byte-for-byte.
/// The host must still check the child's exit code and terminal result.
pub fn collect(
    path: &Path,
    directory_id: Option<&str>,
    input: impl BufRead,
    mut output: impl Write,
) -> io::Result<()> {
    let snapshot = SnapshotFile::pin(path, directory_id);
    let before = claude::subscription_account(&mut SystemRunner::new());
    let stream = read_stream(input)?;
    let result = stream.terminal_result();
    let has_result = result.is_some();
    if let Some(result) = result {
        output.write_all(result)?;
        output.flush()?;
    }

    if !stream.session_conflict && !stream.invalid_event && !stream.samples.is_empty() {
        match before {
            Some(account)
                if claude::subscription_account(&mut SystemRunner::new()).as_ref()
                    == Some(&account) =>
            {
                if let Err(error) = snapshot.and_then(|file| {
                    // Keep the snapshot readable by older builds that expect a string.
                    let version = stream.version.as_deref().unwrap_or_default();
                    statusline::capture_delegation(&file, &account, version, stream.samples)
                }) {
                    let message = if error.kind() == io::ErrorKind::WouldBlock {
                        "the private Claude delegation quota snapshot is busy"
                    } else {
                        "could not update the private Claude delegation quota snapshot"
                    };
                    eprintln!("warning: {message}");
                }
            }
            _ => eprintln!(
                "warning: Claude quota capture requires the same eligible account before and after the run"
            ),
        }
    }
    if !has_result {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "Claude stream has no intact terminal result",
        ));
    }
    Ok(())
}

fn read_stream(mut input: impl BufRead) -> io::Result<Stream> {
    let mut stream = Stream::default();
    let mut line = Vec::new();
    loop {
        line.clear();
        if input
            .by_ref()
            .take(MAX_EVENT + 1)
            .read_until(b'\n', &mut line)?
            == 0
        {
            return Ok(stream);
        }
        if line.len() as u64 > MAX_EVENT {
            if !line.ends_with(b"\n") {
                input.skip_until(b'\n')?;
            }
            // An unclassified event could carry a conflicting session ID.
            stream.invalid_event = true;
            continue;
        }
        if line.iter().all(u8::is_ascii_whitespace) {
            continue;
        }
        match storage::parse::<Value>(&line) {
            Ok(event) if event.is_object() => {
                stream.observe(event, &line, storage::now_since_epoch())
            }
            _ => stream.invalid_event = true,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const INIT: &str =
        r#"{"type":"system","subtype":"init","session_id":"s","claude_code_version":"2.1.332"}"#;
    const LAST: &str =
        r#"{ "type":"result", "session_id":"s", "is_error":true, "result":" selected " }"#;

    #[test]
    fn version_metadata_does_not_gate_capture() {
        let event = format!(
            r#"{{"type":"rate_limit_event","session_id":"s","rate_limit_info":{{"rateLimitType":"five_hour","utilization":0.5,"resetsAt":{}}}}}"#,
            storage::now() + 120,
        );
        let updated = INIT.replace("2.1.332", "2.1.334");
        for (boot, version) in [
            (
                r#"{"type":"system","subtype":"init","session_id":"s"}"#.to_owned(),
                None,
            ),
            (INIT.replace("2.1.332", "not-a-version"), None),
            (format!("{INIT}\n{updated}"), Some("2.1.332")),
        ] {
            let source = format!("{boot}\n{event}\n{LAST}");
            let stream = read_stream(source.as_bytes()).unwrap();
            assert_eq!(stream.version.as_deref(), version);
            assert!(stream.samples.contains_key(&Window::FiveHour));
            assert_eq!(stream.result.as_deref(), Some(LAST.as_bytes()));
        }

        let source = format!("{INIT}\n{}\n{LAST}", event.replace("0.5", "4.2"));
        let stream = read_stream(source.as_bytes()).unwrap();
        assert!(stream.samples.is_empty());
        assert_eq!(stream.result.as_deref(), Some(LAST.as_bytes()));
    }

    #[test]
    fn missing_terminal_record_preserves_only_valid_same_session_telemetry() {
        let future = storage::now() + 120;
        let event = |session, window| {
            format!(
                r#"{{"type":"rate_limit_event","session_id":"{session}","rate_limit_info":{{"rateLimitType":"{window}","utilization":0.25,"resetsAt":{future}}}}}"#
            )
        };
        let source = format!(
            "{INIT}\n{}\n{}\n{}\n",
            event("s", "seven_day"),
            event("s", "seven_day_opus"),
            event("other", "five_hour"),
        );
        let stream = read_stream(source.as_bytes()).unwrap();
        assert!(stream.result.is_none());
        assert_eq!(
            stream.samples.keys().copied().collect::<Vec<_>>(),
            vec![Window::SevenDay]
        );
    }

    #[test]
    fn a_rejection_needs_a_known_window_and_a_valid_reset() {
        let now = storage::now_since_epoch();
        let future = now.as_secs() + 120;
        for (session, info, expected) in [
            (
                "s",
                serde_json::json!({"status":"rejected", "rateLimitType":"seven_day",
                                  "unifiedWindows":{"seven_day":{"resetsAt":future}}}),
                Some(Window::SevenDay),
            ),
            (
                "s",
                serde_json::json!({"status":"rejected", "rateLimitType":"overage", "resetsAt":future}),
                None,
            ),
            (
                "s",
                serde_json::json!({"status":"rejected", "rateLimitType":"five_hour", "resetsAt":now.as_secs()}),
                None,
            ),
            (
                "s",
                serde_json::json!({"status":"rejected", "rateLimitType":"five_hour"}),
                None,
            ),
            (
                "other",
                serde_json::json!({"status":"rejected", "rateLimitType":"five_hour", "resetsAt":future}),
                None,
            ),
        ] {
            let mut stream = Stream::default();
            stream.observe(serde_json::from_str(INIT).unwrap(), INIT.as_bytes(), now);
            stream.observe(
                serde_json::json!({"type":"rate_limit_event", "session_id":session, "rate_limit_info":info}),
                b"",
                now,
            );
            assert!(stream.samples.keys().copied().eq(expected));
        }
    }

    #[test]
    fn unfinished_turn_or_foreign_result_cannot_reuse_an_earlier_result() {
        for tail in [
            r#"{"type":"assistant","session_id":"s","message":{}}"#,
            r#"{"type":"result","session_id":"other","result":"foreign"}"#,
        ] {
            let source = format!("{INIT}\n{LAST}\n{tail}\n");
            let stream = read_stream(source.as_bytes()).unwrap();
            assert!(stream.result.is_none());
        }
        let after = r#"{"type":"rate_limit_event","session_id":"s","rate_limit_info":{"status":"allowed"}}"#;
        let source = format!("{INIT}\n{LAST}\n{after}\n");
        let stream = read_stream(source.as_bytes()).unwrap();
        assert_eq!(
            stream.result.as_deref(),
            Some(format!("{LAST}\n").as_bytes())
        );
    }
}
