//! Opening and revealing paths in programs that must outlive the application.
//!
//! On Windows the application runs in the core's kill-on-close application job
//! (`peer_spec_core::contain_application_processes`), and `ShellExecuteEx` starts a file's default
//! application (a classic desktop editor, for example) as a direct child of the calling process,
//! inside that job: quitting Peer Spec would end the editor with any unsaved work. So on Windows
//! the host runs the shell call in a short-lived copy of its own executable started outside the
//! job (`--shell-open <path>`, `--shell-open-url <url>`, `--shell-open-in-browser <path>` or
//! `--shell-reveal <path>`), which waits for nothing but the shell call and reports a failure on
//! standard error. macOS uses Launch Services for generic apps;
//! IntelliJ uses its bundle launcher with detached streams and a separate process group, so
//! opening does not wait for the editor to exit or end it when Peer Spec exits.
//!
//! Dependency direction: used by the host's commands and its entry point; uses the opener
//! plugin's Rust functions and the core's application job.

use std::ffi::OsString;
use std::fmt;
use std::path::{Path, PathBuf};

use peer_spec_core::web_browser::WebBrowserLaunch;

const OPEN_OPTION: &str = "--shell-open";
const OPEN_URL_OPTION: &str = "--shell-open-url";
const OPEN_IN_BROWSER_OPTION: &str = "--shell-open-in-browser";
const REVEAL_OPTION: &str = "--shell-reveal";

