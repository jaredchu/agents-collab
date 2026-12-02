//! Opt-in quota capture from a normal Claude Code print-mode stream.

use super::{
    Surface, claude,
    runner::SystemRunner,
    snapshot_file::SnapshotFile,
    statusline::{self, Sample, Window, merge_sample},
    valid_version_token,
};
use crate::storage;
use serde_json::Value;
use std::{
    collections::BTreeMap,
    io::{self, BufRead, Read, Write},
    path::Path,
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
                }
            }
            Some("rate_limit_event")
                if !self.session_conflict
                    && self.session.is_some()
                    && session == self.session.as_deref() =>
            {
                let info = &event["rate_limit_info"];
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
                        Sample::from_rejection(window, reset, now)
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
            _ => {}
        }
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
