use clap::Parser;
use std::path::PathBuf;

#[derive(Parser)]
#[command(
    version,
    about = "Local record-and-packet prototype. Never dispatches models."
)]
struct Args {
    /// task, artifact, packet, assignment, review, finding, or backend
    /// (`backend capabilities --json` is a read-only capability probe)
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
    if a.entity == "backend" && a.action == "capabilities" {
        // Read-only probe: no record, input, profile or mutation options.
        if !a.json
            || a.record.is_some()
            || a.input.is_some()
            || a.profile.is_some()
            || a.key.is_some()
            || a.expect.is_some()
            || a.actor.is_some()
        {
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
