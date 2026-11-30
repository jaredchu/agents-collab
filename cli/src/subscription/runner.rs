//! Bounded local child processes for provider adapters. Output stays at the
//! adapter boundary. Only parsed evidence and allowlisted reasons reach a report.

use super::Reason;
use serde_json::{Map, Value, json};
use std::{
    collections::HashSet,
    env,
    ffi::{CString, OsStr},
    io::{self, Read, Write},
    os::{
        fd::AsRawFd,
        unix::{ffi::OsStrExt, process::CommandExt},
    },
    path::{Path, PathBuf},
    process::{Child, ChildStderr, ChildStdin, ChildStdout, Command, ExitStatus, Stdio},
    thread,
    time::{Duration, Instant},
};

pub struct CommandOutput {
    pub stdout: Vec<u8>,
    pub stderr: Vec<u8>,
    pub exit_code: i32,
}

pub trait ProbeRunner {
    fn find_executable(&self, name: &str) -> Option<PathBuf>;
    fn one_shot(&mut self, executable: &Path, args: &[&str]) -> Result<CommandOutput, Reason>;
    fn rpc(&mut self, executable: &Path, args: &[&str])
    -> Result<Box<dyn RpcSession + '_>, Reason>;
}

pub trait RpcSession {
    fn notify(&mut self, method: &str, params: Option<Value>) -> Result<(), Reason>;
    fn request(&mut self, method: &str, params: Option<Value>) -> Result<Value, Reason>;
    /// Close stdin, drain and reap. On error, the adapter keeps any earlier
    /// validated replies that are independently usable.
    fn finish(self: Box<Self>) -> Result<(), Reason>;
}

#[derive(Clone, Copy)]
struct Limits {
    one_shot: Duration,
    rpc: Duration,
    provider: Duration,
    cleanup: Duration,
    stdout: usize,
    stderr: usize,
}

impl Limits {
    const DEFAULT: Self = Self {
        one_shot: Duration::from_secs(10),
        rpc: Duration::from_secs(20),
        provider: Duration::from_secs(30),
        cleanup: Duration::from_secs(1),
        stdout: 256 * 1024,
        stderr: 64 * 1024,
    };
}

/// Construct a new runner at the start of each provider. An RPC session
/// borrows it exclusively for the lifetime of its child.
pub struct SystemRunner {
    limits: Limits,
    deadline: Instant,
    cleanup_incomplete: bool,
}

impl SystemRunner {
    pub fn new() -> Self {
        Self::with_limits(Limits::DEFAULT)
    }

    fn with_limits(limits: Limits) -> Self {
        Self {
            limits,
            deadline: Instant::now() + limits.provider,
            cleanup_incomplete: false,
        }
    }

    fn launch(
        &mut self,
        executable: &Path,
        args: &[&str],
        rpc: bool,
    ) -> Result<Process<'_>, Reason> {
        let now = Instant::now();
        if now >= self.deadline || self.cleanup_incomplete {
            return Err(Reason::Timeout);
        }
        let child_budget = if rpc {
            self.limits.rpc
        } else {
            self.limits.one_shot
        };
        let deadline = self.deadline.min(now + child_budget);
        let input = if rpc { Stdio::piped() } else { Stdio::null() };
        let mut child = Command::new(executable)
            .args(args)
            .stdin(input)
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .process_group(0)
            .spawn()
            .map_err(|_| Reason::SpawnFailed)?;
        let process = Process {
            deadline,
            provider_deadline: self.deadline,
            limits: self.limits,
            cleanup_incomplete: &mut self.cleanup_incomplete,
            stdin: child.stdin.take(),
            stdout: child.stdout.take(),
            stderr: child.stderr.take(),
            child: Some(child),
            out: Vec::new(),
            err: Vec::new(),
        };
        process.set_nonblocking()?;
        Ok(process)
    }
}

