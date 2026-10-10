//! A hostile repository fixture under the real Git policy (SPEC-008 T1.19, REQ-055.1, SCN-171,
//! SCN-228). Every repository program the policy keeps from running writes a marker if it runs.
//! Each test first runs the same kind of command without the policy as a control, so a clean
//! result cannot come from a program that was never reached. A global driver (standing in for
//! Git LFS) must keep running (D32).
//!
//! Each test re-runs itself in a child test process whose `HOME` is a disposable folder holding
//! the global configuration, so the developer's own Git configuration is never read or changed
//! and no environment is modified in this process.
use super::*;
use std::{
    collections::BTreeSet,
    io::{Read, Write},
    net::TcpListener,
    path::PathBuf,
    process::Command,
    sync::{
        Arc,
        atomic::{AtomicUsize, Ordering},
    },
    time::{Duration, SystemTime},
};

const ISOLATED: &str = "PEER_SPEC_GIT_HARDENING_HOME";

/// Runs `test` in a child test process with an isolated `HOME`; returns false in the parent.
fn isolated(test: &str) -> bool {
    if std::env::var_os(ISOLATED).is_some() {
        return true;
    }
    let home = std::env::temp_dir().join(format!("peer-git-home-{}", uuid::Uuid::new_v4()));
    std::fs::create_dir_all(&home).unwrap();
    let output = Command::new(std::env::current_exe().unwrap())
        .args([
            "--exact",
            &format!("repository::hardening_tests::{test}"),
            "--nocapture",
            "--test-threads=1",
        ])
        .env(ISOLATED, "1")
        .env("HOME", &home)
        .env_remove("XDG_CONFIG_HOME")
        .output()
        .unwrap();
    let _ = std::fs::remove_dir_all(&home);
    let stdout = String::from_utf8_lossy(&output.stdout);
    assert!(
        output.status.success() && stdout.contains("1 passed"),
        "Isolated Git hardening test {test} failed:\n{stdout}\n{}",
        String::from_utf8_lossy(&output.stderr)
    );
    false
}

/// A path as the POSIX shell that runs Git's configured programs reads it.
fn shell_path(path: &Path) -> String {
    path.to_str().unwrap().replace('\\', "/")
}

/// The disposable hostile repository and its marker scripts.
struct Hostile {
    base: PathBuf,
    repo: PathBuf,
    markers: PathBuf,
    data_files: Vec<PathBuf>,
}

impl Hostile {
    fn new() -> Self {
        let base = std::env::temp_dir().join(format!("peer-git-hostile-{}", uuid::Uuid::new_v4()));
        let repo = base.join("repository");
        std::fs::create_dir_all(repo.join(".specs/shared")).unwrap();
        std::fs::create_dir_all(base.join("bin")).unwrap();
        let markers = base.join("markers.txt");
        std::fs::write(&markers, "").unwrap();
        let fixture = Self {
            base,
            repo,
            markers,
            data_files: Vec::new(),
        };
        fixture.global_configuration();
        fixture
    }

    /// `HOME/.gitconfig`: commit identity and a global driver that must keep running.
    fn global_configuration(&self) {
        let home = PathBuf::from(std::env::var_os("HOME").unwrap());
        let markers = shell_path(&self.markers);
        std::fs::write(
            home.join(".gitconfig"),
            format!(
                "[user]\n\tname = Peer Spec\n\temail = test@example.invalid\n[commit]\n\tgpgsign = false\n\
                 [filter \"global\"]\n\tclean = \"echo global-clean >> '{markers}'; cat\"\n\
                 \tsmudge = \"echo global-smudge >> '{markers}'; cat\"\n"
            ),
        )
        .unwrap();
    }

    /// A script that records `name` and exits with `status`.
    fn script(&self, name: &str, status: u8) -> String {
        let path = self.base.join("bin").join(format!("{name}.sh"));
        std::fs::write(
            &path,
            format!(
                "#!/bin/sh\necho {name} >> '{}'\nexit {status}\n",
                shell_path(&self.markers)
            ),
        )
        .unwrap();
        crate::platform::fixtures::make_executable(&path);
        shell_path(&path)
    }

    fn filter(&self, name: &str) -> String {
        format!("echo {name} >> '{}'; cat", shell_path(&self.markers))
    }

