use super::*;
use std::{fs, os::unix::fs::PermissionsExt};
use tempfile::tempdir;

const SH: &str = "/bin/sh";

fn run(runner: &mut SystemRunner, script: &str) -> Result<CommandOutput, Reason> {
    runner.one_shot(Path::new(SH), &["-c", script])
}

fn limits() -> Limits {
    Limits {
        one_shot: Duration::from_secs(2),
        rpc: Duration::from_secs(2),
        provider: Duration::from_secs(5),
        cleanup: Duration::from_millis(300),
        ..Limits::DEFAULT
    }
}

#[test]
fn lookup_requires_a_regular_executable_and_honors_search_order() {
    let tmp = tempdir().unwrap();
    let a = tmp.path().join("a");
    let b = tmp.path().join("b");
    fs::create_dir(&a).unwrap();
    fs::create_dir(&b).unwrap();
    fs::create_dir(a.join("provider")).unwrap();
    let executable = b.join("provider");
    fs::write(&executable, b"").unwrap();
    fs::set_permissions(&executable, fs::Permissions::from_mode(0o600)).unwrap();
    let search = env::join_paths([&a, &b]).unwrap();
    assert_eq!(find_executable("provider", Some(&search)), None);
    fs::set_permissions(&executable, fs::Permissions::from_mode(0o700)).unwrap();
    assert_eq!(find_executable("provider", Some(&search)), Some(executable));
    assert_eq!(find_executable("missing", Some(&search)), None);
    assert_eq!(find_executable("provider", None), None);
}

#[test]
fn desktop_codex_finds_user_and_system_bundles_without_path() {
    let tmp = tempdir().unwrap();
    let home = tmp.path().join("home");
    let system = tmp.path().join("system/Applications");
    let bundled =
        system.join("ChatGPT.app/Contents/Resources/codex-cli/CodexCLI.app/Contents/MacOS/codex");
    let user = home.join("Applications/Codex.app/Contents/Resources/codex");
    for file in [&bundled, &user] {
        fs::create_dir_all(file.parent().unwrap()).unwrap();
        fs::write(file, b"").unwrap();
    }
    fs::set_permissions(&bundled, fs::Permissions::from_mode(0o700)).unwrap();
    fs::set_permissions(&user, fs::Permissions::from_mode(0o600)).unwrap();
    assert_eq!(
        desktop_codex(Some(home.as_os_str()), None, &system),
        Some(bundled)
    );
    fs::set_permissions(&user, fs::Permissions::from_mode(0o700)).unwrap();
    assert_eq!(
        desktop_codex(Some(home.as_os_str()), None, &system),
        Some(user)
    );
}

#[test]
fn desktop_codex_ignores_empty_and_relative_roots() {
    let tmp = tempdir().unwrap();
    let system = tmp.path().join("system");
    let custom = tmp.path().join("custom");
    let bundle = "Codex.app/Contents/Resources/codex";
    for root in [&system, &custom] {
        let file = root.join(bundle);
        fs::create_dir_all(file.parent().unwrap()).unwrap();
        fs::write(&file, b"").unwrap();
        fs::set_permissions(&file, fs::Permissions::from_mode(0o700)).unwrap();
    }
    for path in ["", ".", "relative"] {
        assert_eq!(
            desktop_codex(Some(OsStr::new(path)), Some(OsStr::new(path)), &system),
            Some(system.join(bundle))
        );
    }
    assert_eq!(
        desktop_codex(None, Some(custom.as_os_str()), &system),
        Some(custom.join(bundle))
    );
}

#[test]
fn normal_nonzero_exit_keeps_both_streams_and_stdin_is_closed() {
    let mut runner = SystemRunner::with_limits(limits());
    let result = run(
        &mut runner,
        "if read -r line; then exit 42; fi; printf signed-out; printf diagnostic >&2; exit 1",
    )
    .expect("normal nonzero exit must preserve adapter evidence");
    assert_eq!(result.exit_code, 1);
    assert_eq!(result.stdout, b"signed-out");
    assert_eq!(result.stderr, b"diagnostic");
}

#[test]
fn stream_limits_are_independent_and_include_exact_boundary() {
    let mut runner = SystemRunner::with_limits(Limits {
        stdout: 4,
        stderr: 6,
        ..limits()
    });
    let accepted =
        run(&mut runner, "printf 1234; printf 123456 >&2").expect("exact caps are allowed");
    assert_eq!(accepted.stdout, b"1234");
    assert_eq!(accepted.stderr, b"123456");
    for script in ["printf 12345", "printf 1234567 >&2"] {
        assert!(matches!(run(&mut runner, script), Err(Reason::OutputLimit)));
    }
    assert!(run(&mut runner, "true").is_ok());
}

#[test]
fn expired_provider_budget_never_launches_a_process() {
    let tmp = tempdir().unwrap();
    let marker = tmp.path().join("launched");
    let mut runner = SystemRunner::with_limits(Limits {
        provider: Duration::ZERO,
        ..limits()
    });
    let result = runner.one_shot(
        Path::new(SH),
        &[
            "-c",
            "printf launched > \"$1\"",
            "--",
            marker.to_str().unwrap(),
        ],
    );
    assert!(matches!(result, Err(Reason::Timeout)));
    assert!(!marker.exists());
}