impl Default for SystemRunner {
    fn default() -> Self {
        Self::new()
    }
}

impl ProbeRunner for SystemRunner {
    fn find_executable(&self, name: &str) -> Option<PathBuf> {
        find_executable(name, env::var_os("PATH").as_deref())
    }

    fn one_shot(&mut self, executable: &Path, args: &[&str]) -> Result<CommandOutput, Reason> {
        self.launch(executable, args, false)?.finish()
    }

    fn rpc(
        &mut self,
        executable: &Path,
        args: &[&str],
    ) -> Result<Box<dyn RpcSession + '_>, Reason> {
        let io = self.launch(executable, args, true)?;
        Ok(Box::new(JsonLineSession {
            io: Ok(io),
            read_offset: 0,
            used_ids: HashSet::new(),
        }))
    }
}

fn find_executable(name: &str, path: Option<&OsStr>) -> Option<PathBuf> {
    env::split_paths(path?).find_map(|dir| {
        let path = dir.join(name);
        if !path.is_file() {
            return None;
        }
        let path = std::path::absolute(path).ok()?;
        let path_c = CString::new(path.as_os_str().as_bytes()).ok()?;
        // The CString is NUL-terminated and lives through the call.
        (unsafe { libc::access(path_c.as_ptr(), libc::X_OK) } == 0).then_some(path)
    })
}

struct Process<'a> {
    child: Option<Child>,
    stdin: Option<ChildStdin>,
    stdout: Option<ChildStdout>,
    stderr: Option<ChildStderr>,
    out: Vec<u8>,
    err: Vec<u8>,
    deadline: Instant,
    provider_deadline: Instant,
    limits: Limits,
    cleanup_incomplete: &'a mut bool,
}

impl Process<'_> {
    fn set_nonblocking(&self) -> Result<(), Reason> {
        let pipes = [
            self.stdin.as_ref().map(AsRawFd::as_raw_fd),
            self.stdout.as_ref().map(AsRawFd::as_raw_fd),
            self.stderr.as_ref().map(AsRawFd::as_raw_fd),
        ];
        for fd in pipes.into_iter().flatten() {
            // These are live pipe descriptors owned by this Process.
            let flags = unsafe { libc::fcntl(fd, libc::F_GETFL) };
            if flags == -1
                || unsafe { libc::fcntl(fd, libc::F_SETFL, flags | libc::O_NONBLOCK) } == -1
            {
                return Err(Reason::SpawnFailed);
            }
        }
        Ok(())
    }

    fn pump(&mut self, outgoing: &mut &[u8]) -> Result<(), Reason> {
        let mut fds = [
            poll_fd(self.stdout.as_ref(), libc::POLLIN),
            poll_fd(self.stderr.as_ref(), libc::POLLIN),
            poll_fd(
                self.stdin.as_ref().filter(|_| !outgoing.is_empty()),
                libc::POLLOUT,
            ),
        ];
        poll(&mut fds, self.deadline)?;
        if fds[0].revents != 0 {
            drain(&mut self.stdout, &mut self.out, self.limits.stdout)?;
        }
        if fds[1].revents != 0 {
            drain(&mut self.stderr, &mut self.err, self.limits.stderr)?;
        }
        if fds[2].revents != 0 {
            let pipe = self.stdin.as_mut().expect("registered writable pipe");
            match pipe.write(outgoing) {
                Ok(0) => return Err(Reason::ProtocolError),
                Ok(n) => *outgoing = &outgoing[n..],
                Err(e) if retry_io(&e) => {}
                Err(_) => return Err(Reason::ProtocolError),
            }
        }
        Ok(())
    }

    fn finish(mut self) -> Result<CommandOutput, Reason> {
        self.stdin.take();
        while self.stdout.is_some() || self.stderr.is_some() {
            self.pump(&mut &[][..])?;
        }
        let status = wait_child(self.child.as_mut().expect("child is owned"), self.deadline)?;
        self.child.take();
        let exit_code = status.code().ok_or(Reason::ExitNonzero)?;
        Ok(CommandOutput {
            stdout: std::mem::take(&mut self.out),
            stderr: std::mem::take(&mut self.err),
            exit_code,
        })
    }
}

