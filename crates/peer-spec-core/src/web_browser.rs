//! Opening a saved design in the person's default web browser, for Open in browser (SPEC-024
//! REQ-176, D27). [`crate::Workbench::resolve_design_file`] checks the design against its
//! specification; the desktop host then hands only that absolute path to a shell helper started
//! outside the application job, which calls this module. The helper is a fresh process that
//! trusts nothing on its command line, so [`check_design_file`] re-checks the path and the browser
//! is resolved here from the system's own settings, never from a program path passed in.
//!
//! Dependency direction: called by the desktop host; uses `files` (document kinds) and the
//! platform module.
use std::io;
use std::path::Path;

pub use crate::platform::WebBrowserLaunch;
use crate::{DocumentKind, files, platform};

/// Re-checks a path handed to the shell helper: absolute, a design by extension (`.html`,
/// `.htm`) and an existing regular file, not a link. Errors are `InvalidInput` (or the
/// filesystem's own error) with a message for the person.
pub fn check_design_file(file: &Path) -> io::Result<()> {
    let refuse = |reason: &str| io::Error::new(io::ErrorKind::InvalidInput, reason.to_owned());
    if !file.is_absolute() {
        return Err(refuse("the design path is not absolute"));
    }
    let name = file
        .to_str()
        .ok_or_else(|| refuse("the design path is not valid Unicode"))?;
    if !matches!(files::kind(name), DocumentKind::Design) {
        return Err(refuse(
            "only a design (.html or .htm file) opens in the browser",
        ));
    }
    if !std::fs::symlink_metadata(file)?.file_type().is_file() {
        return Err(refuse("the design is not a regular file"));
    }
    Ok(())
}

/// Checks `file` with [`check_design_file`] and starts the default web browser (the program set
/// for `https` links) with it. [`WebBrowserLaunch::NoneRegistered`] when no browser command is
/// set; the caller then opens the file with its `.html` association. On Windows the browser is
/// started without inheriting this process's handles, so call it from the shell helper outside
/// the application job. On macOS the host resolves the browser itself and this returns
/// `Unsupported`.
pub fn open_in_default_web_browser(file: &Path) -> io::Result<WebBrowserLaunch> {
    check_design_file(file)?;
    platform::open_in_default_web_browser(file)
}
