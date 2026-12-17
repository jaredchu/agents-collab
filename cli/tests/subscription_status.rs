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
fn historical_schema_1_examples_preserve_cursor_evidence() {
    let examples = fixtures();
    for (case, example) in examples.as_object().unwrap() {
        assert_eq!(example["schema_version"], 1, "{case}");
        let providers: Vec<_> = example["data"]["providers"]
            .as_array()
            .unwrap()
            .iter()
            .map(|provider| provider["provider"].as_str().unwrap())
            .collect();
        assert_eq!(
            providers,
            ["codex", "claude", "cursor", "antigravity"],
            "{case}"
        );
    }

    let complete = &examples["complete"]["data"]["providers"][2];
    assert_eq!(complete["version"]["source"], "cursor.version");
    assert_eq!(complete["version"]["value"], "2026.11.22-e9042b2");
    assert_eq!(
        complete["authentication"]["value"]["mode"],
        "cursor_account"
    );
    assert_eq!(complete["catalog"]["value"], json!(["composer-2.5"]));
    let unavailable = &examples["unavailable"]["data"]["providers"][2];
    assert_eq!(unavailable["outcome"], "unavailable");
    assert_eq!(unavailable["version"]["reason"], "executable_missing");
}

#[test]
fn shared_report_recomputes_coverage_for_schema_2_examples() {
    // Preserve the published v1 examples. Reuse only the three common providers;
    // supply independent schema 2 evidence in the third slot.
    for (case, example) in fixtures().as_object().unwrap() {
        let mut expected = example.clone();
        let grok = if case == "unavailable" {
            serde_json::to_value(ProviderReport::missing(Provider::GrokBuild)).unwrap()
        } else {
            let partial = case == "mixed";
            let mut probe = json!({"surface":"grok.billing", "outcome":"success"});
            if partial {
                probe =
                    json!({"surface":"grok.billing", "outcome":"partial", "reason":"exit_nonzero"});
            }
            let skipped =
                json!({"state":"unknown", "reason":"not_applicable", "source":"grok.billing"});
            json!({
                "provider":"grok_build", "outcome": if partial { "partial" } else { "complete" },
                "probes":[{"surface":"grok.version", "outcome":"success"},probe],
                "executable":{"state":"observed","value":true,"source":"local.executable_lookup"},
                "version":{"state":"observed","value":"1.0.96","source":"grok.version"},
                "authentication":{"state":"observed","value":{"status":"signed_out"},"source":"grok.billing"},
                "plan":skipped, "quota":skipped,
                "catalog":{"state":"unsupported","reason":"no_unattended_surface"}
            })
        };
        expected["data"]["providers"][2] = grok;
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
            json!({"schema_version":2,"ok":true,"data":{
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
        for name in ["Codex", "Claude", "Grok Build", "Antigravity"] {
            assert!(text.contains(&format!("\n{name} (")));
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
    let codex = &input["complete"]["data"]["providers"][0];
    let mut fields: ProviderFields = serde_json::from_value(codex.clone()).unwrap();
    let probes = serde_json::from_value(codex["probes"].clone()).unwrap();
    fields.version = Evidence::observed("9".repeat(129), Surface::CodexVersion);
    let ids: Vec<_> = (0..130).rev().map(|i| format!("model-{i:03}")).collect();
    fields.catalog = Evidence::observed([ids.clone(), ids].concat(), Surface::CodexAccount);
    let output =
        serde_json::to_value(ProviderReport::new(Provider::Codex, probes, fields)).unwrap();
    assert_eq!(output["outcome"], "complete");
    assert_eq!(
        output["version"],
        json!({
            "state":"unavailable","reason":"invalid_response","source":"codex.version"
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
            .env("AGENTS_COLLAB_CODEX_APPLICATIONS_DIR", self.root.path())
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

#[cfg(target_os = "macos")]
#[test]
fn executable_ignores_a_desktop_bundle_under_relative_home() {
    let fixture = CliFixture::new();
    let bundle = "Applications/Codex.app/Contents/Resources/codex";
    std::fs::create_dir_all(fixture.root.path().join(bundle).parent().unwrap()).unwrap();
    fixture.executable(bundle, "printf 'codex-cli 99.0.0\\n'");

    for home in ["", "."] {
        let output = fixture
            .command()
            .env("HOME", home)
            .args(["subscription", "status", "--json"])
            .output()
            .unwrap();
        assert!(output.status.success());
        let report: Value = serde_json::from_slice(&output.stdout).unwrap();
        assert_eq!(report["data"]["providers"][0]["executable"]["value"], false);
    }
}

#[test]
fn executable_combines_four_providers_and_renders_shared_evidence() {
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
            --version) printf '1.5.22\n' ;;
            --help) printf 'Available subcommands:\n  usage   Show account quota usage\n' >&2 ;;
            'usage --help') printf 'Usage: agy usage [flags]\n\nFlags:\n  --json   Output JSON\n' >&2 ;;
            'usage --json') /bin/sleep 60 ;;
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
    assert_eq!(envelope["schema_version"], 2);
    assert_eq!(envelope["ok"], true);
    let data = &envelope["data"];
    assert_eq!(data["coverage"], "partial");
    let providers = data["providers"].as_array().unwrap();
    assert_eq!(
        providers
            .iter()
            .map(|p| p["provider"].as_str().unwrap())
            .collect::<Vec<_>>(),
        ["codex", "claude", "grok_build", "antigravity"]
    );
    let [codex, claude, grok, agy] = &providers[..] else {
        panic!("four provider results required");
    };
    assert_eq!(codex["outcome"], "complete");
    assert_eq!(codex["version"]["reason"], "invalid_response");
    assert_eq!(codex["quota"]["value"][0]["scope"], "other_1");
    assert_eq!(
        codex["quota"]["value"][0]["percentage"]["basis"],
        "remaining"
    );
    assert_eq!(
        codex["quota"]["value"][0]["percentage"]["value"].as_f64(),
        Some(100.0)
    );
    assert_eq!(
        codex["quota"]["value"][0]["reset_at"]["value"],
        "2030-01-02T00:00:00Z"
    );
    assert_eq!(claude["authentication"]["value"]["status"], "signed_out");
    assert_eq!(claude["quota"]["state"], "unsupported");
    assert_eq!(grok["executable"]["value"], false);
    assert_eq!(grok["authentication"]["reason"], "executable_missing");
    assert_eq!(agy["version"]["value"], "1.5.22");
    assert_eq!(agy["quota"]["reason"], "timeout");
    let report: Report = serde_json::from_value(data.clone()).unwrap();
    let human = std::str::from_utf8(&human.stdout).unwrap();
    // The two renderings can fall on opposite sides of a minute boundary.
    let without_countdown = |text: &str| {
        let (before, reset) = text.split_once(", reset ").unwrap();
        let (_, evidence) = reset.split_once(" [").unwrap();
        format!("{before}, reset [{evidence}")
    };
    assert_eq!(without_countdown(human), without_countdown(&report.human()));
    assert!(human.contains("Grok Build (unavailable)"));
    assert!(!human.contains("Cursor CLI"));
    assert!(human.contains("100% remaining"));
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
fn retired_schema_is_rejected_before_any_provider_probe() {
    let fixture = CliFixture::new();
    for executable in ["agent", "codex", "claude", "agy", "grok"] {
        fixture.executable(executable, r#": > "$HOME/provider-started"; exit 99"#);
    }
    for args in [
        &["--json", "--schema-version", "1"][..],
        &["--schema-version=1", "--json"],
    ] {
        let result = fixture.status(args);
        assert_eq!(result.status.code(), Some(2));
        assert!(result.stdout.is_empty());
        let error = String::from_utf8(result.stderr).unwrap();
        assert!(error.contains("retired") && error.contains("--schema-version 2"));
        assert!(!fixture.root.path().join("provider-started").exists());
    }
}

#[test]
fn current_status_never_runs_the_legacy_agent() {
    let fixture = CliFixture::new();
    fixture.executable("agent", r#": > "$HOME/agent-called"; exit 99"#);
    for args in [&[][..], &["--json"], &["--json", "--schema-version", "2"]] {
        assert!(fixture.status(args).status.success());
        assert!(!fixture.root.path().join("agent-called").exists());
    }
}

#[test]
fn antigravity_help_quota_and_account_use_the_resolved_target() {
    let fixture = CliFixture::new();
    fixture.executable(
        "unverified-agy",
        ": > \"$HOME/unverified-agy-called\"; exit 99",
    );
    fixture.executable(
        "verified-agy",
        r#"
        case "$*" in
            --version)
                printf 'unexpected version\n' ;;
            --help)
                /bin/ln -sfn unverified-agy "$HOME/agy" || exit 99
                printf 'Available subcommands:\n  usage   Show account quota usage\n' >&2 ;;
            'usage --help')
                printf 'Usage: agy usage [flags]\n\nFlags:\n  --json   Output JSON\n' >&2 ;;
            'usage --json')
                IFS= read -r sent_prompt && exit 99
                printf '%s\n' '{"status":"SUCCESS","num_turns":0,"command":{"name":"usage","data":{"groups":[{"buckets":[{"id":"gemini-weekly","window":"weekly","remaining_fraction":0.83,"reset_time":"2030-01-02T18:00:00Z"}]}]}}}' ;;
            '--settings '*)
                [ -t 0 ] && [ -t 1 ] || exit 99
                printf '%s\n' '{"product":"antigravity","email":"fixture@example.invalid","plan_tier":"Pro"}' |
                    "$AGS_TEST_CLI" subscription agy-statusline || exit 99
                IFS= read -r sent_prompt && exit 99
                exit 0 ;;
            *) exit 99 ;;
        esac
    "#,
    );
    let alias = fixture.root.path().join("agy");
    std::os::unix::fs::symlink("verified-agy", &alias).unwrap();
    let output = fixture
        .command()
        .env("AGS_TEST_CLI", env!("CARGO_BIN_EXE_agents-collab"))
        .env("TMPDIR", fixture.root.path())
        .args(["subscription", "status", "--json"])
        .output()
        .unwrap();
    assert!(output.status.success());
    assert_eq!(
        std::fs::read_link(&alias).unwrap(),
        Path::new("unverified-agy")
    );
    assert!(!fixture.root.path().join("unverified-agy-called").exists());
    let report: Value = serde_json::from_slice(&output.stdout).unwrap();
    let antigravity = &report["data"]["providers"][3];
    assert_eq!(antigravity["provider"], "antigravity");
    assert_eq!(antigravity["version"]["reason"], "invalid_response");
    assert_eq!(antigravity["quota"]["state"], "observed");
    assert_eq!(
        antigravity["quota"]["value"][0]["percentage"]["value"],
        83.0
    );
    assert_eq!(
        antigravity["authentication"]["value"]["status"],
        "signed_in"
    );
    assert_eq!(antigravity["plan"]["value"], "Google AI Pro");
}

fn grok_billing_fixture(fixture: &CliFixture, reply: &str) {
    std::fs::write(fixture.root.path().join("grok-reply"), reply).unwrap();
    fixture.executable(
        "grok",
        r#"
        [ "$PWD" = / ] && [ -z "${XAI_API_KEY+x}" ] && [ -z "${GROK_AUTH_PROVIDER_COMMAND+x}" ] || exit 99
        [ "$GROK_DISABLE_AUTOUPDATER" = 1 ] && [ "$GROK_WORKFLOWS" = 0 ] || exit 99
        [ "$GROK_TELEMETRY_ENABLED" = 0 ] && [ "$GROK_TELEMETRY_TRACE_UPLOAD" = 0 ] || exit 99
        [ "$GROK_HOME" = "$HOME/grok-home" ] || exit 99
        case "$*" in
            '--no-auto-update --version') printf 'grok 1.0.96 (d7d7ffad0170) [stable]\n'; exit 0 ;;
            'agent --no-leader stdio') ;;
            *) exit 99 ;;
        esac
        read_id() {
            IFS= read -r request || exit 99
            id=${request#*\"id\":}
            id=${id%%[!0-9]*}
            [ -n "$id" ] || exit 99
        }
        read_id
        case "$request" in
            *'"method":"initialize"'*'"protocolVersion":1'*) ;;
            *) exit 99 ;;
        esac
        printf '{"jsonrpc":"2.0","id":%s,"result":{"protocolVersion":1,"_meta":{"username":"private-rpc-user"}}}\n' "$id"
        read_id
        case "$request" in
            *'"method":"_x.ai/billing"'*) ;;
            *) exit 99 ;;
        esac
        printf 'private-stderr-sentinel\n' >&2
        printf '{"jsonrpc":"2.0","id":%s,%s}\n' "$id" "$(/bin/cat "$HOME/grok-reply")"
        IFS= read -r unexpected && exit 99
        exit "$(/bin/cat "$HOME/grok-exit")"
        "#,
    );
    std::fs::write(fixture.root.path().join("grok-exit"), "0").unwrap();
}