impl Drop for Process<'_> {
    fn drop(&mut self) {
        let Some(mut child) = self.child.take() else {
            return;
        };
        // An unreaped child keeps its PID reserved. It is also the process
        // group leader, so this reaches descendants holding either pipe open.
        unsafe { libc::kill(-(child.id() as libc::pid_t), libc::SIGKILL) };
        self.stdin.take();
        self.stdout.take();
        self.stderr.take();
        let now = Instant::now();
        let cleanup = now + self.limits.cleanup;
        let deadline = if now < self.provider_deadline {
            cleanup.min(self.provider_deadline)
        } else {
            cleanup
        };
        if wait_child(&mut child, deadline).is_err() {
            // Keep this provider from starting a second child if the kernel
            // cannot reap the first one within the cleanup budget.
            *self.cleanup_incomplete = true;
            let _ = thread::Builder::new().spawn(move || {
                let _ = child.wait();
            });
        }
    }
}

fn poll_fd(pipe: Option<&impl AsRawFd>, events: libc::c_short) -> libc::pollfd {
    libc::pollfd {
        fd: pipe.map_or(-1, AsRawFd::as_raw_fd),
        events,
        revents: 0,
    }
}

fn poll(fds: &mut [libc::pollfd], deadline: Instant) -> Result<(), Reason> {
    loop {
        let time = remaining(deadline)?;
        let timeout = time.as_millis().clamp(1, libc::c_int::MAX as u128) as libc::c_int;
        // poll only mutates entries in this live array of descriptors.
        let ready = unsafe { libc::poll(fds.as_mut_ptr(), fds.len() as libc::nfds_t, timeout) };
        if ready > 0 {
            remaining(deadline)?;
            return Ok(());
        }
        if ready < 0 && io::Error::last_os_error().kind() != io::ErrorKind::Interrupted {
            return Err(Reason::ProtocolError);
        }
    }
}

fn remaining(deadline: Instant) -> Result<Duration, Reason> {
    let time = deadline.saturating_duration_since(Instant::now());
    if time.is_zero() {
        Err(Reason::Timeout)
    } else {
        Ok(time)
    }
}

fn wait_child(child: &mut Child, deadline: Instant) -> Result<ExitStatus, Reason> {
    loop {
        let time = remaining(deadline)?;
        match child.try_wait() {
            Ok(Some(status)) => return Ok(status),
            Ok(None) => thread::sleep(time.min(Duration::from_millis(5))),
            Err(e) if e.kind() == io::ErrorKind::Interrupted => {}
            Err(_) => return Err(Reason::ProtocolError),
        }
    }
}

fn retry_io(e: &io::Error) -> bool {
    matches!(
        e.kind(),
        io::ErrorKind::Interrupted | io::ErrorKind::WouldBlock
    )
}

fn drain<R: Read>(pipe: &mut Option<R>, output: &mut Vec<u8>, limit: usize) -> Result<(), Reason> {
    let Some(reader) = pipe.as_mut() else {
        return Ok(());
    };
    let mut buffer = [0; 8192];
    match reader.read(&mut buffer) {
        Ok(0) => *pipe = None,
        Ok(n) => {
            if n > limit.saturating_sub(output.len()) {
                return Err(Reason::OutputLimit);
            }
            output.extend_from_slice(&buffer[..n]);
        }
        Err(e) if retry_io(&e) => {}
        Err(_) => return Err(Reason::ProtocolError),
    }
    Ok(())
}

struct JsonLineSession<'a> {
    io: Result<Process<'a>, Reason>,
    read_offset: usize,
    used_ids: HashSet<u64>,
}

