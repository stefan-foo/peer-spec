//! OS-specific fixtures for unit tests: access modes, executables, signal masks and process
//! checks.
use crate::platform::AccessMode;
use std::io;
use std::os::unix::fs::PermissionsExt;
use std::path::Path;

/// System temporary storage when the caller's configured temporary folder is in a Git root.
pub(crate) fn system_temp_dir() -> std::path::PathBuf {
    std::path::PathBuf::from("/tmp")
}

/// Checks that an app-owned lease descriptor closes on exec.
pub(crate) fn assert_not_inheritable(file: &std::fs::File) {
    use std::os::fd::AsRawFd;
    // SAFETY: `file` owns the live descriptor; F_GETFD only reads its descriptor flags.
    let flags = unsafe { libc::fcntl(file.as_raw_fd(), libc::F_GETFD) };
    assert_ne!(flags, -1);
    assert_ne!(flags & libc::FD_CLOEXEC, 0);
}

/// The access mode (`0o777` mask of the permission bits) of `path`, following links.
pub(crate) fn access_mode(path: &Path) -> AccessMode {
    AccessMode(std::fs::metadata(path).unwrap().permissions().mode() & 0o777)
}

/// Opens `path` for reading as an editor would. Unix has no sharing modes, so the handle never
/// blocks a rename.
pub(crate) fn hold_without_delete_sharing(path: &Path) -> std::fs::File {
    std::fs::File::open(path).unwrap()
}

/// Opens `path` for reading as an editor would.
pub(crate) fn hold_with_delete_sharing(path: &Path) -> std::fs::File {
    std::fs::File::open(path).unwrap()
}

/// Marks a fixture file executable by its owner only (`0o700`).
pub(crate) fn make_executable(path: &Path) {
    std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o700)).unwrap();
}

/// Blocks SIGCHLD and SIGUSR1 on the calling thread, like a Dispatch worker.
pub(crate) fn block_child_exit_and_user_signals() {
    // SAFETY: these initialized signal sets affect only the calling thread.
    unsafe {
        let mut mask = std::mem::zeroed();
        assert_eq!(libc::sigemptyset(&mut mask), 0);
        assert_eq!(libc::sigaddset(&mut mask, libc::SIGCHLD), 0);
        assert_eq!(libc::sigaddset(&mut mask, libc::SIGUSR1), 0);
        assert_eq!(
            libc::pthread_sigmask(libc::SIG_BLOCK, &mask, std::ptr::null_mut()),
            0
        );
    }
}

/// Whether SIGCHLD and SIGUSR1 are blocked on the calling thread.
pub(crate) fn child_exit_and_user_signals_blocked() -> (bool, bool) {
    // SAFETY: querying the calling thread's mask writes to a valid signal set.
    unsafe {
        let mut mask = std::mem::zeroed();
        assert_eq!(
            libc::pthread_sigmask(libc::SIG_BLOCK, std::ptr::null(), &mut mask),
            0
        );
        (
            libc::sigismember(&mask, libc::SIGCHLD) == 1,
            libc::sigismember(&mask, libc::SIGUSR1) == 1,
        )
    }
}

/// Whether no process with `pid` exists (signal 0 fails with ESRCH).
pub(crate) fn process_is_gone(pid: u32) -> bool {
    // SAFETY: signal 0 queries existence without sending a signal.
    let status = unsafe { libc::kill(pid as i32, 0) };
    status == -1 && io::Error::last_os_error().raw_os_error() == Some(libc::ESRCH)
}

/// Whether `pid` is no longer an unreaped child of this process (waitpid fails with ECHILD).
pub(crate) fn child_is_reaped(pid: u32) -> bool {
    // SAFETY: WNOHANG checks whether this specific child was reaped, without blocking.
    let status = unsafe { libc::waitpid(pid as i32, std::ptr::null_mut(), libc::WNOHANG) };
    status == -1 && io::Error::last_os_error().raw_os_error() == Some(libc::ECHILD)
}

/// Kills and reaps the process group of `pid` if `pid` is still an unreaped child.
pub(crate) fn reap_child_group(pid: u32) {
    let pid = pid as i32;
    // SAFETY: waitpid verifies this is still our unreaped child before signalling its group.
    unsafe {
        if libc::waitpid(pid, std::ptr::null_mut(), libc::WNOHANG) == 0 {
            libc::kill(-pid, libc::SIGKILL);
            libc::waitpid(pid, std::ptr::null_mut(), 0);
        }
    }
}

/// Another spelling of the existing absolute `path` that names the same folder. A canonical Unix
/// path has one spelling, so it is the path itself.
pub(crate) fn alternate_spelling(path: &Path) -> std::path::PathBuf {
    path.to_path_buf()
}

/// A file that cannot be opened while this value lives: its mode is `0o000` (the tests do not run
/// as root). Dropping restores the mode so the fixture can be removed.
pub(crate) struct UnreadableEntry(std::path::PathBuf);

impl Drop for UnreadableEntry {
    fn drop(&mut self) {
        std::fs::set_permissions(&self.0, std::fs::Permissions::from_mode(0o600)).unwrap();
    }
}

/// Makes the existing file `path` unreadable until the returned value is dropped.
pub(crate) fn make_unreadable(path: &Path) -> UnreadableEntry {
    std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o000)).unwrap();
    UnreadableEntry(path.to_path_buf())
}

/// Creates a file named `a\b.md` (a backslash is a legal name character here) in `dir` and
/// returns its name.
pub(crate) fn create_file_with_backslash(dir: &Path, contents: &str) -> String {
    let name = "a\\b.md".to_owned();
    std::fs::write(dir.join(&name), contents).unwrap();
    name
}

/// Creates a file named `caf<0xE9>.md` (Latin-1, not UTF-8) in `dir`. Returns `false` when the
/// filesystem refuses the name, as APFS does.
pub(crate) fn create_non_unicode_file(dir: &Path, contents: &str) -> bool {
    use std::os::unix::ffi::OsStrExt;
    let name = std::ffi::OsStr::from_bytes(b"caf\xe9.md");
    std::fs::write(dir.join(name), contents).is_ok()
}

/// Unix test directories use their filesystem's case policy; a case-insensitive volume cannot
/// host the collision fixture and reports that explicitly.
pub(crate) fn make_case_sensitive(dir: &Path) -> std::io::Result<()> {
    let directory = crate::platform::open_directory(dir)?;
    if crate::platform::name_case(&directory)? == crate::platform::NameCase::Sensitive {
        Ok(())
    } else {
        Err(std::io::Error::new(
            std::io::ErrorKind::Unsupported,
            "the test volume is case-insensitive",
        ))
    }
}

/// A dataless (online-only) file needs a file provider; the platform modules report every Unix
/// entry as local until the macOS `SF_DATALESS` check exists (SPEC-008 T1.12). Returns `false`
/// and changes nothing.
pub(crate) fn make_online_only(_path: &Path) -> bool {
    false
}

/// Creates a FIFO at the free path `path`, whose reads block until a writer
/// opens it. Returns whether one was created; Unix always creates it.
pub(crate) fn create_fifo(path: &Path) -> bool {
    use std::os::unix::ffi::OsStrExt;
    let name = std::ffi::CString::new(path.as_os_str().as_bytes()).unwrap();
    // SAFETY: `name` is a valid NUL-terminated path that outlives the call.
    unsafe { libc::mkfifo(name.as_ptr(), 0o600) == 0 }
}
