use super::*;
use std::{collections::VecDeque, path::PathBuf};

const BIN: &str = "/fixture/bin/codex";

enum Step {
    Command(&'static [&'static str], Result<CommandOutput, Reason>),
    Open,
    Request(&'static str, Option<Value>, Result<Value, Reason>),
    Notify,
    Finish(Result<(), Reason>),
}

struct Fixture {
    found: bool,
    steps: VecDeque<Step>,
}

impl ProbeRunner for Fixture {
    fn find_executable(&self, name: &str) -> Option<PathBuf> {
        assert_eq!(name, "codex");
        self.found.then(|| PathBuf::from(BIN))
    }

    fn one_shot(&mut self, path: &Path, args: &[&str]) -> Result<CommandOutput, Reason> {
        assert_eq!(path, Path::new(BIN));
        let Some(Step::Command(expected, result)) = self.steps.pop_front() else {
            panic!("unexpected command");
        };
        assert_eq!(args, expected);
        result
    }

    fn rpc(&mut self, path: &Path, args: &[&str]) -> Result<Box<dyn RpcSession + '_>, Reason> {
        assert_eq!(path, Path::new(BIN));
        assert_eq!(args, ["app-server", "--listen", "stdio://"]);
        assert!(matches!(self.steps.pop_front(), Some(Step::Open)));
        Ok(Box::new(Session(&mut self.steps)))
    }
}

struct Session<'a>(&'a mut VecDeque<Step>);

impl RpcSession for Session<'_> {
    fn notify(&mut self, method: &str, params: Option<Value>) -> Result<(), Reason> {
        assert_eq!(method, "initialized");
        assert!(params.is_none());
        assert!(matches!(self.0.pop_front(), Some(Step::Notify)));
        Ok(())
    }

    fn request(&mut self, method: &str, params: Option<Value>) -> Result<Value, Reason> {
        let Some(Step::Request(expected, expected_params, result)) = self.0.pop_front() else {
            panic!("unexpected JSON-RPC request");
        };
        assert_eq!(method, expected);
        assert_eq!(params, expected_params);
        result
    }

    fn finish(self: Box<Self>) -> Result<(), Reason> {
        let Some(Step::Finish(result)) = self.0.pop_front() else {
            panic!("unexpected finish");
        };
        result
    }
}

fn output(stdout: &str, stderr: &str, exit_code: i32) -> CommandOutput {
    CommandOutput {
        stdout: stdout.as_bytes().to_vec(),
        stderr: stderr.as_bytes().to_vec(),
        exit_code,
    }
}

fn version() -> Step {
    Step::Command(
        &["--version"],
        Ok(output("codex-cli 0.171.0-alpha.13.2\n", "", 0)),
    )
}

fn initialize(result: Result<Value, Reason>) -> Step {
    Step::Request(
        "initialize",
        Some(json!({"clientInfo":{
            "name":"agents_collab_status",
            "version":env!("CARGO_PKG_VERSION")
        }})),
        result,
    )
}

fn account_reply(result: Result<Value, Reason>) -> [Step; 4] {
    [
        Step::Open,
        initialize(Ok(
            json!({"codexHome":"/private/input/home","userAgent":"fixture"}),
        )),
        Step::Notify,
        Step::Request("account/read", Some(json!({"refreshToken":false})), result),
    ]
}

fn chatgpt(plan: &str) -> Value {
    json!({
        "account":{"type":"chatgpt","planType":plan,"email":"private@example.invalid","workspaceName":"private workspace"},
        "userId":"user-sentinel","requiresOpenaiAuth":true
    })
}

fn run(steps: impl IntoIterator<Item = Step>) -> Value {
    let mut fixture = Fixture {
        found: true,
        steps: steps.into_iter().collect(),
    };
    let report = serde_json::to_value(probe(&mut fixture)).unwrap();
    assert!(fixture.steps.is_empty());
    report
}

fn chatgpt_report(plan: &str, quota: Result<Value, Reason>, finish: Result<(), Reason>) -> Value {
    let mut steps = vec![version()];
    steps.extend(account_reply(Ok(chatgpt(plan))));
    steps.extend([
        Step::Request("account/rateLimits/read", None, quota),
        Step::Finish(finish),
    ]);
    run(steps)
}

#[test]
fn missing_binary_uses_shared_result_without_running_any_command() {
    let mut fixture = Fixture {
        found: false,
        steps: VecDeque::new(),
    };
    let result = serde_json::to_value(probe(&mut fixture)).unwrap();
    let expected = serde_json::to_value(ProviderReport::missing(Provider::Codex)).unwrap();
    assert_eq!(result, expected);
}

