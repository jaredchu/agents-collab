use super::*;
use crate::subscription::{
    Report,
    runner::{AgyAccount, RpcSession},
};
use serde_json::{Value, json};
use std::path::{Path, PathBuf};

fn fixture_executable() -> PathBuf {
    std::env::current_exe().unwrap().canonicalize().unwrap()
}

#[derive(Default)]
struct Fixture {
    version: Option<Result<CommandOutput, Reason>>,
    usage: Option<Result<CommandOutput, Reason>>,
    account: Option<Result<Option<AgyAccount>, Reason>>,
}

impl ProbeRunner for Fixture {
    fn find_executable(&self, name: &str) -> Option<PathBuf> {
        assert_eq!(name, "agy");
        self.version.is_some().then(fixture_executable)
    }

    fn one_shot(&mut self, executable: &Path, args: &[&str]) -> Result<CommandOutput, Reason> {
        assert_eq!(executable, fixture_executable());
        match args {
            ["--version"] => self.version.take().unwrap(),
            ["--disable-slash-commands=false", "--print", "/usage"] => {
                assert!(self.version.is_none());
                self.usage.take().unwrap()
            }
            _ => panic!("unexpected command"),
        }
    }

    fn rpc(
        &mut self,
        _executable: &Path,
        _args: &[&str],
    ) -> Result<Box<dyn RpcSession + '_>, Reason> {
        panic!("Antigravity quota uses only one-shot commands");
    }

    fn agy_account(&mut self, executable: &Path) -> Result<Option<AgyAccount>, Reason> {
        assert_eq!(executable, fixture_executable());
        assert!(self.version.is_none() && self.usage.is_none());
        self.account.take().expect("unexpected account probe")
    }
}

fn output(stdout: &str, exit_code: i32) -> CommandOutput {
    CommandOutput {
        stdout: stdout.as_bytes().to_vec(),
        stderr: b"private-diagnostic-sentinel".to_vec(),
        exit_code,
    }
}

fn run(usage: Result<CommandOutput, Reason>, gemini_only: bool) -> ProviderReport {
    let mut fixture = Fixture {
        version: Some(Ok(output("1.5.20\n", 0))),
        usage: Some(usage),
        account: None,
    };
    let report = probe(&mut fixture, gemini_only);
    assert!(fixture.version.is_none() && fixture.usage.is_none());
    report
}

fn report(stdout: &str) -> Value {
    serde_json::to_value(run(Ok(output(stdout, 0)), true)).unwrap()
}

#[test]
fn missing_binary_never_calls_a_command() {
    let report = serde_json::to_value(probe(&mut Fixture::default(), false)).unwrap();
    assert_eq!(
        report,
        serde_json::to_value(ProviderReport::missing(Provider::Antigravity)).unwrap()
    );
}

#[test]
fn unverified_usage_versions_skip_the_print_command() {
    for version in [
        Ok(output("1.5.19\n", 0)),
        Ok(output("1.5.22\n", 0)),
        Ok(output("unexpected version", 0)),
        Err(Reason::Timeout),
    ] {
        let mut fixture = Fixture {
            version: Some(version),
            usage: None,
            account: None,
        };
        let report = serde_json::to_value(probe(&mut fixture, false)).unwrap();
        assert_eq!(report["outcome"], "unavailable");
        assert_eq!(report["probes"][1]["outcome"], "skipped");
        assert_eq!(report["quota"]["reason"], "prerequisite_failed");
    }
}

