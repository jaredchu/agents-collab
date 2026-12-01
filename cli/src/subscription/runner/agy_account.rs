//! Read a sanitized account observation from Antigravity's interactive status line.

use super::{Process, Reason, SystemRunner, probe_time, retry_io, wait_child};
use rustix::pty::{grantpt, ptsname, unlockpt};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::env;
use std::fs::{self, DirBuilder, File, OpenOptions};
use std::io::{self, Read, Write};
use std::os::{
    fd::AsRawFd,
    unix::{
        ffi::OsStrExt,
        fs::{DirBuilderExt, MetadataExt, OpenOptionsExt},
        process::{CommandExt, ExitStatusExt},
    },
};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::thread;
use std::time::{Duration, Instant};

const RECEIPT_DIR: &str = "AGENTS_COLLAB_AGY_ACCOUNT_DIR";
const MAX_STATUSLINE_BYTES: usize = 256 * 1024;

#[derive(Clone, Copy, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct AgyAccount {
    plan: Option<Plan>,
}

#[derive(Clone, Copy, Debug, Deserialize, Serialize)]
enum Plan {
    Free,
    Plus,
    Pro,
    Ultra,
}

impl AgyAccount {
    pub(crate) fn plan(self) -> Option<&'static str> {
        self.plan.map(|plan| match plan {
            Plan::Free => "Free",
            Plan::Plus => "Google AI Plus",
            Plan::Pro => "Google AI Pro",
            Plan::Ultra => "Google AI Ultra",
        })
    }

    fn from_status_line(payload: &Value) -> Option<Self> {
        if payload["product"].as_str() != Some("antigravity")
            || !payload["email"]
                .as_str()
                .is_some_and(|email| !email.trim().is_empty())
        {
            return None;
        }
        let plan = match payload["plan_tier"]
            .as_str()
            .unwrap_or("")
            .trim()
            .to_ascii_lowercase()
            .as_str()
        {
            "free" => Some(Plan::Free),
            "plus" | "google ai plus" => Some(Plan::Plus),
            "pro" | "google ai pro" => Some(Plan::Pro),
            "ultra" | "google ai ultra" => Some(Plan::Ultra),
            _ => None,
        };
        Some(Self { plan })
    }
}

/// Internal status-line callback. Raw provider payloads remain in memory.
pub fn capture_agy_account() {
    let Some(dir) = env::var_os(RECEIPT_DIR).map(PathBuf::from) else {
        return;
    };
    if !dir.is_absolute()
        || !dir
            .file_name()
            .and_then(|name| name.to_str())
            .is_some_and(|name| name.starts_with("agents-collab-agy-"))
        || !fs::symlink_metadata(&dir).is_ok_and(|metadata| {
            metadata.is_dir()
                && metadata.mode() & 0o777 == 0o700
                && metadata.uid() == unsafe { libc::geteuid() }
        })
    {
        return;
    }
    let mut bytes = Vec::new();
    if io::stdin()
        .take((MAX_STATUSLINE_BYTES + 1) as u64)
        .read_to_end(&mut bytes)
        .is_err()
        || bytes.len() > MAX_STATUSLINE_BYTES
    {
        return;
    }
    let Some(account) = serde_json::from_slice(&bytes)
        .ok()
        .and_then(|p| AgyAccount::from_status_line(&p))
    else {
        return;
    };
    let receipt = dir.join("account.json");
    let pending = dir.join("account.pending");
    // Serialize only the allowlisted plan, and publish a complete receipt.
    // Repeated renders may replace an earlier receipt without exposing PII.
    if let Ok(file) = OpenOptions::new()
        .write(true)
        .create_new(true)
        .mode(0o600)
        .open(&pending)
    {
        if serde_json::to_writer(file, &account).is_ok() {
            let _ = fs::rename(&pending, receipt);
        } else {
            let _ = fs::remove_file(pending);
        }
    }
}

struct PrivateDirectory(PathBuf);

impl PrivateDirectory {
    fn create() -> Result<Self, Reason> {
        let root = env::temp_dir()
            .canonicalize()
            .map_err(|_| Reason::SpawnFailed)?;
        let id = getrandom::u64().map_err(|_| Reason::SpawnFailed)?;
        let path = root.join(format!("agents-collab-agy-{id:016x}"));
        DirBuilder::new()
            .mode(0o700)
            .create(&path)
            .map_err(|_| Reason::SpawnFailed)?;
        Ok(Self(path))
    }
}