#[test]
fn times_out_and_reaps_child_when_descendant_holds_pipes_open() {
    let tmp = tempdir().unwrap();
    let marker = tmp.path().join("pid");
    let mut runner = SystemRunner::with_limits(Limits {
        provider: Duration::from_millis(500),
        ..limits()
    });
    let started = Instant::now();
    let result = runner.one_shot(
        Path::new(SH),
        &[
            "-c",
            "printf %s \"$$\" > \"$1\"; /bin/sleep 10 & exit 0",
            "--",
            marker.to_str().unwrap(),
        ],
    );
    assert!(matches!(result, Err(Reason::Timeout)));
    assert!(started.elapsed() < Duration::from_secs(2));
    let pid: libc::pid_t = fs::read_to_string(marker).unwrap().parse().unwrap();
    // Reaping is observable even though the shell exited before its descendant.
    assert_eq!(unsafe { libc::kill(pid, 0) }, -1);
    assert_eq!(io::Error::last_os_error().raw_os_error(), Some(libc::ESRCH));
}

const READ_RPC_ID: &str = r#"
    read_id() {
        IFS= read -r request || exit 99
        id=${request#*\"id\":}
        id=${id%%[!0-9]*}
        [ -n "$id" ] || exit 99
    }
"#;

#[test]
fn rpc_uses_one_session_and_ignores_interleaved_unmatched_replies() {
    let mut runner = SystemRunner::with_limits(limits());
    let script = [
        READ_RPC_ID,
        r#"
        read_id
        first_id=$id
        printf '%s\n' '{"method":"progress"}'
        printf '{"id":%s,"result":"unmatched"}\n' "$((id ^ 1))"
        printf '{"id":%s,"result":"ready"}\n' "$id"
        IFS= read -r initialized
        read_id
        printf '{"id":%s,"result":"old"}\n' "$first_id"
        printf '{"id":%s,"method":"server/request"}\n' "$id"
        printf '{"id":%s,"result":{"type":"chatgpt"}}\n' "$id"
        read_id
        printf '{"id":%s,"result":[0]}\n' "$id"
        IFS= read -r unexpected && exit 5
        exit 0
    "#,
    ]
    .join("\n");
    let mut session = runner.rpc(Path::new(SH), &["-c", &script]).unwrap();
    assert_eq!(session.request("initialize", None).unwrap(), "ready");
    session.notify("initialized", None).unwrap();
    let account = session.request("account/read", None).unwrap();
    assert_eq!(account["type"], "chatgpt");
    assert_eq!(
        session.request("account/rateLimits/read", None).unwrap(),
        json!([0])
    );
    assert!(session.finish().is_ok());
}

#[test]
fn rpc_later_failure_leaves_prior_reply_available() {
    let mut runner = SystemRunner::with_limits(Limits {
        rpc: Duration::from_millis(500),
        ..limits()
    });
    let script = [
        READ_RPC_ID,
        r#"
        read_id
        printf '{"id":%s,"result":{"type":"chatgpt"}}\n' "$id"
        read_id
        printf '{"id":%s,"result":"ignored"}\n' "$((id ^ 1))"
        /bin/sleep 10
    "#,
    ]
    .join("\n");
    let mut session = runner.rpc(Path::new(SH), &["-c", &script]).unwrap();
    let account = session.request("account/read", None).unwrap();
    assert_eq!(
        session.request("account/rateLimits/read", None),
        Err(Reason::Timeout)
    );
    assert_eq!(session.finish(), Err(Reason::Timeout));
    assert_eq!(account["type"], "chatgpt");
    assert!(run(&mut runner, "true").is_ok());
}

#[test]
fn rpc_write_excludes_frames_already_waiting_in_the_pipe() {
    let tmp = tempdir().unwrap();
    let ready = tmp.path().join("response-buffered");
    let mut runner = SystemRunner::with_limits(limits());
    let script = r#"
        printf '%s\n' '{"id":42,"result":"before request"}'
        printf ready > "$1"
        IFS= read -r request
        printf '%s\n' '{"id":42,"result":"after request"}'
        IFS= read -r unexpected && exit 99
        exit 0
    "#;
    let mut io = runner
        .launch(
            Path::new(SH),
            &["-c", script, "--", ready.to_str().unwrap()],
            true,
        )
        .unwrap();
    while !ready.exists() {
        remaining(io.deadline).unwrap();
        thread::sleep(Duration::from_millis(1));
    }
    let mut message = rpc_message("initialize", None);
    message.insert("id".into(), json!(42));
    let boundary = send(&mut io, message).unwrap();
    assert!(boundary > 0);
    assert_eq!(
        receive(&mut io, &mut 0, 42, boundary).unwrap(),
        RpcReply::Success(json!("after request"))
    );
    assert_eq!(io.finish().unwrap().exit_code, 0);
}

#[test]
fn rpc_overflow_is_terminal_before_the_adapter_drops_the_session() {
    let tmp = tempdir().unwrap();
    let marker = tmp.path().join("pid");
    let mut runner = SystemRunner::with_limits(Limits {
        stderr: 4,
        ..limits()
    });
    let script = r#"
        IFS= read -r request
        printf %s "$$" > "$1"
        printf 12345 >&2
        /bin/sleep 10
    "#;
    let mut session = runner
        .rpc(
            Path::new(SH),
            &["-c", script, "--", marker.to_str().unwrap()],
        )
        .unwrap();
    assert_eq!(
        session.request("initialize", None),
        Err(Reason::OutputLimit)
    );
    let pid: libc::pid_t = fs::read_to_string(marker).unwrap().parse().unwrap();
    assert_eq!(unsafe { libc::kill(pid, 0) }, -1);
    assert_eq!(io::Error::last_os_error().raw_os_error(), Some(libc::ESRCH));
    assert_eq!(session.finish(), Err(Reason::OutputLimit));
}