#[test]
fn account_observation_and_quota_are_independent() {
    const QUOTA: &str = "Gemini Models\tWeekly Limit Remaining\t75%\t2030-01-02T00:00:00Z\n";
    for (observation, authentication, plan) in [
        (
            Ok(Some(serde_json::from_value(json!({"plan":"Pro"})).unwrap())),
            json!({"state":"observed","source":"agy.status_line","value":{"status":"signed_in"}}),
            json!({"state":"observed","source":"agy.status_line","value":"Google AI Pro"}),
        ),
        (
            Ok(None),
            json!({"state":"unknown","reason":"not_reported","source":"agy.status_line"}),
            json!({"state":"unknown","reason":"not_reported","source":"agy.status_line"}),
        ),
        (
            Err(Reason::Timeout),
            json!({"state":"unavailable","reason":"timeout","source":"agy.status_line"}),
            json!({"state":"unavailable","reason":"timeout","source":"agy.status_line"}),
        ),
    ] {
        let mut fixture = Fixture {
            version: Some(Ok(output("1.5.21", 0))),
            usage: Some(Ok(output(QUOTA, 0))),
            account: Some(observation),
        };
        let report = serde_json::to_value(probe_with_account(&mut fixture, true, true)).unwrap();
        assert!(fixture.account.is_none());
        assert_eq!(report["authentication"], authentication);
        assert_eq!(report["plan"], plan);
        assert_eq!(report["quota"]["state"], "observed");
        assert_eq!(report["quota"]["source"], "agy.usage");
        assert_eq!(report["outcome"], "complete");
    }
}

#[test]
fn quota_preserves_only_gemini_windows_with_independent_reset_evidence() {
    let report = report(concat!(
        "Gemini Models\tWeekly Limit Remaining\t0%\t2030-01-02T05:04:03.001+00:00\n",
        "Gemini Models\tFive Hour Limit Remaining\t83.5%\t1970-01-01T00:00:00Z\n",
        "Claude and GPT models\tWeekly Limit Remaining\t100%\t2030-01-02T05:04:03.001+00:00\n",
        "Claude and GPT models\tFive Hour Limit Remaining\tinvalid-percentage\n",
    ));
    assert_eq!(report["outcome"], "complete");
    assert_eq!(report["version"]["value"], "1.5.20");
    assert_eq!(report["catalog"]["state"], "unsupported");
    for name in ["authentication", "plan"] {
        assert_eq!(
            report[name],
            json!({"state":"unknown","reason":"not_reported","source":"agy.usage"})
        );
    }
    let rows = report["quota"]["value"].as_array().unwrap();
    assert_eq!(rows.len(), 2);
    assert!(rows.iter().all(|row| row["scope"] == "gemini_models"));
    assert!(
        rows.iter()
            .all(|row| row["percentage"]["basis"] == "remaining")
    );
    assert!(
        rows.iter()
            .all(|row| row["exhausted"]["state"] == "unknown")
    );
    let row = |window| rows.iter().find(|r| r["window"] == window).unwrap();
    assert_eq!(row("weekly")["percentage"]["value"].as_f64(), Some(0.0));
    assert_eq!(row("five_hour")["reset_at"]["reason"], "invalid_reset");
    assert_eq!(
        row("weekly")["reset_at"]["value"],
        "2030-01-02T05:04:03.001Z"
    );
}

#[test]
fn default_reports_both_groups_without_merging_their_windows() {
    let report = serde_json::to_value(run(
        Ok(output(
            concat!(
                "Gemini Models\tWeekly Limit Remaining\t80%\n",
                "Claude and GPT models\tWeekly Limit Remaining\t25%\n",
            ),
            0,
        )),
        false,
    ))
    .unwrap();
    assert_eq!(report["outcome"], "complete");
    let rows = report["quota"]["value"].as_array().unwrap();
    assert_eq!(rows.len(), 2);
    assert_eq!(rows[0]["scope"], "claude_and_gpt_models");
    assert_eq!(rows[0]["percentage"]["value"], 25.0);
    assert_eq!(rows[1]["scope"], "gemini_models");
    assert_eq!(rows[1]["percentage"]["value"], 80.0);
}