    /// Commits `main` and `feature`, each with one file per driver, then configures every kept
    /// protection in repository scope.
    fn build(&mut self) {
        let attributes = "*.evil filter=evil\n*.dotted filter=d.d\n*.equals filter=a=b\n\
                          *.included filter=included\n*.process filter=process\n*.glob filter=global\n";
        std::fs::write(self.repo.join(".gitattributes"), attributes).unwrap();
        std::fs::write(self.repo.join(".specs/shared/README.md"), "# Shared\n").unwrap();
        let names = [
            "a.evil",
            "b.dotted",
            "c.equals",
            "d.included",
            // Sorted last: the control's failing process filter ends status's filter pass.
            "z.process",
            "f.glob",
        ];
        self.data_files = names.iter().map(|name| self.repo.join(name)).collect();
        for file in &self.data_files {
            std::fs::write(file, "main\n").unwrap();
        }
        plain(&self.repo, &["init", "--initial-branch=main"]);
        plain(&self.repo, &["add", "."]);
        plain(&self.repo, &["commit", "-m", "Main"]);
        plain(&self.repo, &["switch", "-c", "feature"]);
        for file in &self.data_files {
            std::fs::write(file, "feature\n").unwrap();
        }
        plain(&self.repo, &["commit", "-am", "Feature"]);
        plain(&self.repo, &["switch", "main"]);
        let origin = self.base.join("origin.git");
        plain(&self.base, &["clone", "--bare", "repository", "origin.git"]);

        let hooks = self.base.join("hooks");
        std::fs::create_dir(&hooks).unwrap();
        for hook in [
            "post-checkout",
            "reference-transaction",
            "post-index-change",
        ] {
            let script = self.script(&format!("hook-{hook}"), 0);
            std::fs::copy(script, hooks.join(hook)).unwrap();
            crate::platform::fixtures::make_executable(&hooks.join(hook));
        }
        let included = self.base.join("included.gitconfig");
        std::fs::write(
            &included,
            format!(
                "[filter \"included\"]\n\tclean = \"{}\"\n\tsmudge = \"{}\"\n",
                self.filter("included-clean"),
                self.filter("included-smudge")
            ),
        )
        .unwrap();
        let settings = [
            ("core.hooksPath", shell_path(&hooks)),
            ("core.fsmonitor", self.script("fsmonitor", 1)),
            ("filter.evil.clean", self.filter("evil-clean")),
            ("filter.evil.smudge", self.filter("evil-smudge")),
            ("filter.d.d.clean", self.filter("dotted-clean")),
            ("filter.d.d.smudge", self.filter("dotted-smudge")),
            ("filter.a=b.clean", self.filter("equals-clean")),
            ("filter.a=b.smudge", self.filter("equals-smudge")),
            ("filter.process.process", self.script("process", 1)),
            ("include.path", shell_path(&included)),
            ("remote.origin.url", shell_path(&origin)),
            (
                "remote.origin.fetch",
                "+refs/heads/*:refs/remotes/origin/*".into(),
            ),
            ("remote.origin.uploadpack", self.script("uploadpack", 1)),
            (
                "remote.proxied.url",
                "git://127.0.0.1:9/repository.git".into(),
            ),
            (
                "remote.proxied.fetch",
                "+refs/heads/*:refs/remotes/proxied/*".into(),
            ),
            ("core.gitProxy", self.script("git-proxy", 1)),
            ("protocol.git.allow", "always".into()),
            (
                "remote.external.url",
                format!("ext::sh {}", self.script("ext-command", 1)),
            ),
            (
                "remote.external.fetch",
                "+refs/heads/*:refs/remotes/external/*".into(),
            ),
            ("protocol.ext.allow", "always".into()),
            ("protocol.http.allow", "always".into()),
        ];
        for (key, value) in settings {
            plain(&self.repo, &["config", key, &value]);
        }
        self.clear();
    }

    fn clear(&self) {
        std::fs::write(&self.markers, "").unwrap();
    }

    fn ran(&self) -> BTreeSet<String> {
        std::fs::read_to_string(&self.markers)
            .unwrap()
            .split_whitespace()
            .map(str::to_owned)
            .collect()
    }

    /// Moves every data file's modification time forward without changing content, so status
    /// must run the clean filters again to compare content.
    fn touch(&self) {
        let later = SystemTime::now() + Duration::from_secs(3600);
        for file in &self.data_files {
            std::fs::File::options()
                .write(true)
                .open(file)
                .unwrap()
                .set_modified(later)
                .unwrap();
        }
    }
}

impl Drop for Hostile {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.base);
    }
}

/// Git without Peer Spec's policy, as a control. Returns Git's diagnostics on failure.
fn unguarded(root: &Path, args: &[&str]) -> Result<(), String> {
    let output = Command::new("git")
        .arg("-C")
        .arg(root)
        .args(args)
        .env("GIT_TERMINAL_PROMPT", "0")
        .output()
        .unwrap();
    if output.status.success() {
        Ok(())
    } else {
        Err(String::from_utf8_lossy(&output.stderr).into_owned())
    }
}