impl JsonLineSession<'_> {
    fn exchange<T>(
        &mut self,
        operation: impl FnOnce(&mut Process<'_>, &mut usize) -> Result<T, Reason>,
    ) -> Result<T, Reason> {
        let process = self.io.as_mut().map_err(|reason| *reason)?;
        let result = operation(process, &mut self.read_offset);
        if let Err(reason) = &result {
            // Drop and reap immediately. The adapter retains its previous
            // successful replies and sees the same failure on later calls.
            self.io = Err(*reason);
        }
        result
    }
}

fn send(io: &mut Process<'_>, message: Map<String, Value>) -> Result<usize, Reason> {
    let mut payload = serde_json::to_vec(&message).map_err(|_| Reason::ProtocolError)?;
    payload.push(b'\n');
    let mut bytes = payload.as_slice();
    while !bytes.is_empty() {
        io.pump(&mut bytes)?;
    }
    // pump drains before writing. Unread pipe bytes can include the new
    // reply after the last write, while everything in this buffer predates it.
    Ok(io.out.len())
}

fn receive(
    io: &mut Process<'_>,
    read_offset: &mut usize,
    id: u64,
    sent_after: usize,
) -> Result<Value, Reason> {
    loop {
        remaining(io.deadline)?;
        let tail = &io.out[*read_offset..];
        if let Some(end) = tail.iter().position(|&byte| byte == b'\n') {
            let frame = &tail[..end];
            let start = *read_offset;
            *read_offset += end + 1;
            // A frame buffered before the request was fully written cannot answer it.
            if start < sent_after {
                continue;
            }
            let reply: Value = serde_json::from_slice(frame).map_err(|_| Reason::ProtocolError)?;
            if !reply.is_object() {
                return Err(Reason::ProtocolError);
            }
            if reply.get("method").is_some() || reply["id"].as_u64() != Some(id) {
                continue;
            }
            return match (reply.get("result"), reply.get("error")) {
                (Some(result), None) => Ok(result.clone()),
                _ => Err(Reason::ProtocolError),
            };
        }
        if io.stdout.is_none() {
            return Err(Reason::ProtocolError);
        }
        io.pump(&mut &[][..])?;
    }
}

impl RpcSession for JsonLineSession<'_> {
    fn notify(&mut self, method: &str, params: Option<Value>) -> Result<(), Reason> {
        self.exchange(|io, _| send(io, rpc_message(method, params)).map(|_| ()))
    }

    fn request(&mut self, method: &str, params: Option<Value>) -> Result<Value, Reason> {
        let deadline = self.io.as_ref().map_err(|reason| *reason)?.deadline;
        let id = loop {
            let random = remaining(deadline)
                .and_then(|_| getrandom::u64().map_err(|_| Reason::ProtocolError));
            let random = match random {
                Ok(random) => random,
                Err(reason) => {
                    self.io = Err(reason);
                    return Err(reason);
                }
            };
            // Keep IDs exactly representable by JSON peers using IEEE 754 numbers.
            let id = random & ((1 << 53) - 1);
            if self.used_ids.insert(id) {
                break id;
            }
        };
        let mut message = rpc_message(method, params);
        message.insert("id".into(), json!(id));
        self.exchange(|io, offset| {
            let sent_after = send(io, message)?;
            receive(io, offset, id, sent_after)
        })
    }

    fn finish(self: Box<Self>) -> Result<(), Reason> {
        let output = self.io?.finish()?;
        if output.exit_code == 0 {
            Ok(())
        } else {
            Err(Reason::ExitNonzero)
        }
    }
}

fn rpc_message(method: &str, params: Option<Value>) -> Map<String, Value> {
    let mut message = Map::new();
    message.insert("method".into(), Value::String(method.into()));
    if let Some(params) = params {
        message.insert("params".into(), params);
    }
    message
}

#[cfg(test)]
mod tests;
