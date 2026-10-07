//! Time limits, stopping and progress parsing of the Git runner (SPEC-008 T1.20, R-09, R-10).
//! A slow stand-in process replaces Git where only the runner's timing matters.
use super::policy::UserOperation;
use super::*;
use crate::test_support::fake_provider;

/// A command that runs for about `seconds` seconds, with its output piped as Git's is.
fn slow_command(seconds: u32) -> Command {
    let mut command = fake_provider::sleep_command(seconds);
    command
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    command
}

fn interrupted_detail(result: Result<(ExitStatus, Vec<u8>, Vec<u8>), WorkbenchError>) -> String {
    match result {
        Err(WorkbenchError::GitFailed {
            kind: GitFailureKind::Interrupted,
            detail,
        }) => detail,
        other => panic!("expected an interruption, got {other:?}"),
    }
}

/// Cancelling a Git runner must end its descendant too. The fake ignores EOF and its descendant
/// holds both output pipes, so a direct-child kill would leave execute blocked in its reader joins.
#[test]
fn cancelling_git_terminates_the_whole_process_tree() {
    let root = std::env::temp_dir().join(format!("peer-git-tree-{}", uuid::Uuid::new_v4()));
    std::fs::create_dir(&root).unwrap();
    let descendant = root.join("descendant");
    let ready = root.join("ready");
    let executable = fake_provider::install(
        &root,
        "git-stand-in",
        &serde_json::json!({
            "start": [
                {"hold_stdout": {"seconds": 60, "pid_file": descendant}},
                {"touch": ready},
                {"stall": true}
            ]
        }),
    );
    let cancellation = Cancellation::new();
    let cancel = cancellation.clone();
    let (returned, returns) = mpsc::channel();
    let runner = std::thread::spawn(move || {
        let mut command = Command::new(executable);
        command
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        let result = execute(
            &mut command,
            &cancel,
            GitAccess::UserCommand(UserOperation::Fetch),
            None,
            &mut |_| {},
        );
        returned.send(result).unwrap();
    });
    assert!(crate::test_support::wait_until(
        Duration::from_secs(5),
        || ready.exists()
            && std::fs::read_to_string(&descendant).is_ok_and(|pid| pid.parse::<u32>().is_ok())
    ));
    let pid: u32 = std::fs::read_to_string(&descendant)
        .unwrap()
        .parse()
        .unwrap();
    assert!(!platform::fixtures::process_is_gone(pid));
    let stopped = Instant::now();
    cancellation.cancel();
    let result = returns
        .recv_timeout(STOP_GRACE + Duration::from_secs(5))
        .expect("Git cancellation left an output pipe held by a descendant");
    let detail = interrupted_detail(result);
    assert!(detail.starts_with("Fetch was cancelled"), "{detail}");
    assert!(stopped.elapsed() < STOP_GRACE + Duration::from_secs(5));
    assert!(crate::test_support::wait_until(
        Duration::from_secs(5),
        || platform::fixtures::process_is_gone(pid)
    ));
    runner.join().unwrap();
    std::fs::remove_dir_all(root).unwrap();
}

/// R-10: with the short limit standing at 1 s, a fetch-like command that runs for 3 s
/// completes, while inspection and worktree deletion are stopped at the limit.
#[test]
fn user_commands_outlast_the_short_limit_that_stops_inspection() {
    SHORT_LIMIT_FOR_TESTS.with(|limit| limit.set(Some(Duration::from_secs(1))));
    let run = |access| {
        execute(
            &mut slow_command(3),
            &Cancellation::new(),
            access,
            None,
            &mut |_| {},
        )
    };
    for operation in [
        UserOperation::Fetch,
        UserOperation::Switch,
        UserOperation::WorktreeCreation,
    ] {
        let (status, _, _) = run(GitAccess::UserCommand(operation)).unwrap();
        assert!(status.success(), "{operation:?}");
    }
    let started = Instant::now();
    let detail = interrupted_detail(run(GitAccess::Inspection));
    assert!(started.elapsed() < Duration::from_secs(3));
    assert_eq!(detail, "Git inspection exceeded 1 seconds.");
    let detail = interrupted_detail(run(GitAccess::UserCommand(UserOperation::WorktreeDeletion)));
    assert!(
        detail.starts_with("Worktree deletion exceeded 1 seconds"),
        "{detail}"
    );
    SHORT_LIMIT_FOR_TESTS.with(|limit| limit.set(None));
}