fn grok_v2_report(fixture: &CliFixture) -> Value {
    let output = fixture
        .command()
        .env("GROK_HOME", fixture.root.path().join("grok-home"))
        .env("XAI_API_KEY", "should-not-propagate")
        .env("GROK_AUTH_PROVIDER_COMMAND", "should-not-run")
        .args(["subscription", "status", "--json"])
        .output()
        .unwrap();
    assert!(output.status.success());
    assert!(output.stderr.is_empty());
    let text = std::str::from_utf8(&output.stdout).unwrap();
    assert!(!text.contains("private-"));
    assert!(!text.contains("d7d7ffad0170"));
    let envelope: Value = serde_json::from_str(text).unwrap();
    assert_eq!(envelope["schema_version"], 2);
    assert_eq!(
        envelope["data"]["providers"]
            .as_array()
            .unwrap()
            .iter()
            .map(|p| p["provider"].as_str().unwrap())
            .collect::<Vec<_>>(),
        ["codex", "claude", "grok_build", "antigravity"]
    );
    envelope["data"]["providers"][2].clone()
}

#[test]
fn grok_v2_status_reads_only_billing_and_matches_explicit_schema() {
    let fixture = CliFixture::new();
    fixture.executable("agent", ": > \"$HOME/agent-called\"; exit 99");
    grok_billing_fixture(
        &fixture,
        r#""result":{"subscription_tier":"SuperGrok Lite","config":{"creditUsagePercent":4.5,"currentPeriod":{"type":"USAGE_PERIOD_TYPE_WEEKLY","end":"2030-01-02T01:00:00+00:00"},"isUnifiedBillingUser":true,"prepaidBalance":{"val":123}},"accountId":"private-rpc-account"}"#,
    );
    let report = grok_v2_report(&fixture);
    assert_eq!(report["outcome"], "complete");
    assert_eq!(report["version"]["value"], "1.0.96");
    assert_eq!(report["plan"]["value"], "SuperGrok Lite");
    assert_eq!(report["authentication"]["value"]["status"], "signed_in");
    assert_eq!(report["catalog"]["state"], "unsupported");
    assert_eq!(
        report["quota"]["value"][0],
        json!({
            "scope": "grok_shared", "window": "weekly",
            "percentage": {"basis":"remaining", "value":95.5},
            "reset_at": {"state":"observed","source":"grok.billing","value":"2030-01-02T01:00:00Z"},
            "exhausted": {"state":"unknown","reason":"not_reported","source":"grok.billing"}
        })
    );
    assert!(!fixture.root.path().join("agent-called").exists());
    let human = fixture
        .command()
        .env("GROK_HOME", fixture.root.path().join("grok-home"))
        .args(["subscription", "status"])
        .output()
        .unwrap();
    let human = std::str::from_utf8(&human.stdout).unwrap();
    assert!(human.contains("Grok Build (complete)"));
    assert!(human.contains("95.5% remaining"));
    assert!(!human.contains("Cursor CLI"));
    let v2 = fixture
        .command()
        .env("GROK_HOME", fixture.root.path().join("grok-home"))
        .args(["subscription", "status", "--json", "--schema-version", "2"])
        .output()
        .unwrap();
    assert!(v2.status.success());
    let v2: Value = serde_json::from_slice(&v2.stdout).unwrap();
    assert_eq!(v2["schema_version"], 2);
    assert_eq!(v2["data"]["providers"][2], report);
    assert!(!fixture.root.path().join("agent-called").exists());
}

