use agents_collab::subscription::{
    ProbeOptions, Report, ReportVersion, claude_stream, statusline, watch,
};
use clap::Parser;
use std::{
    fs::OpenOptions,
    io::{self, Read, Write},
    num::NonZeroU64,
    os::unix::fs::OpenOptionsExt,
    path::{Component, PathBuf},
};

#[derive(Parser)]
#[command(
    version,
    about = "Local collaboration records and read-only subscription checks. Never dispatches models."
)]
struct Args {
    /// task, artifact, packet, assignment, review, finding, backend, or subscription
    /// Subscription actions include status, watch, claude-statusline, and claude-stream
    entity: String,
    /// See docs/cli.md for the version-1 command contracts
    action: String,
    #[arg(long)]
    record: Option<PathBuf>,
    #[arg(long)]
    input: Option<PathBuf>,
    #[arg(long)]
    profile: Option<PathBuf>,
    #[arg(long)]
    key: Option<String>,
    #[arg(long)]
    expect: Option<u64>,
    #[arg(long)]
    actor: Option<String>,
    #[arg(long)]
    json: bool,
    /// JSON schema for subscription status (2 = Grok Build, default; 1 = Cursor)
    #[arg(long, value_enum, requires = "json")]
    schema_version: Option<ReportVersion>,
    /// Seconds between subscription watch refreshes (default: 60)
    #[arg(long = "refresh-interval", alias = "interval", value_name = "SECONDS")]
    interval: Option<NonZeroU64>,
    /// Report only Gemini Models quota for Antigravity
    #[arg(long = "agy-gemini-only", alias = "gemini-only")]
    gemini_only: bool,
    /// Private Claude quota snapshot file (overrides backend.json for status and watch)
    #[arg(long, value_name = "FILE")]
    claude_quota_snapshot: Option<PathBuf>,
    #[arg(long, requires = "claude_quota_snapshot", hide = true)]
    claude_quota_directory_id: Option<String>,
}

impl Args {
    fn has_record_options(&self) -> bool {
        self.record.is_some()
            || self.input.is_some()
            || self.profile.is_some()
            || self.key.is_some()
            || self.expect.is_some()
            || self.actor.is_some()
    }

    fn subscription_probe_options(&self) -> ProbeOptions {
        ProbeOptions {
            gemini_only: self.gemini_only,
            claude_quota_snapshot: self
                .claude_quota_snapshot
                .clone()
                .or_else(configured_claude_snapshot),
            require_private_claude_directory: self.claude_quota_snapshot.is_none(),
        }
    }
}

fn configured_claude_snapshot() -> Option<PathBuf> {
    const MAX_SELECTOR_BYTES: usize = 16 * 1024;
    #[derive(serde::Deserialize)]
    #[serde(deny_unknown_fields)]
    struct Selector {
        version: u32,
        mode: String,
        binary: PathBuf,
        claude_quota_snapshot: PathBuf,
    }

    let home = PathBuf::from(std::env::var_os("HOME")?);
    if !home.is_absolute() {
        return None;
    }
    let file = OpenOptions::new()
        .read(true)
        .custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK | libc::O_NOCTTY)
        .open(home.join(".config/agents-collab/backend.json"))
        .ok()?;
    if !file.metadata().ok()?.is_file() {
        return None;
    }
    let mut bytes = Vec::new();
    file.take((MAX_SELECTOR_BYTES + 1) as u64)
        .read_to_end(&mut bytes)
        .ok()?;
    if bytes.len() > MAX_SELECTOR_BYTES {
        return None;
    }
    let selector: Selector = serde_json::from_slice(&bytes).ok()?;
    let path = selector.claude_quota_snapshot;
    (selector.version == 1
        && selector.mode == "cli"
        && selector.binary.is_absolute()
        && path.is_absolute()
        && !path.components().any(|part| part == Component::ParentDir)
        && path.file_name().is_some()
        && !path
            .as_os_str()
            .as_encoded_bytes()
            .iter()
            .any(u8::is_ascii_control))
    .then_some(path)
}