#[test]
fn merges_compatible_quota_views_without_duplicate_rows_or_private_fields() {
    let report = chatgpt_report(
        "pro",
        Ok(json!({
            "accountId":"account-sentinel",
            "rateLimits":{
                "limitId":"codex","primary":{"usedPercent":90,"resetsAt":1234567890}
            },
            "rateLimitsByLimitId":{
                "codex":{
                    "limitId":"codex","primary":{"usedPercent":0,"resetsAt":1893542400},
                    "secondary":null,"limitName":"private scope label"
                },
                "codex_other":{
                    "primary":{"usedPercent":12,"resetsAt":0},
                    "secondary":{"usedPercent":100,"resetsAt":null},
                    "rateLimitReachedType":"workspace_owner_credits_depleted"
                }
            }
        })),
        // Shutdown failure cannot erase validated methods.
        Err(Reason::Timeout),
    );
    assert_eq!(report["outcome"], "complete");
    assert_eq!(report["version"]["value"], "0.171.0-alpha.13.2");
    assert_eq!(
        report["authentication"]["value"],
        json!({"status":"signed_in","mode":"chatgpt"})
    );
    assert_eq!(report["plan"]["value"], "pro");
    assert_eq!(report["catalog"]["state"], "unsupported");
    assert_eq!(report["probes"][3]["reason"], "fallback_not_needed");
    let rows = report["quota"]["value"].as_array().unwrap();
    assert_eq!(rows.len(), 3);
    assert_eq!(rows[0]["scope"], "codex");
    assert_eq!(rows[0]["percentage"]["basis"], "used");
    assert_eq!(rows[0]["percentage"]["value"].as_f64(), Some(0.0));
    assert_eq!(rows[0]["reset_at"]["value"], "2030-01-02T00:00:00Z");
    assert_eq!(rows[1]["scope"], "codex_other");
    assert_eq!(rows[1]["reset_at"]["reason"], "invalid_reset");
    assert_eq!(rows[2]["window"], "secondary");
    assert_eq!(rows[2]["reset_at"]["reason"], "not_reported");
    assert_eq!(rows[2]["exhausted"]["reason"], "not_reported");
    for sensitive in [
        "private@example.invalid",
        "private workspace",
        "user-sentinel",
        "account-sentinel",
        "private scope label",
    ] {
        assert!(!report.to_string().contains(sensitive));
    }
}

#[test]
fn confirmed_direct_sign_out_and_non_chatgpt_modes_never_probe_quota() {
    let cases = [
        (Value::Null, true, json!({"status":"signed_out"})),
        (Value::Null, false, json!({"status":"not_required"})),
        (
            json!({"type":"apiKey"}),
            true,
            json!({"status":"signed_in","mode":"api_key"}),
        ),
        (
            json!({"type":"amazonBedrock","usesCodexManagedCredentials":false}),
            false,
            json!({"status":"not_required","mode":"cloud"}),
        ),
        (
            json!({"type":"gcp"}),
            false,
            json!({"status":"not_required","mode":"cloud"}),
        ),
    ];
    for (account, requires_auth, expected) in cases {
        let mut steps = vec![version()];
        steps.extend(account_reply(Ok(
            json!({"account":account,"requiresOpenaiAuth":requires_auth}),
        )));
        steps.push(Step::Finish(Ok(())));
        let report = run(steps);
        assert_eq!(report["outcome"], "complete");
        assert_eq!(report["authentication"]["value"], expected);
        assert_eq!(report["plan"]["reason"], "not_reported");
        assert_eq!(report["quota"]["reason"], "not_applicable");
        assert_eq!(report["probes"][2]["outcome"], "skipped");
    }
}

#[test]
fn app_server_failure_uses_confirmed_sign_out_and_keeps_quota_unavailable() {
    let report = run([
        version(),
        Step::Open,
        initialize(Err(Reason::ProtocolError)),
        Step::Command(&["login", "status"], Ok(output("", "Not logged in\n", 1))),
    ]);
    assert_eq!(report["outcome"], "partial");
    assert_eq!(
        report["authentication"],
        json!({
            "state":"observed","value":{"status":"signed_out"},"source":"codex.login_status"
        })
    );
    assert_eq!(report["plan"]["reason"], "protocol_error");
    assert_eq!(
        report["quota"],
        json!({
            "state":"unavailable","reason":"prerequisite_failed","source":"codex.rate_limits"
        })
    );
    assert_eq!(report["probes"][3]["exit_code"], 1);

    let report = run([
        version(),
        Step::Open,
        initialize(Err(Reason::ProtocolError)),
        Step::Command(
            &["login", "status"],
            Ok(output("", "Logged in using an API key\n", 0)),
        ),
    ]);
    assert_eq!(report["outcome"], "partial");
    assert_eq!(
        report["authentication"]["value"],
        json!({"status":"signed_in","mode":"api_key"})
    );
    assert_eq!(report["quota"]["reason"], "prerequisite_failed");
}