fn git(root: &Path, args: &[&str]) {
    let output = crate::test_support::git::command(root)
        .args(args)
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "{args:?}: {}",
        String::from_utf8_lossy(&output.stderr)
    );
}

/// R-10, D26: cancelling a user command run in a linked worktree reports the index lock of that
/// worktree and the ref locks of the shared repository, found through the worktree's `.git` file
/// and `commondir`, and deletes none of them.
#[test]
fn a_cancelled_user_command_reports_the_locks_of_its_repository() {
    let base = std::env::temp_dir().join(format!("peer-git-locks-{}", uuid::Uuid::new_v4()));
    std::fs::create_dir_all(&base).unwrap();
    let base = platform::canonicalize(&base).unwrap();
    let main = base.join("main");
    std::fs::create_dir_all(&main).unwrap();
    git(&main, &["init", "--initial-branch=main"]);
    git(&main, &["commit", "--allow-empty", "-m", "Initial"]);
    let linked = base.join("linked");
    git(
        &main,
        &["worktree", "add", "-b", "linked", linked.to_str().unwrap()],
    );
    let common = main.join(".git");
    let locks = [
        common.join("worktrees").join("linked").join("index.lock"),
        common.join("refs").join("heads").join("main.lock"),
        common.join("packed-refs.lock"),
    ];
    for lock in &locks {
        std::fs::write(lock, "").unwrap();
    }
    let cancellation = Cancellation::new();
    let cancel = {
        let cancellation = cancellation.clone();
        std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(300));
            cancellation.cancel();
        })
    };
    let started = Instant::now();
    let detail = interrupted_detail(execute(
        &mut slow_command(30),
        &cancellation,
        GitAccess::UserCommand(UserOperation::Switch),
        Some(&linked),
        &mut |_| {},
    ));
    cancel.join().unwrap();
    assert!(started.elapsed() < STOP_GRACE + Duration::from_secs(5));
    assert!(
        detail.starts_with("Branch switch was cancelled"),
        "{detail}"
    );
    for lock in &locks {
        let reported = platform::canonicalize(lock).unwrap();
        assert!(
            detail.contains(&lock.display().to_string())
                || detail.contains(&reported.display().to_string()),
            "{} missing from: {detail}",
            lock.display()
        );
        assert!(lock.exists(), "lock files are never deleted");
    }
    let _ = std::fs::remove_dir_all(&base);
}

/// Git's progress lines, local and relayed from the remote, become samples; diagnostics that
/// share the `<word>: ` shape do not.
#[test]
fn progress_lines_are_parsed_and_diagnostics_are_not() {
    let sample = |phase: &str, completed, total| OperationProgress {
        phase: phase.into(),
        completed,
        total,
    };
    assert_eq!(
        parse_progress("Receiving objects:  45% (450/1000), 1.20 MiB | 600.00 KiB/s"),
        Some(sample("Receiving objects", 450, Some(1000)))
    );
    assert_eq!(
        parse_progress("remote: Counting objects: 100% (10/10), done."),
        Some(sample("Counting objects", 10, Some(10)))
    );
    assert_eq!(
        parse_progress("remote: Enumerating objects: 1234, done."),
        Some(sample("Enumerating objects", 1234, None))
    );
    assert_eq!(
        parse_progress("Updating files: 3"),
        Some(sample("Updating files", 3, None))
    );
    for diagnostic in [
        "fatal: unable to access 'http://127.0.0.1:1/r.git/': Failed to connect",
        "error: cannot lock ref 'refs/remotes/origin/main': Unable to create lock",
        "remote: Total 3 (delta 0), reused 0 (delta 0), pack-reused 0",
        "hint: 2 branches",
        " * [new branch]      main       -> origin/main",
        "From C:/repository",
    ] {
        assert_eq!(parse_progress(diagnostic), None, "{diagnostic}");
    }
}
