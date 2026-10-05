//! Portable unit-test support shared across modules (SPEC-008 T1.18): the scripted fake provider,
//! an isolated Git environment and platform-absolute path fixtures. Test-only; it uses no OS
//! constructs, so the same tests run on Windows, Linux and macOS.
pub(crate) mod fake_provider;
pub(crate) mod git;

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