/// Profile transports this build's engine accepts. Keep in step with the
/// transport list in profile.rs; adapters probe this before creating tasks.
const TRANSPORTS: [&str; 6] = [
    "host",
    "codex-native",
    "claude-cli",
    "antigravity-cli",
    "cursor-cli",
    "grok-build-cli",
];
fn main() {
    let a = Args::parse();
    if a.entity == "subscription" {
        match a.action.as_str() {
            "status"
                if !a.has_record_options()
                    && a.interval.is_none()
                    && a.claude_quota_directory_id.is_none() =>
            {
                let version = a.schema_version.unwrap_or(ReportVersion::V2);
                subscription_status(a.json, version, &a.subscription_probe_options());
            }
            "watch"
                if !a.has_record_options() && !a.json && a.claude_quota_directory_id.is_none() =>
            {
                if let Err(error) = watch::run(a.interval, a.subscription_probe_options()) {
                    eprintln!("error: {error}");
                    std::process::exit(1);
                }
            }
            "agy-statusline"
                if !a.has_record_options()
                    && !a.json
                    && a.interval.is_none()
                    && !a.gemini_only
                    && a.schema_version.is_none()
                    && a.claude_quota_snapshot.is_none()
                    && a.claude_quota_directory_id.is_none() =>
            {
                agents_collab::subscription::runner::capture_agy_account();
            }
            "claude-statusline"
                if !a.has_record_options()
                    && !a.json
                    && a.interval.is_none()
                    && !a.gemini_only
                    && a.claude_quota_directory_id.is_none() =>
            {
                let Some(path) = a.claude_quota_snapshot.as_deref() else {
                    eprintln!(
                        "error: subscription claude-statusline requires --claude-quota-snapshot FILE"
                    );
                    std::process::exit(2);
                };
                if let Err(error) = statusline::capture(path, io::stdin().lock()) {
                    eprintln!("error: could not update the Claude quota snapshot: {error}");
                    std::process::exit(1);
                }
            }
            "claude-stream"
                if !a.has_record_options() && !a.json && a.interval.is_none() && !a.gemini_only =>
            {
                let Some(path) = a.claude_quota_snapshot.as_deref() else {
                    eprintln!(
                        "error: subscription claude-stream requires --claude-quota-snapshot FILE"
                    );
                    std::process::exit(2);
                };
                if let Err(error) = claude_stream::collect(
                    path,
                    a.claude_quota_directory_id.as_deref(),
                    io::stdin().lock(),
                    io::stdout().lock(),
                ) {
                    eprintln!("error: {error}");
                    std::process::exit(1);
                }
            }
            _ => {
                eprintln!(
                    "error: expected subscription status [--json [--schema-version VERSION]], watch [--refresh-interval SECONDS], claude-statusline, or claude-stream"
                );
                std::process::exit(2);
            }
        };
        return;
    }
    if a.interval.is_some()
        || a.gemini_only
        || a.claude_quota_snapshot.is_some()
        || a.schema_version.is_some()
    {
        eprintln!("error: subscription options require a subscription command");
        std::process::exit(2);
    }
    if a.entity == "backend" && a.action == "capabilities" {
        // Read-only probe: no record, input, profile or mutation options.
        if !a.json || a.has_record_options() {
            eprintln!("error: backend capabilities accepts only --json");
            std::process::exit(2);
        }
        println!(
            "{}",
            serde_json::json!({"schema_version":1,"ok":true,"data":{
                "capabilities":1,"version":env!("CARGO_PKG_VERSION"),
                "transports":TRANSPORTS,"writer_recipes":true,"claude_quota_capture":true,
                "claude_quota_directory_pin":true,"writes":false}})
        );
        return;
    }
    let result = agents_collab::run(agents_collab::Request {
        command: format!("{} {}", a.entity, a.action),
        record: a.record,
        input: a.input,
        profile: a.profile,
        key: a.key,
        expect: a.expect,
        actor: a.actor,
    });
    match result {
        Ok(v) => {
            if a.json {
                println!(
                    "{}",
                    serde_json::json!({"schema_version":1,"ok":true,"data":v})
                );
            } else {
                println!("{}", serde_json::to_string_pretty(&v).unwrap());
            }
        }
        Err(e) => {
            if a.json {
                println!(
                    "{}",
                    serde_json::json!({"schema_version":1,"ok":false,"error":{"kind":"operation_rejected","message":e.to_string()}})
                );
            } else {
                eprintln!("error: {e:#}");
            }
            std::process::exit(1);
        }
    }
}

fn subscription_status(json: bool, version: ReportVersion, options: &ProbeOptions) {
    let (body, failed) = match Report::current(options, version) {
        Ok(report) if json => (format!("{}\n", report.json()), false),
        Ok(report) => (report.human(), false),
        Err(error) if json => (format!("{}\n", Report::json_error(error, version)), true),
        Err(error) => {
            eprintln!("error: {error}");
            std::process::exit(1);
        }
    };
    if io::stdout().write_all(body.as_bytes()).is_err() {
        eprintln!("error: could not write subscription status report");
        std::process::exit(1);
    }
    if failed {
        std::process::exit(1);
    }
}
