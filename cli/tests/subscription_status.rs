use agents_collab::subscription::{
    Evidence, Percentage, PercentageBasis, Probe, ProbeOutcome, Provider, ProviderFields,
    ProviderReport, Reason, Report, Surface,
    runner::{ProbeRunner, SystemRunner},
};
use serde_json::{Value, json};
use std::path::Path;

fn fixtures() -> Value {
    serde_json::from_str(include_str!("../../docs/subscription-status-examples.json")).unwrap()
}

#[test]
fn shared_report_preserves_wire_fields_and_recomputes_coverage_for_all_examples() {
    for (case, expected) in fixtures().as_object().unwrap() {
        let reports: [ProviderReport; 4] =
            serde_json::from_value(expected["data"]["providers"].clone()).unwrap();
        let mut rebuilt = Vec::new();
        for (which, p) in Provider::ALL
            .into_iter()
            .zip(expected["data"]["providers"].as_array().unwrap())
        {
            if p["executable"]["value"] == false {
                rebuilt.push(ProviderReport::missing(which));
            } else {
                let probes = serde_json::from_value(p["probes"].clone()).unwrap();
                let fields = serde_json::from_value(p.clone()).unwrap();
                rebuilt.push(ProviderReport::new(which, probes, fields));
            }
        }
        let report = Report::from_providers(rebuilt.try_into().unwrap()).unwrap();
        let expected_providers = serde_json::to_value(reports).unwrap();
        assert_eq!(
            report.json(),
            json!({"schema_version":1,"ok":true,"data":{
                "coverage":expected["data"]["coverage"],
                "providers":expected_providers
            }}),
            "{case}"
        );
        let text = report.human();
        assert!(text.starts_with(&format!(
            "Subscription status ({})",
            expected["data"]["coverage"].as_str().unwrap()
        )));
        for name in ["Codex", "Claude CLI", "Cursor CLI", "Antigravity"] {
            assert!(text.contains(name));
        }
        if case == "codex_login_fallback" {
            assert!(text.contains("signed out [codex.login_status]"));
            assert!(text.contains("unavailable (prerequisite_failed) [codex.rate_limits]"));
        }
        if case == "malformed_quota" {
            assert!(text.contains("0% remaining"));
            assert!(text.contains("Check agy.usage: partial (invalid_response)"));
        }
    }
}

#[test]
fn invalid_version_and_bounded_catalog_use_validated_values() {
    let input = fixtures();
    let cursor = &input["complete"]["data"]["providers"][2];
    let mut fields: ProviderFields = serde_json::from_value(cursor.clone()).unwrap();
    let probes = serde_json::from_value(cursor["probes"].clone()).unwrap();
    fields.version = Evidence::observed("9".repeat(129), Surface::CursorVersion);
    let ids: Vec<_> = (0..130).rev().map(|i| format!("model-{i:03}")).collect();
    fields.catalog = Evidence::observed([ids.clone(), ids].concat(), Surface::CursorModels);
    let output =
        serde_json::to_value(ProviderReport::new(Provider::Cursor, probes, fields)).unwrap();
    assert_eq!(output["outcome"], "complete");
    assert_eq!(
        output["version"],
        json!({
            "state":"unavailable","reason":"invalid_response","source":"cursor.version"
        })
    );
    assert_eq!(output["probes"][0]["outcome"], "failed");
    let ids = output["catalog"]["value"].as_array().unwrap();
    assert_eq!(ids.len(), 128);
    assert_eq!(ids.first().unwrap(), "model-000");
    assert_eq!(ids.last().unwrap(), "model-127");
    assert!(Percentage::new(PercentageBasis::Remaining, 0.0).is_some());
    assert!(Percentage::new(PercentageBasis::Used, f64::NAN).is_none());
    assert!(Percentage::new(PercentageBasis::Used, 101.0).is_none());
}