#[test]
fn mixed_malformed_rows_keep_valid_siblings_in_both_formats() {
    let agy = run(
        Ok(output(
            concat!(
                "Gemini Models\tWeekly Limit Remaining\t25%\tprivate-timestamp\n",
                "Gemini Models\tFive Hour Limit Remaining\t130%\t2030-01-02T00:00:00Z\n",
                "private-user@example.invalid\tWeekly Limit Remaining\t25%\t2030-01-02T00:00:00Z\n",
            ),
            0,
        )),
        true,
    );
    let report = Report::from_providers([
        ProviderReport::missing(Provider::Codex),
        ProviderReport::missing(Provider::Claude),
        ProviderReport::missing(Provider::Cursor),
        agy,
    ])
    .unwrap();
    let json = report.json();
    let provider = &json["data"]["providers"][3];
    assert_eq!(provider["outcome"], "partial");
    assert_eq!(provider["probes"][1]["outcome"], "partial");
    assert_eq!(provider["probes"][1]["reason"], "invalid_response");
    assert_eq!(provider["quota"]["value"].as_array().unwrap().len(), 1);
    assert_eq!(
        provider["quota"]["value"][0]["reset_at"]["reason"],
        "invalid_reset"
    );
    assert_eq!(provider["plan"]["state"], "unknown");
    for text in [json.to_string(), report.human()] {
        for private in [
            "private-timestamp",
            "private-user@example.invalid",
            "private-diagnostic-sentinel",
        ] {
            assert!(!text.contains(private));
        }
    }
}

#[test]
fn mismatched_duplicates_leave_only_independent_rows() {
    let report = report(concat!(
        "Gemini Models\tWeekly Limit Remaining\t25%\t2030-01-02T00:00:00Z\n",
        "Gemini Models\tWeekly Limit Remaining\t26%\t2030-01-02T00:00:00Z\n",
        "Gemini Models\tFive Hour Limit Remaining\t50%\t\n",
        "Claude and GPT models\tWeekly Limit Remaining\t50%\t2030-01-02T00:00:00Z\n",
    ));
    assert_eq!(report["outcome"], "partial");
    let rows = report["quota"]["value"].as_array().unwrap();
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0]["scope"], "gemini_models");
    assert_eq!(rows[0]["window"], "five_hour");
    assert_eq!(rows[0]["reset_at"]["reason"], "not_reported");
}

#[test]
fn no_rows_and_unusable_responses_have_distinct_outcomes() {
    for input in [
        "\n",
        "Claude and GPT models\tWeekly Limit Remaining\t50%\t2030-01-02T00:00:00Z\n",
    ] {
        let missing = report(input);
        assert_eq!(missing["outcome"], "complete");
        assert_eq!(missing["quota"]["reason"], "not_reported");
    }
    for input in [
        "Gemini Models\tWeekly Limit Remaining\tNaN%",
        "Gemini Models\tWeekly Limit Remaining",
        "Quota unavailable: personal-diagnostics",
    ] {
        let failed = report(input);
        assert_eq!(failed["outcome"], "unavailable");
        assert_eq!(failed["quota"]["reason"], "invalid_response");
        assert_eq!(failed["probes"][1]["outcome"], "failed");
    }
}

#[test]
fn usage_failure_leaves_version_and_sanitized_failure_evidence() {
    for (result, reason) in [
        (Err(Reason::Timeout), "timeout"),
        (Ok(output("private-provider-error", 3)), "exit_nonzero"),
    ] {
        let report = serde_json::to_value(run(result, false)).unwrap();
        assert_eq!(report["version"]["value"], "1.5.20");
        assert_eq!(report["outcome"], "unavailable");
        for field in ["authentication", "plan", "quota"] {
            assert_eq!(
                report[field],
                json!({"state":"unavailable","reason":reason,"source":"agy.usage"})
            );
        }
        assert!(!report.to_string().contains("private-provider-error"));
    }
}

#[test]
fn reset_parser_checks_calendar_and_epoch() {
    for invalid in [
        "1970-01-01T00:00:00.000Z",
        "2030-02-29T12:10:00Z",
        "2030-01-02T24:00:00Z",
        "2030-01-02T00:63:00Z",
        "2030-13-02T00:00:00Z",
        "2030-01-02T00:00:00.abcZ",
        "2030-01-02T00:00:00.1111111111Z",
        "2030-01-02T00:00:00",
    ] {
        assert_eq!(utc_reset(invalid), None, "{invalid}");
    }
    assert_eq!(
        utc_reset("2032-02-29T00:00:00Z").as_deref(),
        Some("2032-02-29T00:00:00Z")
    );
}