#[test]
fn malformed_account_and_failed_fallback_preserve_primary_failure_provenance() {
    let mut steps = vec![version()];
    steps.extend(account_reply(Ok(json!({"account":null}))));
    steps.push(Step::Command(
        &["login", "status"],
        Ok(output("", "Not logged in\n", 7)),
    ));
    let report = run(steps);
    assert_eq!(report["outcome"], "unavailable");
    assert_eq!(
        report["authentication"],
        json!({
            "state":"unavailable","reason":"invalid_response","source":"codex.account"
        })
    );
    assert_eq!(report["probes"][3]["reason"], "exit_nonzero");
}

#[test]
fn quota_errors_preserve_observed_authentication_and_unknown_plan() {
    let report = chatgpt_report(
        "unrecognized-sensitive-tier",
        Err(Reason::Timeout),
        Err(Reason::Timeout),
    );
    assert_eq!(report["outcome"], "partial");
    assert_eq!(report["authentication"]["value"]["mode"], "chatgpt");
    assert_eq!(report["plan"]["reason"], "not_reported");
    assert_eq!(report["quota"]["reason"], "timeout");
    assert!(!report.to_string().contains("unrecognized-sensitive-tier"));
}

#[test]
fn quota_distinguishes_absence_empty_rows_and_invalid_required_data() {
    let absent = chatgpt_report("plus", Ok(json!({"rateLimits":{"primary":null}})), Ok(()));
    assert_eq!(absent["quota"]["reason"], "not_reported");
    assert_eq!(absent["outcome"], "complete");
    let empty = chatgpt_report("plus", Ok(json!({"rateLimitsByLimitId":{}})), Ok(()));
    assert_eq!(empty["quota"]["value"], json!([]));
    assert_eq!(empty["outcome"], "complete");
    let invalid = chatgpt_report(
        "plus",
        Ok(json!({"rateLimits":{"primary":{"usedPercent":101}}})),
        Ok(()),
    );
    assert_eq!(invalid["quota"]["reason"], "invalid_response");
    assert_eq!(invalid["probes"][2]["outcome"], "failed");
    assert_eq!(invalid["outcome"], "partial");
    let mixed = chatgpt_report(
        "plus",
        Ok(json!({
            "rateLimits":{"primary":{"usedPercent":0,"resetsAt":"not-a-time"},"secondary":{}}
        })),
        Ok(()),
    );
    assert_eq!(mixed["probes"][2]["outcome"], "partial");
    let rows = mixed["quota"]["value"].as_array().unwrap();
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0]["reset_at"]["reason"], "invalid_reset");
}

#[test]
fn merges_per_window_and_preserves_valid_legacy_observations() {
    let report = chatgpt_report(
        "plus",
        Ok(json!({
            "rateLimits": {
                "limitId":"987PrivateScope",
                "primary":{"usedPercent":25},
                "secondary":{"usedPercent":58}
            },
            "rateLimitsByLimitId": {
                "987PrivateScope":{"limitId":"987PrivateScope","primary":{"usedPercent":-1}},
                "UppercaseScope":{"primary":{"usedPercent":67}},
                "codex_other":{"primary":{"usedPercent":50}}
            }
        })),
        Ok(()),
    );
    assert_eq!(report["outcome"], "partial");
    assert_eq!(report["probes"][2]["reason"], "invalid_response");
    let windows = report["quota"]["value"].as_array().unwrap();
    assert_eq!(windows.len(), 4);
    assert_eq!(windows[0]["scope"], "other_1");
    assert_eq!(windows[0]["percentage"]["value"].as_f64(), Some(25.0));
    assert_eq!(windows[1]["window"], "secondary");
    assert_eq!(windows[1]["scope"], "other_1");
    assert_eq!(windows[1]["percentage"]["value"].as_f64(), Some(58.0));
    assert_eq!(windows[2]["scope"], "other_2");
    assert_eq!(windows[2]["percentage"]["value"].as_f64(), Some(67.0));
    assert_eq!(windows[3]["scope"], "codex_other");
    for private in ["987PrivateScope", "UppercaseScope"] {
        assert!(!report.to_string().contains(private));
    }
}