#[test]
fn process_failure_leaves_sibling_evidence_and_never_renders_raw_diagnostics() {
    let input = fixtures();
    let claude = &input["complete"]["data"]["providers"][1];
    let report = Report::collect(|provider| match provider {
        Provider::Codex => {
            let output = SystemRunner::new()
                .one_shot(
                    Path::new("/bin/sh"),
                    &[
                        "-c",
                        "printf secret-sentinel; printf 'account@example.invalid' >&2; exit 7",
                    ],
                )
                .unwrap();
            assert_eq!(output.stdout, b"secret-sentinel");
            assert_eq!(output.stderr, b"account@example.invalid");
            let mut fields: ProviderFields =
                serde_json::from_value(input["unavailable"]["data"]["providers"][0].clone())
                    .unwrap();
            fields.executable = Evidence::observed(true, Surface::ExecutableLookup);
            fields.authentication =
                Evidence::unavailable(Reason::ExitNonzero, Surface::CodexAccount);
            fields.plan = Evidence::unavailable(Reason::ExitNonzero, Surface::CodexAccount);
            fields.quota =
                Evidence::unavailable(Reason::PrerequisiteFailed, Surface::CodexRateLimits);
            ProviderReport::new(
                provider,
                vec![Probe {
                    surface: Surface::CodexAccount,
                    outcome: ProbeOutcome::Failed,
                    reason: Some(Reason::ExitNonzero),
                    exit_code: Some(output.exit_code),
                }],
                fields,
            )
        }
        Provider::Claude => serde_json::from_value(claude.clone()).unwrap(),
        _ => ProviderReport::missing(provider),
    })
    .unwrap();
    let json = report.json();
    assert_eq!(json["data"]["coverage"], "partial");
    assert_eq!(json["data"]["providers"][0]["probes"][0]["exit_code"], 7);
    assert_eq!(
        json["data"]["providers"][1]["authentication"],
        claude["authentication"]
    );
    for output in [json.to_string(), report.human()] {
        assert!(!output.contains("secret-sentinel"));
        assert!(!output.contains("account@example.invalid"));
    }
}

struct CliFixture {
    root: tempfile::TempDir,
}

impl CliFixture {
    fn new() -> Self {
        Self {
            root: tempfile::tempdir().unwrap(),
        }
    }

    fn executable(&self, name: &str, script: &str) {
        use std::os::unix::fs::PermissionsExt;
        let path = self.root.path().join(name);
        std::fs::write(&path, format!("#!/bin/sh\n{script}\n")).unwrap();
        std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o700)).unwrap();
    }

    fn command(&self) -> std::process::Command {
        let mut command = std::process::Command::new(env!("CARGO_BIN_EXE_agents-collab"));
        command
            .env_clear()
            .env("HOME", self.root.path())
            .env("PATH", self.root.path())
            .current_dir(self.root.path());
        command
    }

    fn status(&self, args: &[&str]) -> std::process::Output {
        self.command()
            .args(["subscription", "status"])
            .args(args)
            .output()
            .unwrap()
    }
}

#[test]
fn executable_combines_four_providers_and_renders_equal_evidence() {
    let fixture = CliFixture::new();
    fixture.executable("codex", r#"
        case "$*" in
            --version) printf 'codex-cli 987654321012\n'; exit 0 ;;
            'app-server --listen stdio://') ;;
            *) exit 99 ;;
        esac
        read_id() {
            IFS= read -r request || exit 99
            id=${request#*\"id\":}
            id=${id%%[!0-9]*}
            [ -n "$id" ] || exit 99
        }
        read_id
        printf '{"id":%s,"result":{"codexHome":"/private-scratch"}}\n' "$id"
        IFS= read -r notification
        read_id
        printf '{"id":%s,"result":{"requiresOpenaiAuth":true,"account":{"type":"chatgpt","planType":"plus","email":"private@example.invalid"},"userId":"private-user-sentinel"}}\n' "$id"
        read_id
        printf '{"id":%s,"result":{"rateLimits":{"limitId":"304PrivateScopeSentinel","primary":{"usedPercent":0,"resetsAt":1893542400}},"accountId":"private-account-sentinel"}}\n' "$id"
        IFS= read -r unexpected && exit 99
        exit 0
    "#);
    fixture.executable("claude", r#"
        case "$*" in
            --version) printf '2.1.332 (Claude Code)\n' ;;
            'auth status --json')
                printf '%s\n' '{"loggedIn":false,"authMethod":"none","configDirectory":"/private-config","apiKey":"private-credential-sentinel"}'
                printf 'private-stderr-diagnostic\n' >&2
                exit 1 ;;
            *) exit 99 ;;
        esac
    "#);
    fixture.executable(
        "agy",
        r#"
        case "$*" in
            --version) printf '1.5.20\n' ;;
            '--disable-slash-commands=false --print /usage') /bin/sleep 60 ;;
            *) exit 99 ;;
        esac
    "#,
    );

    let (json, human) = std::thread::scope(|scope| {
        let json = scope.spawn(|| fixture.status(&["--json"]));
        let human = fixture.status(&[]);
        (json.join().unwrap(), human)
    });
    for output in [&json, &human] {
        assert!(output.status.success());
        assert!(output.stderr.is_empty());
        let text = std::str::from_utf8(&output.stdout).unwrap();
        for private in [
            "/private-scratch",
            "private@example.invalid",
            "private-user-sentinel",
            "private-account-sentinel",
            "304PrivateScopeSentinel",
            "987654321012",
            "/private-config",
            "private-credential-sentinel",
            "private-stderr-diagnostic",
        ] {
            assert!(!text.contains(private));
        }
    }

    let envelope: Value = serde_json::from_slice(&json.stdout).unwrap();
    assert_eq!(envelope["schema_version"], 1);
    assert_eq!(envelope["ok"], true);
    let data = &envelope["data"];
    assert_eq!(data["coverage"], "partial");
    let providers = data["providers"].as_array().unwrap();
    assert_eq!(
        providers
            .iter()
            .map(|p| p["provider"].as_str().unwrap())
            .collect::<Vec<_>>(),
        ["codex", "claude", "cursor", "antigravity"]
    );
    let [codex, claude, cursor, agy] = &providers[..] else {
        panic!("four provider results required");
    };
    assert_eq!(codex["outcome"], "complete");
    assert_eq!(codex["version"]["reason"], "invalid_response");
    assert_eq!(codex["quota"]["value"][0]["scope"], "other_1");
    assert_eq!(
        codex["quota"]["value"][0]["percentage"]["value"].as_f64(),
        Some(0.0)
    );
    assert_eq!(
        codex["quota"]["value"][0]["reset_at"]["value"],
        "2030-01-02T00:00:00Z"
    );
    assert_eq!(claude["authentication"]["value"]["status"], "signed_out");
    assert_eq!(claude["quota"]["state"], "unsupported");
    assert_eq!(cursor["executable"]["value"], false);
    assert_eq!(cursor["authentication"]["reason"], "executable_missing");
    assert_eq!(agy["version"]["value"], "1.5.20");
    assert_eq!(agy["quota"]["reason"], "timeout");
    let report: Report = serde_json::from_value(data.clone()).unwrap();
    assert_eq!(human.stdout, report.human().into_bytes());
}