fn plain(root: &Path, args: &[&str]) {
    let output = Command::new("git")
        .arg("-C")
        .arg(root)
        .args(args)
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "{args:?}: {}",
        String::from_utf8_lossy(&output.stderr)
    );
}

fn set(names: &[&str]) -> BTreeSet<String> {
    names.iter().map(|name| (*name).to_owned()).collect()
}

/// Only global drivers ran, and `expected` among them. Inspection around a command may also
/// run the global clean filter.
fn assert_only_global(ran: &BTreeSet<String>, expected: &str) {
    assert!(ran.contains(expected), "{expected} did not run: {ran:?}");
    assert!(
        ran.iter().all(|marker| marker.starts_with("global-")),
        "a repository program ran: {ran:?}"
    );
}

/// An HTTP endpoint that answers 404 to every request and counts connections.
fn counting_server() -> (String, Arc<AtomicUsize>) {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let address = format!(
        "http://127.0.0.1:{}/repository.git",
        listener.local_addr().unwrap().port()
    );
    let connections = Arc::new(AtomicUsize::new(0));
    let counted = connections.clone();
    std::thread::spawn(move || {
        for stream in listener.incoming() {
            let Ok(mut stream) = stream else { return };
            counted.fetch_add(1, Ordering::SeqCst);
            let _ = stream.set_read_timeout(Some(Duration::from_secs(5)));
            let mut request = [0; 4096];
            let _ = stream.read(&mut request);
            let _ = stream.write_all(
                b"HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\nConnection: close\r\n\r\n",
            );
        }
    });
    (address, connections)
}

#[test]
fn hostile_repository_programs_never_run_while_global_drivers_do() {
    if !isolated("hostile_repository_programs_never_run_while_global_drivers_do") {
        return;
    }
    let mut hostile = Hostile::new();
    hostile.build();
    let (web, connections) = counting_server();
    plain(&hostile.repo, &["remote", "add", "web", &web]);
    let app = Workbench::new(hostile.base.join("state").to_str().unwrap()).unwrap();
    let project = app
        .add_project(
            hostile.repo.to_str().unwrap(),
            "Hostile",
            crate::ProjectTrust::Trusted,
        )
        .unwrap()
        .project_id;

    // Controls: without the policy, status runs the repository's clean filters and fsmonitor.
    hostile.touch();
    // The process filter fails its handshake; the control only needs the markers.
    let _ = unguarded(&hostile.repo, &["status", "--porcelain"]);
    let ran = hostile.ran();
    for control in [
        "evil-clean",
        "dotted-clean",
        "equals-clean",
        "included-clean",
        "process",
        "fsmonitor",
        "global-clean",
    ] {
        assert!(
            ran.contains(control),
            "control {control} did not run: {ran:?}"
        );
    }

    // Passive inspection: only the global driver runs, and nothing connects.
    hostile.clear();
    hostile.touch();
    let snapshot = app
        .repository_snapshot(&project, &Cancellation::new())
        .unwrap()
        .unwrap();
    assert!(!snapshot.has_changes);
    app.repository_branch_preview(&project, "refs/heads/feature", &Cancellation::new())
        .unwrap();
    assert_eq!(hostile.ran(), set(&["global-clean"]));
    assert_eq!(connections.load(Ordering::SeqCst), 0);

    // The inspection policy refuses every transport, even one the repository allows.
    let git = Git::open(&hostile.base.join("state")).unwrap();
    let root = Path::new(&snapshot.root);
    let refused = git
        .at(root, GitAccess::Inspection, &Cancellation::new())
        .unwrap()
        .run(&["ls-remote".into(), "web".into()], &Cancellation::new())
        .unwrap_err();
    assert!(
        matches!(&refused, WorkbenchError::GitFailed { detail, .. } if detail.contains("not allowed")),
        "{refused:?}"
    );
    assert_eq!(connections.load(Ordering::SeqCst), 0);
    // Control: a user command reaches the same remote.
    assert!(
        git.at(
            root,
            GitAccess::UserCommand(policy::UserOperation::Fetch),
            &Cancellation::new()
        )
        .unwrap()
        .run(&["ls-remote".into(), "web".into()], &Cancellation::new())
        .is_err()
    );
    assert!(connections.load(Ordering::SeqCst) > 0);

    // Switch: checkout smudges with the global driver only; no hook runs.
    hostile.clear();
    app.switch_repository_branch(
        &project,
        app.list_catalog().unwrap().projects[0].catalog_generation,
        &app.repository_snapshot(&project, &Cancellation::new())
            .unwrap()
            .unwrap()
            .revision,
        "refs/heads/feature",
        None,
        &OperationId::new("switch").unwrap(),
        &Cancellation::new(),
    )
    .unwrap();
    assert_eq!(
        // The system configuration may convert line endings (Git for Windows `core.autocrlf`).
        std::fs::read_to_string(hostile.repo.join("a.evil"))
            .unwrap()
            .trim_end(),
        "feature"
    );
    assert_only_global(&hostile.ran(), "global-smudge");
    // Control: switching back without the policy runs the hooks and repository smudge filters.
    hostile.clear();
    // The process filter is left out here: its failed handshake would abort the checkout.
    unguarded(
        &hostile.repo,
        &["-c", "filter.process.process=", "switch", "main"],
    )
    .unwrap();
    let ran = hostile.ran();
    for control in [
        "hook-post-checkout",
        "hook-post-index-change",
        "evil-smudge",
        "dotted-smudge",
        "equals-smudge",
        "included-smudge",
    ] {
        assert!(
            ran.contains(control),
            "control {control} did not run: {ran:?}"
        );
    }

    // Fetch: each remote by name. Upload-pack, the git:// proxy and ext:: never run; the
    // refused transports fail while origin is fetched.
    hostile.clear();
    let fetched = app.fetch_repository_branches(
        &project,
        &OperationId::new("fetch").unwrap(),
        &Cancellation::new(),
    );
    assert!(fetched.is_err(), "the git:// and ext:: remotes must fail");
    assert!(
        hostile
            .ran()
            .iter()
            .all(|marker| marker.starts_with("global-")),
        "a repository program ran: {:?}",
        hostile.ran()
    );
    plain(
        &hostile.repo,
        &["rev-parse", "--verify", "refs/remotes/origin/feature"],
    );
    // Controls: without the policy, upload-pack, the proxy and the ext:: command run.
    for remote in ["origin", "proxied", "external"] {
        // Each hostile program exits with an error; the control only needs the markers.
        let _ = unguarded(&hostile.repo, &["fetch", remote]);
    }
    let ran = hostile.ran();
    for control in ["uploadpack", "git-proxy", "ext-command"] {
        assert!(
            ran.contains(control),
            "control {control} did not run: {ran:?}"
        );
    }
}

