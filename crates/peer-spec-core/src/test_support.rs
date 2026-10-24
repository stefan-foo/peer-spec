//! Portable unit-test support shared across modules (SPEC-008 T1.18): the scripted fake provider,
//! an isolated Git environment, platform-absolute path fixtures and test-only `Workbench` shortcuts.
//! It uses no OS constructs, so the same tests run on Windows, Linux and macOS.
pub(crate) mod fake_provider;
pub(crate) mod git;
mod workbench;

/// A temporary parent outside every enclosing Git worktree. Non-Git fixtures must not inherit
/// a developer's repository (including a repository rooted at their home directory).
pub(crate) fn non_repository_temp_dir() -> std::path::PathBuf {
    let temporary = std::env::temp_dir();
    let outside = |path: &std::path::Path| {
        !path
            .ancestors()
            .any(|ancestor| ancestor.join(".git").exists())
    };
    if outside(&temporary) {
        return temporary;
    }
    let temporary = crate::platform::fixtures::system_temp_dir();
    assert!(
        outside(&temporary),
        "{} is inside a Git worktree",
        temporary.display()
    );
    temporary
}

/// Polls observable state until it holds or the deadline expires; the interval is not a
/// readiness assumption and the caller must assert the result.
pub(crate) fn wait_until(
    timeout: std::time::Duration,
    mut condition: impl FnMut() -> bool,
) -> bool {
    let deadline = std::time::Instant::now() + timeout;
    loop {
        if condition() {
            return true;
        }
        if std::time::Instant::now() >= deadline {
            return false;
        }
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
}

/// Owns a disposable child test process, including assertion failures in its parent test.
pub(crate) struct TestChild(pub std::process::Child);
impl Drop for TestChild {
    fn drop(&mut self) {
        if self.0.try_wait().unwrap().is_none() {
            self.0.kill().unwrap();
        }
        self.0.wait().unwrap();
    }
}

/// The absolute path spelled `posix` on Unix (`/work/p`), and the same components under `C:\` on
/// Windows (`C:\work\p`), where a path starting with `/` is not absolute.
pub(crate) fn absolute(posix: &str) -> String {
    assert!(
        posix.starts_with('/'),
        "{posix} is not a POSIX-absolute fixture"
    );
    if std::path::Path::new(posix).is_absolute() {
        posix.to_owned()
    } else {
        format!("C:{}", posix.replace('/', "\\"))
    }
}
