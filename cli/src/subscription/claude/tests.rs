use super::*;
use crate::subscription::{Report, runner::RpcSession};
use serde_json::json;
use std::path::{Path, PathBuf};

const BIN: &str = "/fixture/bin/claude";

#[derive(Default)]
struct Fixture {
    version: Option<Result<CommandOutput, Reason>>,
    status: Option<Result<CommandOutput, Reason>>,
}

impl ProbeRunner for Fixture {
    fn find_executable(&self, name: &str) -> Option<PathBuf> {
        assert_eq!(name, "claude");
        self.version.is_some().then(|| PathBuf::from(BIN))
    }

    fn one_shot(&mut self, executable: &Path, args: &[&str]) -> Result<CommandOutput, Reason> {
        assert_eq!(executable, Path::new(BIN));
        match args {
            ["--version"] => {
                assert!(self.status.is_none());
                self.version.take().unwrap()
            }
            ["auth", "status", "--json"] => self.status.take().unwrap(),
            _ => panic!("unexpected command"),
        }
    }

    fn rpc(
        &mut self,
        _executable: &Path,
        _args: &[&str],
    ) -> Result<Box<dyn RpcSession + '_>, Reason> {
        panic!("Claude status uses only one-shot commands");
    }
}

fn command_output(stdout: &str, stderr: &str, exit_code: i32) -> CommandOutput {
    CommandOutput {
        stdout: stdout.as_bytes().to_vec(),
        stderr: stderr.as_bytes().to_vec(),
        exit_code,
    }
}

fn check(
    version: Result<CommandOutput, Reason>,
    status: Result<CommandOutput, Reason>,
) -> ProviderReport {
    let mut fixture = Fixture {
        version: Some(version),
        status: Some(status),
    };
    let report = probe(&mut fixture, None);
    assert!(fixture.version.is_none() && fixture.status.is_none());
    report
}

fn with_status(stdout: Value, exit_code: i32) -> Value {
    serde_json::to_value(check(
        Ok(command_output("2.1.332 (Claude Code)\n", "", 0)),
        Ok(command_output(&stdout.to_string(), "", exit_code)),
    ))
    .unwrap()
}

#[test]
fn a_reset_that_passes_before_save_still_supersedes_older_quota() {
    use crate::subscription::statusline::{Sample, Window, capture_delegation, quota};
    use std::{fs::Permissions, os::unix::fs::PermissionsExt, time::Duration};

    let directory = tempfile::Builder::new()
        .permissions(Permissions::from_mode(0o700))
        .tempdir()
        .unwrap();
    let file = SnapshotFile::pin(
        &directory.path().canonicalize().unwrap().join("quota.json"),
        None,
    )
    .unwrap();
    let account =
        account_from_payload(&json!({"email": "fixture@example.invalid", "orgId": "fixture"}))
            .unwrap();
    let now = crate::storage::now();
    let save = |utilization, reset, acquired_at| {
        let window = Window::FiveHour;
        let sample = Sample::from_utilization(
            window,
            &json!({"utilization": utilization, "resetsAt": reset}),
            Duration::from_secs(acquired_at),
        )
        .unwrap();
        capture_delegation(&file, &account, "2.1.332", [(window, sample)].into()).unwrap();
    };
    let read = || quota(&file, Some(&account));
    save(0.25, now + 600, now - 10);
    assert!(matches!(read(), Evidence::Observed { .. }));
    save(0.5, now - 2, now - 6);
    assert_eq!(
        read(),
        Evidence::not_reported(Surface::ClaudeDelegateStream)
    );
    save(0.75, now + 600, now - 8);
    assert_eq!(
        read(),
        Evidence::not_reported(Surface::ClaudeDelegateStream)
    );
    save(0.0, now + 600, now);
    assert!(matches!(read(), Evidence::Observed { .. }));
}

#[test]
fn missing_binary_skips_commands_and_leaves_unsupported_fields() {
    let report = serde_json::to_value(probe(&mut Fixture::default(), None)).unwrap();
    assert_eq!(
        report,
        serde_json::to_value(ProviderReport::missing(Provider::Claude)).unwrap()
    );
    assert_eq!(report["quota"]["state"], "unsupported");
    assert_eq!(report["catalog"]["state"], "unsupported");
}

#[test]
fn subscription_plan_only_uses_recognized_status_field_and_filters_private_data() {
    let payload = json!({
        "loggedIn": true,
        "authMethod":"claude.ai", "apiProvider":"firstParty",
        "subscriptionType":"max", "planTier":"private-billing-tier",
        "email":"private@example.invalid", "organizationId":"org-sentinel",
        "configDirectory":"/private/config", "projectsDirectory":"/private/projects",
        "loginExpiresAt":"2030-01-02T00:00:00Z", "apiKey":"credential-sentinel"
    });
    let claude = check(
        Ok(command_output("2.1.332 (Claude Code)\n", "", 0)),
        Ok(command_output(&payload.to_string(), "raw-diagnostic", 0)),
    );
    let report = Report::from_providers([
        ProviderReport::missing(Provider::Codex),
        claude,
        ProviderReport::missing(Provider::GrokBuild),
        ProviderReport::missing(Provider::Antigravity),
    ])
    .unwrap();
    let data = report.json();
    let claude = &data["data"]["providers"][1];
    assert_eq!(claude["outcome"], "complete");
    assert_eq!(claude["version"]["value"], "2.1.332");
    assert_eq!(
        claude["authentication"]["value"],
        json!({"status":"signed_in","mode":"claude_account"})
    );
    assert_eq!(claude["plan"]["value"], "max");
    assert_eq!(claude["quota"]["state"], "unsupported");
    assert_eq!(claude["catalog"]["state"], "unsupported");
    for rendered in [data.to_string(), report.human()] {
        for private in [
            "private-billing-tier",
            "private@example.invalid",
            "org-sentinel",
            "/private/config",
            "/private/projects",
            "2030-01-02T00:00:00Z",
            "credential-sentinel",
            "raw-diagnostic",
        ] {
            assert!(!rendered.contains(private));
        }
    }
}

