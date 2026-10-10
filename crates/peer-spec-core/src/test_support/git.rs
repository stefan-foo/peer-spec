//! Git for test fixtures, isolated from the developer's configuration: no system or global
//! configuration, an empty home, no ambient `GIT_*` variable and a fixed identity. Product Git
//! calls go through `repository::policy` instead; this only builds fixture repositories.
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::OnceLock;

/// `git -C root` with the isolated environment and a fixture identity.
pub(crate) fn command(root: &Path) -> Command {
    let mut command = Command::new("git");
    for (name, _) in std::env::vars_os() {
        if name.to_string_lossy().starts_with("GIT_") {
            command.env_remove(name);
        }
    }
    let home = empty_home();
    command
        .env("HOME", home)
        .env("XDG_CONFIG_HOME", home)
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .env("GIT_CONFIG_GLOBAL", home.join("gitconfig"))
        .env("GIT_TERMINAL_PROMPT", "0")
        .args([
            "-c",
            "user.name=Peer Spec",
            "-c",
            "user.email=test@example.invalid",
            "-c",
            "commit.gpgsign=false",
            "-c",
            "init.defaultBranch=main",
            "-C",
        ])
        .arg(root);
    command
}

/// One empty folder per test process, used as `HOME`; Git only reads from it.
fn empty_home() -> &'static PathBuf {
    static HOME: OnceLock<PathBuf> = OnceLock::new();
    HOME.get_or_init(|| {
        let home = std::env::temp_dir().join(format!("peer-spec-git-home-{}", std::process::id()));
        std::fs::create_dir_all(&home).unwrap();
        home
    })
}

/// Runs [`command`] with `args` in `root`, asserts success and returns trimmed standard output.
pub(crate) fn run(root: &Path, args: &[&str]) -> String {
    let output = command(root).args(args).output().unwrap();
    assert!(
        output.status.success(),
        "git {args:?}: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    String::from_utf8(output.stdout).unwrap().trim_end().into()
}

/// A new repository at `root` on `main` whose first commit holds `files` (relative path, text);
/// returns that commit.
pub(crate) fn repository(root: &Path, files: &[(&str, &str)]) -> String {
    for (path, text) in files {
        let path = root.join(path);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, text).unwrap();
    }
    run(root, &["init", "--initial-branch=main"]);
    run(root, &["add", "."]);
    run(root, &["commit", "-m", "First"]);
    run(root, &["rev-parse", "HEAD"])
}