impl Drop for PrivateDirectory {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn account_settings(executable: &Path) -> Option<String> {
    let executable = executable.to_str()?;
    let command = format!(
        "'{}' subscription agy-statusline",
        executable.replace('\'', "'\\''")
    );
    Some(json!({
        "statusLine": {"type":"command","command":command,"enabled":true,"stack_with_default":true},
        "useG1Credits":false,
        "toolPermission":"strict"
    }).to_string())
}

fn terminal_pair() -> io::Result<(File, File)> {
    let master = OpenOptions::new()
        .read(true)
        .write(true)
        .custom_flags(libc::O_NOCTTY | libc::O_NONBLOCK)
        .open("/dev/ptmx")?;
    grantpt(&master)?;
    unlockpt(&master)?;
    let name = ptsname(&master, Vec::new())?;
    let slave = OpenOptions::new()
        .read(true)
        .write(true)
        .custom_flags(libc::O_NOCTTY)
        .open(Path::new(std::ffi::OsStr::from_bytes(name.to_bytes())))?;
    let size = libc::winsize {
        ws_row: 36,
        ws_col: 120,
        ws_xpixel: 0,
        ws_ypixel: 0,
    };
    // The slave and window buffer remain valid until ioctl returns.
    if unsafe { libc::ioctl(slave.as_raw_fd(), libc::TIOCSWINSZ, &size) } == -1 {
        return Err(io::Error::last_os_error());
    }
    Ok((master, slave))
}

impl SystemRunner {
    pub(super) fn probe_agy_account(
        &mut self,
        executable: &Path,
    ) -> Result<Option<AgyAccount>, Reason> {
        let deadline = self.deadline.min(Instant::now() + Duration::from_secs(12));
        probe_time(deadline, self.stop.as_deref())?;
        if self.cleanup_incomplete {
            return Err(Reason::Timeout);
        }
        let dir = PrivateDirectory::create()?;
        let host = env::current_exe().map_err(|_| Reason::SpawnFailed)?;
        let settings = account_settings(&host).ok_or(Reason::SpawnFailed)?;
        let (master, slave) = terminal_pair().map_err(|_| Reason::SpawnFailed)?;
        let stdin = slave.try_clone().map_err(|_| Reason::SpawnFailed)?;
        let stdout = slave.try_clone().map_err(|_| Reason::SpawnFailed)?;
        let mut command = Command::new(executable);
        command
            .current_dir(&dir.0)
            .args(["--settings", &settings])
            .env(RECEIPT_DIR, &dir.0)
            .env("TERM", "xterm-256color")
            .stdin(Stdio::from(stdin))
            .stdout(Stdio::from(stdout))
            .stderr(Stdio::from(slave));
        // Stdio is installed first. Own a new session and its controlling terminal.
        unsafe {
            command.pre_exec(|| {
                if libc::setsid() == -1
                    || libc::ioctl(libc::STDIN_FILENO, libc::TIOCSCTTY as _, 0) == -1
                {
                    return Err(io::Error::last_os_error());
                }
                Ok(())
            });
        }
        let child = command.spawn().map_err(|_| Reason::SpawnFailed)?;
        drop(command);
        let mut process = Process {
            child: Some(child),
            stdin: None,
            stdout: None,
            stderr: None,
            out: Vec::new(),
            err: Vec::new(),
            deadline,
            provider_deadline: self.deadline,
            limits: self.limits,
            cleanup_incomplete: &mut self.cleanup_incomplete,
            stop: self.stop.as_deref(),
        };
        // Dropping the master before process cleanup releases the controlling terminal.
        await_account(master, &mut process, &dir.0.join("account.json"))
    }
}

fn await_account(
    mut master: File,
    process: &mut Process<'_>,
    path: &Path,
) -> Result<Option<AgyAccount>, Reason> {
    let mut account = None;
    let mut total = 0;
    let mut buffer = [0; 8192];
    let mut close_at = None;
    let account_only_until = process.deadline - Duration::from_secs(1);
    loop {
        let time = probe_time(process.deadline, process.stop)?;
        if let Some(status) = process
            .child
            .as_mut()
            .expect("owned child")
            .try_wait()
            .map_err(|_| Reason::ProtocolError)?
        {
            process.child.take();
            return if status.success() {
                Ok(account)
            } else {
                Err(Reason::ExitNonzero)
            };
        }
        if close_at.is_some_and(|deadline| Instant::now() >= deadline) {
            break;
        }
        if close_at.is_none() {
            match OpenOptions::new()
                .read(true)
                .custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK)
                .open(path)
            {
                Ok(file) => {
                    if !file.metadata().is_ok_and(|metadata| metadata.is_file()) {
                        return Err(Reason::InvalidResponse);
                    }
                    let mut bytes = Vec::new();
                    file.take(257)
                        .read_to_end(&mut bytes)
                        .map_err(|_| Reason::InvalidResponse)?;
                    if bytes.len() > 256 {
                        return Err(Reason::InvalidResponse);
                    }
                    let latest: AgyAccount =
                        serde_json::from_slice(&bytes).map_err(|_| Reason::InvalidResponse)?;
                    account = Some(latest);
                    let now = Instant::now();
                    // Startup can report the account before its plan arrives.
                    if latest.plan().is_some() || now >= account_only_until {
                        // Ctrl-D exits an empty prompt without sending a turn.
                        master
                            .write_all(b"\x04")
                            .map_err(|_| Reason::ProtocolError)?;
                        close_at = Some(now + Duration::from_millis(300));
                    }
                }
                Err(error) if error.kind() == io::ErrorKind::NotFound => {}
                _ => return Err(Reason::InvalidResponse),
            }
        }
        match master.read(&mut buffer) {
            Ok(0) => break,
            Ok(n) => {
                total += n;
                if total > process.limits.stdout {
                    return Err(Reason::OutputLimit);
                }
            }
            Err(error) if retry_io(&error) => thread::sleep(time.min(Duration::from_millis(25))),
            Err(error) if error.raw_os_error() == Some(libc::EIO) => break,
            Err(_) => return Err(Reason::ProtocolError),
        }
    }
    drop(master);
    let child = process.child.as_mut().expect("owned child");
    let graceful_deadline = process
        .deadline
        .min(Instant::now() + Duration::from_millis(400));
    let mut killed = false;
    let status = match wait_child(child, graceful_deadline, process.stop) {
        Ok(status) => status,
        Err(Reason::Timeout) if account.is_some() => {
            probe_time(process.deadline, process.stop)?;
            // The leader has not been reaped, so its process group is still ours.
            if unsafe { libc::kill(-(child.id() as libc::pid_t), libc::SIGKILL) } == 0 {
                killed = true;
            }
            wait_child(child, process.deadline, process.stop)?
        }
        Err(reason) => return Err(reason),
    };
    process.child.take();
    if status.success()
        || (account.is_some()
            && (status.signal() == Some(libc::SIGHUP)
                || (killed && status.signal() == Some(libc::SIGKILL))))
    {
        Ok(account)
    } else {
        Err(Reason::ExitNonzero)
    }
}