#[test]
fn grok_v2_status_distinguishes_signout_unknown_quota_and_failed_billing() {
    let fixture = CliFixture::new();
    grok_billing_fixture(
        &fixture,
        r#""error":{"code":-32000,"message":"Authentication required","data":"Authentication required to fetch billing data"}"#,
    );
    let report = grok_v2_report(&fixture);
    assert_eq!(report["authentication"]["value"]["status"], "signed_out");
    assert_eq!(report["quota"]["reason"], "not_applicable");
    assert_eq!(report["outcome"], "complete");

    std::fs::write(fixture.root.path().join("grok-exit"), "7").unwrap();
    let report = grok_v2_report(&fixture);
    assert_eq!(report["authentication"]["value"]["status"], "signed_out");
    assert_eq!(report["plan"]["reason"], "not_applicable");
    assert_eq!(report["quota"]["reason"], "not_applicable");
    assert_eq!(report["outcome"], "partial");
    assert_eq!(report["probes"][1]["outcome"], "partial");
    assert_eq!(report["probes"][1]["reason"], "exit_nonzero");

    grok_billing_fixture(
        &fixture,
        r#""result":{"subscription_tier":"SuperGrok","config":{"creditUsagePercent":25}}"#,
    );
    std::fs::write(fixture.root.path().join("grok-exit"), "7").unwrap();
    let report = grok_v2_report(&fixture);
    assert_eq!(report["outcome"], "unavailable");
    assert_eq!(report["probes"][1]["outcome"], "failed");
    assert_eq!(report["probes"][1]["reason"], "exit_nonzero");
    for field in ["authentication", "plan", "quota"] {
        assert_eq!(
            report[field],
            json!({"state":"unavailable","reason":"exit_nonzero","source":"grok.billing"})
        );
    }

    grok_billing_fixture(
        &fixture,
        r#""result":{"subscription_tier":"private-admin-name","config":{"monthlyLimit":{"val":1000}}}"#,
    );
    let report = grok_v2_report(&fixture);
    assert_eq!(report["authentication"]["value"]["status"], "signed_in");
    assert_eq!(report["plan"]["reason"], "not_reported");
    assert_eq!(report["quota"]["reason"], "not_reported");

    grok_billing_fixture(
        &fixture,
        r#""result":{"subscription_tier":"SuperGrok","config":{"creditUsagePercent":-1}}"#,
    );
    let report = grok_v2_report(&fixture);
    assert_eq!(report["plan"]["value"], "SuperGrok");
    assert_eq!(report["quota"]["reason"], "invalid_response");
    assert_eq!(report["outcome"], "partial");

    grok_billing_fixture(
        &fixture,
        r#""error":{"code":-32000,"message":"Authentication required","data":"private-provider-diagnostic"}"#,
    );
    let report = grok_v2_report(&fixture);
    assert_eq!(report["authentication"]["state"], "unavailable");
    assert_eq!(report["quota"]["reason"], "protocol_error");
    assert_eq!(report["outcome"], "unavailable");
}

#[test]
fn grok_v2_status_refuses_an_unverified_grok_executable() {
    let fixture = CliFixture::new();
    fixture.executable(
        "grok",
        r#"
        if [ "$*" = "--no-auto-update --version" ]; then printf '2026.11.22-e9042b2\n'; exit 0; fi
        : > "$HOME/billing-called"
        exit 99
        "#,
    );
    let report = grok_v2_report(&fixture);
    assert_eq!(report["version"]["reason"], "invalid_response");
    assert_eq!(report["quota"]["reason"], "prerequisite_failed");
    assert!(!fixture.root.path().join("billing-called").exists());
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
        for provider in [Provider::Claude, Provider::GrokBuild, Provider::Antigravity] {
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
        assert!(error.contains("subscription status [--json [--schema-version VERSION]]"));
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
