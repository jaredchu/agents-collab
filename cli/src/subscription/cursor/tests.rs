use super::*;
use crate::subscription::{Report, runner::RpcSession};
use serde_json::json;
use std::{
    collections::VecDeque,
    path::{Path, PathBuf},
};

struct Step(&'static [&'static str], Result<CommandOutput, Reason>);

struct Fixture {
    executable: Option<PathBuf>,
    steps: VecDeque<Step>,
}

impl ProbeRunner for Fixture {
    fn find_executable(&self, name: &str) -> Option<PathBuf> {
        assert_eq!(name, "agent");
        self.executable.clone()
    }

    fn one_shot(&mut self, executable: &Path, args: &[&str]) -> Result<CommandOutput, Reason> {
        assert_eq!(Some(executable), self.executable.as_deref());
        let Step(expected, output) = self.steps.pop_front().expect("unexpected command");
        assert_eq!(args, expected);
        output
    }

    fn rpc(
        &mut self,
        _executable: &Path,
        _args: &[&str],
    ) -> Result<Box<dyn RpcSession + '_>, Reason> {
        panic!("Cursor status uses only one-shot commands");
    }
}

fn output(args: &'static [&'static str], stdout: &str, exit_code: i32) -> Step {
    Step(
        args,
        Ok(CommandOutput {
            stdout: stdout.as_bytes().to_vec(),
            stderr: b"private-stderr-sentinel".to_vec(),
            exit_code,
        }),
    )
}

fn version() -> Step {
    output(&["--version"], "2026.11.22-e9042b2\n", 0)
}

fn status(response: Value) -> Step {
    output(&["status", "--format", "json"], &response.to_string(), 0)
}

fn about(response: Value) -> Step {
    output(&["about", "--format", "json"], &response.to_string(), 0)
}

fn run(steps: impl IntoIterator<Item = Step>) -> ProviderReport {
    let directory = tempfile::tempdir().unwrap();
    let executable = directory.path().join("agent");
    std::fs::write(&executable, b"").unwrap();
    let mut fixture = Fixture {
        executable: Some(executable.canonicalize().unwrap()),
        steps: steps.into_iter().collect(),
    };
    let report = probe(&mut fixture);
    assert!(fixture.steps.is_empty());
    report
}

fn report(steps: impl IntoIterator<Item = Step>) -> Value {
    serde_json::to_value(run(steps)).unwrap()
}

#[test]
fn missing_binary_does_not_run_commands() {
    let mut fixture = Fixture {
        executable: None,
        steps: VecDeque::new(),
    };
    let report = serde_json::to_value(probe(&mut fixture)).unwrap();
    assert_eq!(
        report,
        serde_json::to_value(ProviderReport::missing(Provider::Cursor)).unwrap()
    );
}

#[test]
fn version_probe_failure_prevents_cursor_specific_commands() {
    for (step, reason) in [
        (
            output(&["--version"], "unrecognized CLI 1.0.0\n", 0),
            "invalid_response",
        ),
        (
            output(&["--version"], "2026.11.22-e9042b2\n", 1),
            "exit_nonzero",
        ),
        (Step(&["--version"], Err(Reason::Timeout)), "timeout"),
    ] {
        let report = report([step]);
        assert_eq!(report["outcome"], "unavailable");
        assert_eq!(report["version"]["reason"], reason);
        assert_eq!(report["executable"]["reason"], reason);
        for field in ["authentication", "plan", "catalog"] {
            assert_eq!(report[field]["reason"], "prerequisite_failed");
        }
        assert_eq!(report["probes"].as_array().unwrap().len(), 1);
    }
}

#[test]
fn confirmed_sign_out_skips_plan_and_catalog() {
    let report = report([
        version(),
        status(json!({
            "status":"unauthenticated","isAuthenticated":false,
            "hasAccessToken":false,"hasRefreshToken":false
        })),
    ]);
    assert_eq!(report["outcome"], "complete");
    assert_eq!(
        report["authentication"]["value"],
        json!({"status":"signed_out"})
    );
    for (field, source) in [("plan", "cursor.about"), ("catalog", "cursor.models")] {
        assert_eq!(
            report[field],
            json!({
                "state":"unknown","reason":"not_applicable","source":source
            })
        );
    }
    for probe in report["probes"].as_array().unwrap().iter().skip(2) {
        assert_eq!(probe["outcome"], "skipped");
        assert_eq!(probe["reason"], "not_applicable");
    }
}

