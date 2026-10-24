//! Locates and installs `fake-codex` (`tools/fake-codex`), the scripted JSONL app-server that
//! stands in for Codex in unit tests. The script language is documented in that binary.
//!
//! `fake-codex` is a binary target of this package, so `cargo test -p peer-spec-core` builds it
//! into the directory above the test binary (`target/<profile>/`). A `--lib`-only test run does not
//! build binaries; build it first with `cargo build -p peer-spec-core --bin fake-codex`.
use serde_json::Value;
use std::path::{Path, PathBuf};
use std::process::Command;

/// The built `fake-codex` executable.
pub(crate) fn executable() -> PathBuf {
    built_program("fake-codex")
}

/// The workspace binary `name` built into the test's `target/<profile>/` folder: `fake-codex`
/// (built by `cargo test -p peer-spec-core`) or `peer-spec-probe` (`cargo build -p
/// peer-spec-probe`), for tests that run it for real.
pub(crate) fn built_program(name: &str) -> PathBuf {
    let test_binary = std::env::current_exe().unwrap();
    let profile = test_binary
        .parent()
        .and_then(Path::parent)
        .expect("test binary is inside target/<profile>/deps");
    let path = profile.join(format!("{name}{}", std::env::consts::EXE_SUFFIX));
    assert!(
        path.is_file(),
        "{} is missing: run `cargo test -p peer-spec-core` (all targets) or \
         `cargo build -p peer-spec-core --bin fake-codex` (or `-p peer-spec-probe`) first",
        path.display()
    );
    path
}

/// Installs a copy of the fake as `directory/name` (with the platform's executable suffix) that
/// runs `script`, and returns the executable's path. Each copy is an independent provider.
pub(crate) fn install(directory: &Path, name: &str, script: &Value) -> PathBuf {
    let path = directory.join(format!("{name}{}", std::env::consts::EXE_SUFFIX));
    std::fs::copy(executable(), &path).unwrap();
    write_script(&path, script);
    path
}

/// Installs a copy of `fake-claude` (`tools/fake-claude`) as `directory/claude` (with the
/// platform's executable suffix) that runs `script`, and returns the executable's path. Build it
/// first with `cargo build -p peer-spec-core --bin fake-claude` for a `--lib`-only test run.
pub(crate) fn install_claude(directory: &Path, script: &Value) -> PathBuf {
    let path = directory.join(format!("claude{}", std::env::consts::EXE_SUFFIX));
    std::fs::copy(built_program("fake-claude"), &path).unwrap();
    write_script(&path, script);
    path
}

/// Installs a copy of `fake-opencode` (`tools/fake-opencode`, the scripted OpenCode 2.x server)
/// as `directory/opencode` (with the platform's executable suffix) that runs `script`, and returns
/// the executable's path. Build it first with `cargo build -p peer-spec-core --bin fake-opencode`
/// for a `--lib`-only test run.
pub(crate) fn install_opencode(directory: &Path, script: &Value) -> PathBuf {
    let path = directory.join(format!("opencode{}", std::env::consts::EXE_SUFFIX));
    std::fs::copy(built_program("fake-opencode"), &path).unwrap();
    write_script(&path, script);
    path
}

/// Replaces the script of the installed fake at `path`.
pub(crate) fn write_script(path: &Path, script: &Value) {
    std::fs::write(
        script_path(path),
        serde_json::to_vec_pretty(script).unwrap(),
    )
    .unwrap();
}

/// Appends `marker` to the installed fake's bytes, as a replaced executable with new contents.
/// Trailing bytes after the image do not change how it runs.
pub(crate) fn change_bytes(path: &Path, marker: &str) {
    use std::io::Write;
    // A fresh file renamed over the original models executable replacement on every platform; an
    // executed Mach-O overwritten in place can also retain invalid code-signing state.
    let replacement = path.with_extension(format!("replacement-{}", uuid::Uuid::new_v4()));
    std::fs::copy(path, &replacement).unwrap();
    std::fs::OpenOptions::new()
        .append(true)
        .open(&replacement)
        .unwrap()
        .write_all(marker.as_bytes())
        .unwrap();
    std::fs::rename(replacement, path).unwrap();
}

/// A command that runs for about `seconds` seconds and then exits successfully.
pub(crate) fn sleep_command(seconds: u32) -> Command {
    let mut command = Command::new(executable());
    command.args(["sleep", &seconds.to_string()]);
    command
}

fn script_path(executable: &Path) -> PathBuf {
    let text = executable.to_string_lossy();
    let base = match std::env::consts::EXE_SUFFIX {
        "" => &text,
        suffix => text.strip_suffix(suffix).unwrap_or(&text),
    };
    PathBuf::from(format!("{base}.json"))
}
