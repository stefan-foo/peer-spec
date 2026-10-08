//! Opening and revealing paths in programs that must outlive the application.
//!
//! On Windows the application runs in the core's kill-on-close application job
//! (`peer_spec_core::contain_application_processes`), and `ShellExecuteEx` starts a file's default
//! application (a classic desktop editor, for example) as a direct child of the calling process,
//! inside that job: quitting Peer Spec would end the editor with any unsaved work. So on Windows
//! the host runs the shell call in a short-lived copy of its own executable started outside the
//! job (`--shell-open <path>` or `--shell-reveal <path>`), which waits for nothing but the shell
//! call and reports a failure on standard error. Elsewhere the call runs in process: macOS opens
//! through Launch Services, so the opened application is never a child.
//!
//! Dependency direction: used by the host's commands and its entry point; uses the opener
//! plugin's Rust functions and the core's application job.

use std::ffi::OsString;
use std::fmt;
use std::path::PathBuf;

const OPEN_OPTION: &str = "--shell-open";
const REVEAL_OPTION: &str = "--shell-reveal";

/// One shell action on a path the core already checked.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum ShellAction {
    /// Open with the system default application.
    Open(PathBuf),
    /// Select in the platform file manager without opening.
    Reveal(PathBuf),
}

/// A shell action that did not happen, with the shell's or the launch's own message.
#[derive(Debug)]
pub(crate) struct ShellFailure(String);

impl fmt::Display for ShellFailure {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(&self.0)
    }
}

impl ShellAction {
    /// Performs the action so that a started program outlives the application. Blocks until
    /// the shell call returns; callers run it off the async runtime's threads.
    pub(crate) fn perform(&self) -> Result<(), ShellFailure> {
        #[cfg(target_os = "windows")]
        {
            self.perform_outside_application_job()
        }
        #[cfg(not(target_os = "windows"))]
        {
            self.perform_here()
        }
    }

    /// The shell call itself, in this process.
    fn perform_here(&self) -> Result<(), ShellFailure> {
        match self {
            Self::Open(path) => tauri_plugin_opener::open_path(path, None::<&str>),
            Self::Reveal(path) => tauri_plugin_opener::reveal_item_in_dir(path),
        }
        .map_err(|error| ShellFailure(error.to_string()))
    }

    /// Runs [`Self::perform_here`] in a copy of this executable started outside the application
    /// job, and waits for it. The shell does not hand its started program the copy's pipes, so the
    /// wait ends with the shell call.
    #[cfg(target_os = "windows")]
    fn perform_outside_application_job(&self) -> Result<(), ShellFailure> {
        let executable = std::env::current_exe()
            .map_err(|error| ShellFailure(format!("Peer Spec's executable is unknown: {error}")))?;
        let (option, path) = match self {
            Self::Open(path) => (OPEN_OPTION, path),
            Self::Reveal(path) => (REVEAL_OPTION, path),
        };
        let mut command = std::process::Command::new(executable);
        command
            .arg(option)
            .arg(path)
            .stdin(std::process::Stdio::null())
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::piped());
        let output = peer_spec_core::launch_outside_application_job(&mut command)
            .output()
            .map_err(|error| ShellFailure(format!("the shell could not be started: {error}")))?;
        if output.status.success() {
            return Ok(());
        }
        let message = String::from_utf8_lossy(&output.stderr).trim().to_owned();
        Err(ShellFailure(if message.is_empty() {
            format!("the shell call ended with {}", output.status)
        } else {
            message
        }))
    }
}

/// The shell action this process was started to perform outside the application job, if its
/// arguments (after the program name) are exactly one shell option and a path. The entry point
/// checks this before anything else, so such a process never opens a workbench or a window.
pub(crate) fn requested_action(arguments: &[OsString]) -> Option<ShellAction> {
    match arguments {
        [option, path] if option == OPEN_OPTION => Some(ShellAction::Open(PathBuf::from(path))),
        [option, path] if option == REVEAL_OPTION => Some(ShellAction::Reveal(PathBuf::from(path))),
        _ => None,
    }
}

/// Performs `action` in this process and returns the process exit code: 0 when the shell call
/// succeeded, otherwise 1 after writing the failure to standard error for the waiting
/// application.
pub(crate) fn serve(action: &ShellAction) -> i32 {
    match action.perform_here() {
        Ok(()) => 0,
        Err(failure) => {
            eprintln!("{failure}");
            1
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Only an exact shell option and one path select the shell action; the application's own
    /// arguments, and a shell option with extra arguments, start the application as before.
    #[test]
    fn only_a_shell_option_with_one_path_requests_a_shell_action() {
        let arguments = |values: &[&str]| values.iter().map(OsString::from).collect::<Vec<_>>();
        assert_eq!(
            requested_action(&arguments(&["--shell-open", r"C:\a b\c.md"])),
            Some(ShellAction::Open(PathBuf::from(r"C:\a b\c.md")))
        );
        assert_eq!(
            requested_action(&arguments(&["--shell-reveal", r"C:\d"])),
            Some(ShellAction::Reveal(PathBuf::from(r"C:\d")))
        );
        assert_eq!(requested_action(&arguments(&[])), None);
        assert_eq!(
            requested_action(&arguments(&["--data-directory", r"C:\data"])),
            None
        );
        assert_eq!(
            requested_action(&arguments(&["--shell-open", "a", "--data-directory", "b"])),
            None
        );
    }
}