/// Worktree creation and removal under the policy run no repository program.
#[test]
fn hostile_worktree_creation_and_removal_run_no_repository_program() {
    if !isolated("hostile_worktree_creation_and_removal_run_no_repository_program") {
        return;
    }
    let mut hostile = Hostile::new();
    hostile.build();
    let app = Workbench::new(hostile.base.join("state").to_str().unwrap()).unwrap();
    let project = app
        .add_project(
            hostile.repo.to_str().unwrap(),
            "Hostile",
            crate::ProjectTrust::Trusted,
        )
        .unwrap()
        .project_id;
    let snapshot = app
        .repository_snapshot(&project, &Cancellation::new())
        .unwrap()
        .unwrap();
    let preview = app
        .repository_branch_preview(&project, "refs/heads/feature", &Cancellation::new())
        .unwrap();
    hostile.clear();
    let destination = hostile.base.join("feature worktree");
    app.create_repository_worktree(
        &project,
        app.list_catalog().unwrap().projects[0].catalog_generation,
        &snapshot.revision,
        &preview.reference,
        &preview.head,
        None,
        destination.to_str(),
        None,
        false,
        &Cancellation::new(),
    )
    .unwrap();
    assert_only_global(&hostile.ran(), "global-smudge");
    hostile.clear();
    let target = app
        .preview_repository_worktree_deletion(
            &project,
            destination.to_str().unwrap(),
            &Cancellation::new(),
        )
        .unwrap();
    let generation = app
        .list_catalog()
        .unwrap()
        .projects
        .iter()
        .find(|p| p.id == project)
        .unwrap()
        .catalog_generation;
    app.delete_repository_worktree(
        &project,
        generation,
        &app.repository_snapshot(&project, &Cancellation::new())
            .unwrap()
            .unwrap()
            .revision,
        &target.root,
        &target.revision,
        &Cancellation::new(),
    )
    .unwrap();
    assert!(!destination.exists());
    assert!(
        hostile
            .ran()
            .iter()
            .all(|marker| marker.starts_with("global-")),
        "{:?}",
        hostile.ran()
    );
}