/// One shell action on a path or link the core already checked.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum ShellAction {
    /// Open with the system default application.
    Open(PathBuf),
    /// Open a web or mail link, which the core's `checked_external_url` accepted, with the
    /// system's default browser or mail application.
    OpenUrl(String),
    /// Open a saved design, which the core's `resolve_design_file` checked, in the default web
    /// browser (the program set for `https` links), or with the `.html` association when no
    /// browser is set (SPEC-024 D27). The browser is resolved where the action is performed,
    /// never taken from the caller.
    OpenInBrowser { file: PathBuf },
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

    /// What to tell the person when the action `failure` did not happen.
    pub(crate) fn failure_message(&self, failure: &ShellFailure) -> String {
        match self {
            Self::Open(path) => format!("{} could not be opened: {failure}", path.display()),
            Self::OpenUrl(url) => format!("{url} could not be opened: {failure}"),
            Self::OpenInBrowser { file } => format!(
                "{} could not be opened in the browser: {failure}",
                file.display()
            ),
            Self::Reveal(path) => format!(
                "{} could not be shown in the file manager: {failure}",
                path.display()
            ),
        }
    }

    /// The shell call itself, in this process.
    fn perform_here(&self) -> Result<(), ShellFailure> {
        match self {
            Self::Open(path) => tauri_plugin_opener::open_path(path, None::<&str>),
            Self::OpenUrl(url) => tauri_plugin_opener::open_url(url, None::<&str>),
            Self::OpenInBrowser { file } => return open_in_browser(file),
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
        let (option, argument) = match self {
            Self::Open(path) => (OPEN_OPTION, path.as_os_str()),
            Self::OpenUrl(url) => (OPEN_URL_OPTION, std::ffi::OsStr::new(url)),
            Self::OpenInBrowser { file } => (OPEN_IN_BROWSER_OPTION, file.as_os_str()),
            Self::Reveal(path) => (REVEAL_OPTION, path.as_os_str()),
        };
        let mut command = std::process::Command::new(executable);
        command
            .arg(option)
            .arg(argument)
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

/// Opens a design in the default web browser, re-checking the path first (this may run in a
/// fresh helper process that trusts nothing on its command line). Falls back to the `.html`
/// association only when no browser is set (SPEC-024 D27).
fn open_in_browser(file: &Path) -> Result<(), ShellFailure> {
    #[cfg(target_os = "macos")]
    let launch = open_in_default_web_browser_macos(file);
    #[cfg(not(target_os = "macos"))]
    let launch = peer_spec_core::web_browser::open_in_default_web_browser(file);
    match launch.map_err(|error| ShellFailure(error.to_string()))? {
        WebBrowserLaunch::Started => Ok(()),
        WebBrowserLaunch::NoneRegistered => tauri_plugin_opener::open_path(file, None::<&str>)
            .map_err(|error| ShellFailure(error.to_string())),
    }
}

/// macOS: the application Launch Services opens `https` links with, given the design as a
/// document through `open -a` (no shell). Best effort, unvalidated on a Mac (SPEC-024 T1.6).
#[cfg(target_os = "macos")]
fn open_in_default_web_browser_macos(file: &Path) -> std::io::Result<WebBrowserLaunch> {
    peer_spec_core::web_browser::check_design_file(file)?;
    let Some(application) = default_web_browser_application() else {
        return Ok(WebBrowserLaunch::NoneRegistered);
    };
    let output = std::process::Command::new("/usr/bin/open")
        .arg("-a")
        .arg(&application)
        .arg("--")
        .arg(file)
        .stdin(std::process::Stdio::null())
        .output()?;
    if output.status.success() {
        Ok(WebBrowserLaunch::Started)
    } else {
        Err(std::io::Error::other(format!(
            "the web browser could not be started: {}",
            String::from_utf8_lossy(&output.stderr).trim()
        )))
    }
}

/// The application bundle Launch Services would open an `https` link with, if one is set.
#[cfg(target_os = "macos")]
fn default_web_browser_application() -> Option<PathBuf> {
    use objc2_app_kit::NSWorkspace;
    use objc2_foundation::{NSString, NSURL};
    let link = NSURL::URLWithString(&NSString::from_str("https://example.com/"))?;
    let application = NSWorkspace::sharedWorkspace().URLForApplicationToOpenURL(&link)?;
    Some(PathBuf::from(application.path()?.to_string()))
}

/// Opens a core-checked file using the saved macOS application. IntelliJ's documented launcher
/// receives only the file and line, letting the IDE reuse its already-open containing project or
/// open a standalone file. Starting IntelliJ returns after process creation, not editor completion.
/// Its streams and process group are detached; a background thread reaps its child on exit.
#[cfg(target_os = "macos")]
pub(crate) fn open_in_editor(
    path: &std::path::Path,
    line: u32,
    application: &str,
) -> Result<(), ShellFailure> {
    if application.is_empty() {
        return ShellAction::Open(path.to_owned()).perform();
    }
    let application = std::path::Path::new(application);
    if !application.is_absolute()
        || application
            .extension()
            .is_none_or(|extension| extension != "app")
        || !application.is_dir()
    {
        return Err(ShellFailure("The saved editor is not an installed application bundle. Choose an existing application.".into()));
    }
    let identity = std::process::Command::new("/usr/bin/plutil")
        .args(["-extract", "CFBundleIdentifier", "raw", "-o", "-"])
        .arg(application.join("Contents/Info.plist"))
        .output()
        .map_err(|error| {
            ShellFailure(format!("The editor's identity could not be read: {error}"))
        })?;
    if !identity.status.success() {
        return Err(ShellFailure(
            "The saved editor's application identity could not be read.".into(),
        ));
    }
    let identifier = String::from_utf8_lossy(&identity.stdout);
    let intellij = matches!(
        identifier.trim(),
        "com.jetbrains.intellij" | "com.jetbrains.intellij.ce"
    );
    let mut command = editor_command(path, line, application, intellij);
    if intellij {
        use std::os::unix::process::CommandExt;
        let mut child = command
            .process_group(0)
            .spawn()
            .map_err(|error| ShellFailure(format!("The editor could not be started: {error}")))?;
        std::thread::spawn(move || {
            if let Err(error) = child.wait() {
                eprintln!("The external editor process could not be reaped: {error}");
            }
        });
        return Ok(());
    }
    let output = command
        .output()
        .map_err(|error| ShellFailure(format!("The editor could not be started: {error}")))?;
    if output.status.success() {
        Ok(())
    } else {
        Err(ShellFailure(format!(
            "The editor could not be opened: {}",
            String::from_utf8_lossy(&output.stderr).trim()
        )))
    }
}

/// Builds a shell-free request. IntelliJ receives a file and line through its bundle launcher;
/// other applications receive a normal Launch Services document-open event.
#[cfg(target_os = "macos")]
fn editor_command(
    path: &std::path::Path,
    line: u32,
    application: &std::path::Path,
    intellij: bool,
) -> std::process::Command {
    let mut command = if intellij {
        let mut command = std::process::Command::new(application.join("Contents/MacOS/idea"));
        command
            .arg("--line")
            .arg(line.to_string())
            .arg(path)
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null());
        command
    } else {
        let mut command = std::process::Command::new("/usr/bin/open");
        command.arg("-a").arg(application).arg("--").arg(path);
        command
    };
    command.stdin(std::process::Stdio::null());
    command
}

/// The shell action this process was started to perform outside the application job, if its
/// arguments (after the program name) are exactly one shell option and a path. The entry point
/// checks this before anything else, so such a process never opens a workbench or a window.
pub(crate) fn requested_action(arguments: &[OsString]) -> Option<ShellAction> {
    match arguments {
        [option, path] if option == OPEN_OPTION => Some(ShellAction::Open(PathBuf::from(path))),
        // The copy re-checks the design itself when it performs the action.
        [option, file] if option == OPEN_IN_BROWSER_OPTION => Some(ShellAction::OpenInBrowser {
            file: PathBuf::from(file),
        }),
        // The copy opens only what the core would have: an http, https or mailto link.
        [option, url] if option == OPEN_URL_OPTION => {
            let url = url.to_str()?;
            peer_spec_core::renderer_protocol::checked_external_url(url).ok()?;
            Some(ShellAction::OpenUrl(url.to_owned()))
        }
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

    /// A citation cannot turn filename punctuation into editor options or shell commands. The
    /// project path is deliberately absent: IntelliJ decides which already-open project owns it.
    #[cfg(target_os = "macos")]
    #[test]
    fn intellij_receives_a_file_and_line_without_opening_another_project() {
        let path = std::path::Path::new("/repo/a b;$(touch injected)&.rs");
        let application = std::path::Path::new("/Applications/IntelliJ IDEA.app");
        let command = editor_command(path, 42, application, true);
        assert_eq!(
            command.get_program(),
            application.join("Contents/MacOS/idea")
        );
        assert_eq!(
            command.get_args().collect::<Vec<_>>(),
            ["--line", "42", path.to_str().unwrap()]
        );
    }

    /// The fake installed bundle records the actual argv and keeps running behind an explicit
    /// finish gate. Returning while that gate is closed proves the request did not wait for it.
    #[cfg(target_os = "macos")]
    #[test]
    fn intellij_launch_returns_while_the_editor_is_running() {
        use std::os::unix::fs::PermissionsExt;
        use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

        let root = std::env::temp_dir().join(format!(
            "peer-editor-{}-{}",
            std::process::id(),
            SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        let application = root.join("IntelliJ Test.app");
        std::fs::create_dir_all(application.join("Contents/MacOS")).unwrap();
        std::fs::write(application.join("Contents/Info.plist"),
            "<?xml version=\"1.0\"?><plist version=\"1.0\"><dict><key>CFBundleIdentifier</key><string>com.jetbrains.intellij</string></dict></plist>").unwrap();
        let arguments = root.join("arguments");
        let finish = root.join("finish");
        let completed = root.join("completed");
        let launcher = application.join("Contents/MacOS/idea");
        // This fixture path is generated by the test, never supplied by a citation or user.
        std::fs::write(&launcher, format!(
            "#!/bin/sh\nprintf '%s\\n' \"$@\" > '{}'\nfor attempt in 1 2 3 4 5; do\n  test -f '{}' && break\n  sleep 1\ndone\ntouch '{}'\n",
            arguments.display(), finish.display(), completed.display()
        )).unwrap();
        std::fs::set_permissions(&launcher, std::fs::Permissions::from_mode(0o700)).unwrap();
        let file = std::path::Path::new("/repo/a b;$(touch injected)&.rs");
        open_in_editor(file, 42, application.to_str().unwrap()).unwrap();
        let deadline = Instant::now() + Duration::from_secs(3);
        while !arguments.exists() && Instant::now() < deadline {
            std::thread::sleep(Duration::from_millis(10));
        }
        let running = !completed.exists();
        // Release the child even if an assertion below fails.
        std::fs::write(&finish, "").unwrap();
        assert!(running, "the request waited for the editor to finish");
        assert_eq!(
            std::fs::read_to_string(&arguments).unwrap(),
            "--line\n42\n/repo/a b;$(touch injected)&.rs\n"
        );
        let deadline = Instant::now() + Duration::from_secs(3);
        while !completed.exists() && Instant::now() < deadline {
            std::thread::sleep(Duration::from_millis(10));
        }
        assert!(completed.exists(), "the editor fixture did not exit");
        std::fs::remove_dir_all(root).unwrap();
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn other_saved_applications_receive_a_document_without_ide_arguments() {
        let command = editor_command(
            std::path::Path::new("/repo/image.png"),
            1,
            std::path::Path::new("/Applications/Preview.app"),
            false,
        );
        assert_eq!(
            command.get_args().collect::<Vec<_>>(),
            ["-a", "/Applications/Preview.app", "--", "/repo/image.png"]
        );
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn a_missing_or_non_bundle_editor_is_refused_before_launch() {
        for application in ["/missing/editor.app", "/bin/sh", "relative.app"] {
            assert!(open_in_editor(std::path::Path::new("/repo/file.md"), 1, application).is_err());
        }
    }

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
            requested_action(&arguments(&["--shell-open-url", "https://example.com/a"])),
            Some(ShellAction::OpenUrl("https://example.com/a".into()))
        );
        assert_eq!(requested_action(&arguments(&["--shell-open-url"])), None);
        assert_eq!(
            requested_action(&arguments(&["--shell-open-url", "file:///C:/a.exe"])),
            None
        );
        assert_eq!(
            requested_action(&arguments(&[
                "--shell-open-in-browser",
                r"C:\a b\Šđ\x.html"
            ])),
            Some(ShellAction::OpenInBrowser {
                file: PathBuf::from(r"C:\a b\Šđ\x.html")
            })
        );
        assert_eq!(
            requested_action(&arguments(&["--shell-open-in-browser", "a", "b"])),
            None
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