#[test]
fn signed_out_exit_is_a_successful_status_without_a_plan() {
    let report = with_status(
        json!({"loggedIn":false,"authMethod":"none","subscriptionType":"max"}),
        1,
    );
    assert_eq!(report["outcome"], "complete");
    assert_eq!(
        report["authentication"]["value"],
        json!({"status":"signed_out"})
    );
    assert_eq!(report["plan"]["reason"], "not_reported");
    assert_eq!(report["probes"][1]["outcome"], "success");
    assert_eq!(report["probes"][1]["exit_code"], 1);
}

#[test]
fn alternate_credentials_do_not_turn_into_a_subscription() {
    for (auth_method, expected) in [
        ("api_key", "api_key"),
        ("api_key_helper", "api_key"),
        ("third_party", "cloud"),
    ] {
        let report = with_status(
            json!({
                "loggedIn":true,"authMethod":auth_method,"subscriptionType":"pro"
            }),
            0,
        );
        assert_eq!(report["authentication"]["value"]["mode"], expected);
        assert_eq!(report["plan"]["reason"], "not_reported");
    }
    let report = with_status(
        json!({
            "loggedIn":true,"authMethod":"oauth_token","apiProvider":"firstParty",
            "subscriptionType":"pro"
        }),
        0,
    );
    assert_eq!(report["authentication"]["value"]["mode"], "oauth_token");
    assert_eq!(report["plan"]["value"], "pro");

    let cloud = with_status(
        json!({
            "loggedIn":true,"authMethod":"claude.ai","apiProvider":"bedrock",
            "subscriptionType":"max"
        }),
        0,
    );
    assert_eq!(cloud["plan"]["reason"], "not_reported");
}

#[test]
fn incomplete_optional_fields_preserve_sign_in_evidence() {
    for payload in [
        json!({"loggedIn":true}),
        json!({"loggedIn":true,"authMethod":"new_mode","subscriptionType":"pro"}),
        json!({"loggedIn":true,"authMethod":"claude.ai","planTier":"max"}),
        json!({"loggedIn":true,"authMethod":"claude.ai","subscriptionType":"new_plan"}),
        json!({"loggedIn":true,"authMethod":"claude.ai","subscriptionType":[]}),
    ] {
        let report = with_status(payload, 0);
        assert_eq!(report["outcome"], "complete");
        assert_eq!(report["authentication"]["value"]["status"], "signed_in");
        assert_eq!(report["plan"]["reason"], "not_reported");
    }
}

#[test]
fn failed_or_malformed_status_leaves_independent_version_evidence() {
    for (status, reason) in [
        (Err(Reason::Timeout), "timeout"),
        (
            Ok(command_output("{\"loggedIn\": true", "", 0)),
            "invalid_response",
        ),
        (
            Ok(command_output("{\"loggedIn\": \"false\"}", "", 0)),
            "invalid_response",
        ),
        (
            Ok(command_output("{\"loggedIn\": true}", "", 1)),
            "exit_nonzero",
        ),
        (
            Ok(command_output("{\"loggedIn\": false}", "", 3)),
            "exit_nonzero",
        ),
    ] {
        let report = serde_json::to_value(check(
            Ok(command_output("2.1.332 (Claude Code)\n", "", 0)),
            status,
        ))
        .unwrap();
        assert_eq!(report["version"]["value"], "2.1.332");
        assert_eq!(report["outcome"], "unavailable");
        assert_eq!(report["authentication"]["reason"], reason);
        assert_eq!(report["plan"]["reason"], reason);
    }
    let version_failure = serde_json::to_value(check(
        Ok(command_output("unrecognized build identifier", "", 0)),
        Ok(command_output("{\"loggedIn\": true}", "", 0)),
    ))
    .unwrap();
    assert_eq!(version_failure["version"]["reason"], "invalid_response");
    assert_eq!(version_failure["outcome"], "complete");
}

#[test]
fn snapshot_quota_distinguishes_failed_checks_from_signed_out() {
    let file = Path::new("/fixture/quota.json");
    for (status, expected) in [
        (
            Err(Reason::Timeout),
            Evidence::unavailable(Reason::PrerequisiteFailed, AUTH),
        ),
        (
            Ok(command_output("{}", "", 0)),
            Evidence::unavailable(Reason::PrerequisiteFailed, AUTH),
        ),
        (
            Ok(command_output(r#"{"loggedIn":false}"#, "", 1)),
            Evidence::not_applicable(statusline::SOURCE),
        ),
        (
            Ok(command_output(
                r#"{"loggedIn":true,"authMethod":"claude.ai","apiProvider":"bedrock","subscriptionType":"max"}"#,
                "",
                0,
            )),
            Evidence::not_applicable(statusline::SOURCE),
        ),
    ] {
        let mut fixture = Fixture {
            version: Some(Ok(command_output("2.1.332 (Claude Code)\n", "", 0))),
            status: Some(status),
        };
        assert_eq!(probe(&mut fixture, Some(file)).fields.quota, expected);
    }
}