#[test]
fn structured_checks_keep_public_fields_and_catalog_ids_only() {
    let cursor = run([
        version(),
        status(json!({
            "status":"authenticated","isAuthenticated":true,
            "userInfo":{"email":"private@example.invalid","userId":12345678}
        })),
        about(json!({
            "subscriptionTier":" Plus ", "userEmail":"private@example.invalid",
            "terminalProgram":"private-terminal", "lastRequestId":"secret-request"
        })),
        output(
            &["models"],
            "
Available models
\tgrok-4.7-medium - local-label-one
\tcomposer-2.5 - local-label-two
\tclaude-opus-4-8[context=1m,effort=high,fast=false] - local-label-three
\tcomposer-2.5 - a duplicate display label
\tprivate@example.invalid - private catalog alias
\t832946107 - private numeric alias
\tgrok-4.7[context=PrivateWorkspaceValue] - private option value
\tgrok-4.7[private-option-key=high] - private option key
\t832946107 - a duplicate private alias

Tip: Use --model to select the model.
",
            0,
        ),
    ]);
    let report = Report::from_providers([
        ProviderReport::missing(Provider::Codex),
        ProviderReport::missing(Provider::Claude),
        cursor,
        ProviderReport::missing(Provider::Antigravity),
    ])
    .unwrap();
    let json = report.json();
    let cursor = &json["data"]["providers"][2];
    assert_eq!(cursor["outcome"], "complete");
    assert_eq!(
        cursor["authentication"]["value"],
        json!({"status":"signed_in","mode":"cursor_account"})
    );
    assert_eq!(cursor["version"]["value"], "2026.11.22-e9042b2");
    assert_eq!(cursor["plan"]["value"], "plus");
    assert_eq!(
        cursor["catalog"]["value"],
        json!([
            "claude-opus-4-8[context=1m,effort=high,fast=false]",
            "composer-2.5",
            "grok-4.7-medium",
            "unrecognized_model_1",
            "unrecognized_model_2",
            "unrecognized_model_3",
            "unrecognized_model_4"
        ])
    );
    assert_eq!(cursor["quota"]["state"], "unsupported");
    for output in [json.to_string(), report.human()] {
        for private in [
            "private@example.invalid",
            "12345678",
            "private-terminal",
            "secret-request",
            "local-label-one",
            "private-stderr-sentinel",
            "Use --model",
            "832946107",
            "PrivateWorkspaceValue",
            "private-option-key",
        ] {
            assert!(!output.contains(private));
        }
    }
}

#[test]
fn authentication_failure_still_collects_independent_plan_and_models() {
    let report = report([
        version(),
        status(json!({"status":"error","isAuthenticated":false,"message":"unusable response"})),
        about(json!({"subscriptionTier":"Pro+"})),
        output(
            &["models"],
            "Available models\ncomposer-2.5 - Composer 2.5\n",
            0,
        ),
    ]);
    assert_eq!(report["outcome"], "partial");
    assert_eq!(report["authentication"]["reason"], "invalid_response");
    assert_eq!(report["plan"]["value"], "pro_plus");
    assert_eq!(report["catalog"]["value"], json!(["composer-2.5"]));
}

#[test]
fn keeps_confirmed_status_and_catalog_when_plan_probe_fails() {
    let report = report([
        version(),
        status(json!({"status":"authenticated","isAuthenticated":true})),
        Step(&["about", "--format", "json"], Err(Reason::Timeout)),
        output(
            &["models"],
            "Available models\ncomposer-2.5 - Composer 2.5\n",
            0,
        ),
    ]);
    assert_eq!(report["outcome"], "partial");
    assert_eq!(
        report["authentication"]["value"],
        json!({"status":"signed_in"})
    );
    assert_eq!(report["plan"]["reason"], "timeout");
    assert_eq!(report["catalog"]["value"], json!(["composer-2.5"]));
}

#[test]
fn absent_catalog_differs_from_explicit_empty_and_malformed_catalog() {
    for (catalog_output, expected, reason) in [
        ("", "unknown", Some("not_reported")),
        ("Available models\n", "unknown", Some("not_reported")),
        ("No models available.\n", "observed", None),
        (
            "Available models\nrow without a delimiter\n",
            "unavailable",
            Some("invalid_response"),
        ),
        (
            "Available models\n - example\n",
            "unavailable",
            Some("invalid_response"),
        ),
        ("Unexpected output", "unavailable", Some("invalid_response")),
    ] {
        let report = report([
            version(),
            status(json!({"status":"authenticated","isAuthenticated":true})),
            about(json!({"subscriptionTier":"mystery-tier"})),
            output(&["models"], catalog_output, 0),
        ]);
        assert_eq!(report["plan"]["reason"], "not_reported");
        assert_eq!(report["catalog"]["state"], expected);
        assert_eq!(report["catalog"]["reason"].as_str(), reason);
        if expected == "observed" {
            assert_eq!(report["catalog"]["value"], json!([]));
        }
        assert!(!report.to_string().contains("private@example.invalid"));
    }
}

#[test]
fn malformed_payload_and_nonzero_exit_leave_failure_provenance() {
    let report = report([
        version(),
        output(
            &["status", "--format", "json"],
            r#"{"status":"unauthenticated","isAuthenticated":true}"#,
            0,
        ),
        output(&["about", "--format", "json"], "[]", 0),
        output(
            &["models"],
            "Available models\ncomposer-2.5 - Composer 2.5\n",
            3,
        ),
    ]);
    assert_eq!(report["outcome"], "unavailable");
    assert_eq!(report["authentication"]["reason"], "invalid_response");
    assert_eq!(report["plan"]["reason"], "invalid_response");
    assert_eq!(report["catalog"]["reason"], "exit_nonzero");
    assert_eq!(report["probes"][3]["exit_code"], 3);
}
