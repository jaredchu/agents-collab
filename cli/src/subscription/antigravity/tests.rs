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
    help: Option<Result<CommandOutput, Reason>>,
    usage_help: Option<Result<CommandOutput, Reason>>,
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
            ["--help"] => {
                assert!(self.version.is_some());
                self.help.take().unwrap()
            }
            ["usage", "--help"] => {
                assert!(self.version.is_some() && self.help.is_none());
                self.usage_help.take().unwrap()
            }
            ["usage", "--json"] => {
                assert!(self.version.is_some() && self.help.is_none() && self.usage_help.is_none());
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
        assert!(self.version.is_some() && self.usage.is_none());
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

const TOP_HELP: &str = "Available subcommands:\n  usage   Show account quota usage\n";
const USAGE_HELP: &str = "Usage: agy usage [flags]\n\nFlags:\n  --json   Output JSON\n";

fn capable_fixture(usage: Result<CommandOutput, Reason>) -> Fixture {
    Fixture {
        version: Some(Ok(output("1.5.99\n", 0))),
        help: Some(Ok(output(TOP_HELP, 0))),
        usage_help: Some(Ok(output(USAGE_HELP, 0))),
        usage: Some(usage),
        ..Fixture::default()
    }
}

fn run(usage: Result<CommandOutput, Reason>, gemini_only: bool) -> ProviderReport {
    let mut fixture = capable_fixture(usage);
    let report = probe(&mut fixture, gemini_only);
    assert!(fixture.version.is_none() && fixture.usage.is_none());
    report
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
fn usage_is_skipped_without_advertised_subcommand_and_json_support() {
    for (version, help, usage_help) in [
        (
            Ok(output("1.5.21\n", 0)),
            Some(Ok(output(
                "  --usage    Show usage\nAvailable subcommands:\n  models  List available models\n",
                0,
            ))),
            None,
        ),
        (
            Ok(output("1.5.99\n", 0)),
            Some(Ok(output(TOP_HELP, 0))),
            Some(Ok(output(
                "Usage: agy usage [flags]\nFlags:\n  --json-schema  Require a schema\n",
                0,
            ))),
        ),
        (
            Ok(output("1.5.99\n", 0)),
            Some(Ok(output(TOP_HELP, 0))),
            Some(Ok(output(
                "Usage: agy [flags]\nFlags:\n  --json  Output JSON\n",
                0,
            ))),
        ),
    ] {
        let mut fixture = Fixture {
            version: Some(version),
            help,
            usage_help,
            ..Fixture::default()
        };
        let report = serde_json::to_value(probe(&mut fixture, false)).unwrap();
        assert!(fixture.help.is_none() && fixture.usage_help.is_none());
        assert_eq!(report["outcome"], "unavailable");
        assert_eq!(report["probes"][1]["outcome"], "skipped");
        assert_eq!(report["quota"]["reason"], "prerequisite_failed");
    }
}

fn json_usage(buckets: Value) -> Value {
    json!({
        "status":"SUCCESS", "num_turns":0,
        "response":"private-diagnostic-sentinel",
        "command":{"name":"usage","data":{"groups":[{"buckets":buckets}]}}
    })
}

fn json_report(usage: Value, gemini_only: bool) -> Value {
    serde_json::to_value(run(Ok(output(&usage.to_string(), 0)), gemini_only)).unwrap()
}

#[test]
fn advertised_json_usage_works_with_unavailable_version() {
    let usage = json_usage(json!([
        {"id":"gemini-weekly","window":"weekly","remaining_fraction":0.75}
    ]))
    .to_string();
    for (version, reason) in [
        (Ok(output("unexpected version", 0)), "invalid_response"),
        (Ok(output("", 1)), "exit_nonzero"),
        (Err(Reason::Timeout), "timeout"),
    ] {
        let mut fixture = capable_fixture(Ok(output(&usage, 0)));
        fixture.version = Some(version);
        let report = serde_json::to_value(probe(&mut fixture, false)).unwrap();
        assert_eq!(report["version"]["reason"], reason);
        assert_eq!(report["outcome"], "complete");
        assert_eq!(report["quota"]["value"][0]["percentage"]["value"], 75.0);
    }
}

#[test]
fn advertised_json_usage_preserves_valid_quota_across_versions() {
    let usage = json_usage(json!([
        {"id":"gemini-weekly","window":"weekly","remaining_fraction":0.875,"reset_time":"2030-01-02T00:00:00Z"},
        {"id":"gemini-5h","window":"5h","remaining_fraction":0,"reset_time":"1970-01-01T00:00:00Z"},
        {"id":"3p-weekly","window":"weekly","remaining_fraction":1,"reset_time":null},
        {"id":"3p-5h","window":"5h","remaining_fraction":1.5}
    ]));
    let all = json_report(usage.clone(), false);
    assert_eq!(all["outcome"], "partial");
    assert_eq!(all["probes"][1]["reason"], "invalid_response");
    assert_eq!(all["quota"]["value"].as_array().unwrap().len(), 3);
    assert_eq!(all["quota"]["value"][0]["scope"], "claude_and_gpt_models");
    assert_eq!(
        all["quota"]["value"][0]["reset_at"]["reason"],
        "not_reported"
    );
    assert!(!all.to_string().contains("private-diagnostic-sentinel"));

    let gemini = json_report(usage, true);
    assert_eq!(gemini["outcome"], "complete");
    let rows = gemini["quota"]["value"].as_array().unwrap();
    assert_eq!(rows.len(), 2);
    assert_eq!(rows[0]["percentage"]["value"], 0.0);
    assert_eq!(rows[0]["reset_at"]["reason"], "invalid_reset");
    assert_eq!(
        rows[1]["percentage"],
        json!({"basis":"remaining","value":87.5})
    );
    assert_eq!(rows[1]["reset_at"]["value"], "2030-01-02T00:00:00Z");
}

#[test]
fn json_usage_requires_a_successful_cli_quota_response_without_a_model_turn() {
    let mut report =
        json_usage(json!([{"id":"gemini-weekly","window":"weekly","remaining_fraction":0.5}]));
    report["conversation_id"] = json!("");
    for (pointer, invalid, expected_reason) in [
        ("/status", json!("ERROR"), "invalid_response"),
        ("/num_turns", json!(null), "invalid_response"),
        ("/num_turns", json!(1), "unexpected_model_activity"),
        (
            "/conversation_id",
            json!("private-conversation"),
            "unexpected_model_activity",
        ),
        ("/command/name", json!("other"), "invalid_response"),
        ("/command/data/groups", json!(null), "invalid_response"),
    ] {
        let mut usage = report.clone();
        *usage.pointer_mut(pointer).unwrap() = invalid;
        let report = json_report(usage, false);
        assert_eq!(report["outcome"], "unavailable");
        assert_eq!(report["quota"]["reason"], expected_reason);
        assert!(!report.to_string().contains("private-conversation"));
    }
}

#[test]
fn account_observation_and_quota_are_independent() {
    let quota =
        json_usage(json!([{"id":"gemini-weekly","window":"weekly","remaining_fraction":0.75}]))
            .to_string();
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
        let mut fixture = capable_fixture(Ok(output(&quota, 0)));
        fixture.account = Some(observation);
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
    let report = json_report(
        json_usage(json!([
            {"id":"gemini-weekly","window":"weekly","remaining_fraction":0,"reset_time":"2030-01-02T05:04:03.001+00:00"},
            {"id":"gemini-5h","window":"5h","remaining_fraction":0.835,"reset_time":"1970-01-01T00:00:00Z"},
            {"id":"3p-weekly","window":"weekly","remaining_fraction":1},
            {"id":"3p-5h","window":"5h","remaining_fraction":"invalid"}
        ])),
        true,
    );
    assert_eq!(report["outcome"], "complete");
    assert_eq!(report["version"]["value"], "1.5.99");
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
    let report = json_report(
        json_usage(json!([
            {"id":"gemini-weekly","window":"weekly","remaining_fraction":0.8},
            {"id":"3p-weekly","window":"weekly","remaining_fraction":0.25}
        ])),
        false,
    );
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
    let usage = json_usage(json!([
        {"id":"gemini-weekly","window":"weekly","remaining_fraction":0.25,"reset_time":"private-timestamp"},
        {"id":"gemini-5h","window":"5h","remaining_fraction":1.3},
        {"id":"private-user@example.invalid","window":"weekly","remaining_fraction":0.25}
    ]));
    let agy = run(Ok(output(&usage.to_string(), 0)), true);
    let report = Report::from_providers([
        ProviderReport::missing(Provider::Codex),
        ProviderReport::missing(Provider::Claude),
        ProviderReport::missing(Provider::GrokBuild),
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
    let report = json_report(
        json_usage(json!([
            {"id":"gemini-weekly","window":"weekly","remaining_fraction":0.25},
            {"id":"gemini-weekly","window":"weekly","remaining_fraction":0.26},
            {"id":"gemini-5h","window":"5h","remaining_fraction":0.5},
            {"id":"3p-weekly","window":"weekly","remaining_fraction":0.5}
        ])),
        true,
    );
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
        json!([]),
        json!([{"id":"3p-weekly","window":"weekly","remaining_fraction":0.5}]),
    ] {
        let missing = json_report(json_usage(input), true);
        assert_eq!(missing["outcome"], "complete");
        assert_eq!(missing["quota"]["reason"], "not_reported");
    }
    for input in [
        json!([{"id":"gemini-weekly","window":"weekly","remaining_fraction":"NaN"}]),
        json!([{"id":"gemini-weekly","window":"weekly"}]),
        json!([{"id":"gemini-weekly","window":"5h","remaining_fraction":0.5}]),
    ] {
        let failed = json_report(json_usage(input), true);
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
        assert_eq!(report["version"]["value"], "1.5.99");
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
