use agents_collab::subscription::{
    Provider, Report, antigravity, claude, codex, cursor, runner::SystemRunner,
};
use clap::Parser;
use std::{
    io::{self, Write},
    path::PathBuf,
};

#[derive(Parser)]
#[command(
    version,
    about = "Local collaboration records and read-only subscription checks. Never dispatches models."
)]
struct Args {
    /// task, artifact, packet, assignment, review, finding, backend, or subscription
    /// (`subscription status [--json]` checks the installed provider CLIs)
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
}

/// Profile transports this build's engine accepts. Keep in step with the
/// transport list in profile.rs; adapters probe this before creating tasks.
const TRANSPORTS: [&str; 5] = [
    "host",
    "codex-native",
    "claude-cli",
    "antigravity-cli",
    "cursor-cli",
];
fn main() {
    let a = Args::parse();
    if a.entity == "subscription" {
        if a.action != "status" || a.has_record_options() {
            eprintln!("error: expected subscription status [--json]");
            std::process::exit(2);
        }
        subscription_status(a.json);
        return;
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
                "transports":TRANSPORTS,"writer_recipes":true,"writes":false}})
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

fn subscription_status(json: bool) {
    let report = Report::collect(|provider| {
        let mut runner = SystemRunner::new();
        match provider {
            Provider::Codex => codex::probe(&mut runner),
            Provider::Claude => claude::probe(&mut runner),
            Provider::Cursor => cursor::probe(&mut runner),
            Provider::Antigravity => antigravity::probe(&mut runner),
        }
    });
    let (body, failed) = match report {
        Ok(report) if json => (format!("{}\n", report.json()), false),
        Ok(report) => (report.human(), false),
        Err(error) if json => (format!("{}\n", Report::json_error(error)), true),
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