#[test]
fn executable_returns_success_when_all_providers_are_missing() {
    let fixture = CliFixture::new();
    let result = fixture.status(&["--json"]);
    assert!(result.status.success());
    assert!(result.stderr.is_empty());
    let json: Value = serde_json::from_slice(&result.stdout).unwrap();
    assert_eq!(json["ok"], true);
    assert_eq!(json["data"]["coverage"], "unavailable");
    let providers = json["data"]["providers"].as_array().unwrap();
    assert_eq!(providers.len(), 4);
    assert!(providers.iter().all(|p| p["outcome"] == "unavailable"));
}

#[test]
fn a_delayed_provider_lookup_does_not_serialize_sibling_providers() {
    use std::{
        sync::{Mutex, mpsc},
        time::Duration,
    };
    let (release, allow_lookup) = mpsc::channel();
    let allow_lookup = Mutex::new(allow_lookup);
    let (finished, finished_providers) = mpsc::channel();
    let claude: ProviderReport =
        serde_json::from_value(fixtures()["complete"]["data"]["providers"][1].clone()).unwrap();
    std::thread::scope(|scope| {
        let collection = scope.spawn(|| {
            Report::collect(|provider| {
                if provider == Provider::Codex {
                    allow_lookup
                        .lock()
                        .unwrap()
                        .recv_timeout(Duration::from_secs(4))
                        .unwrap();
                } else {
                    finished.send(provider).unwrap();
                }
                if provider == Provider::Claude {
                    claude.clone()
                } else {
                    ProviderReport::missing(provider)
                }
            })
        });
        let mut siblings = (0..3)
            .map(|_| {
                finished_providers
                    .recv_timeout(Duration::from_secs(2))
                    .unwrap()
            })
            .collect::<Vec<_>>();
        release.send(()).unwrap();
        // Each of the other workers finished while the first was waiting.
        for provider in [Provider::Claude, Provider::Cursor, Provider::Antigravity] {
            let position = siblings.iter().position(|&done| done == provider).unwrap();
            siblings.swap_remove(position);
        }
        let report = collection.join().unwrap().unwrap();
        assert_eq!(report.json()["data"]["coverage"], "partial");
        assert_eq!(report.json()["data"]["providers"][1]["outcome"], "complete");
    });
}

#[test]
fn subscription_arguments_reject_record_options_before_probing() {
    let fixture = CliFixture::new();
    fixture.executable("codex", r#"printf called > "$HOME/provider-started""#);
    for args in [
        &["--record", "private-record"][..],
        &["--profile", "private-profile"],
        &["--input", "private-input"],
        &["--key", "private-key"],
        &["--actor", "private-actor"],
        &["--expect", "1"],
    ] {
        let result = fixture.status(args);
        assert_eq!(result.status.code(), Some(2));
        assert!(result.stdout.is_empty());
        let error = String::from_utf8(result.stderr).unwrap();
        assert!(error.contains("subscription status [--json]"));
        assert!(!error.contains(args[1]));
    }
    let wrong_action = fixture
        .command()
        .args(["subscription", "unknown", "--json"])
        .output()
        .unwrap();
    assert_eq!(wrong_action.status.code(), Some(2));
    assert!(!fixture.root.path().join("provider-started").exists());
}
