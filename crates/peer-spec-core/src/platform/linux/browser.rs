//! The default web browser on Linux (SPEC-024 D27): `xdg-settings get default-web-browser` names
//! a desktop entry; its `Exec` key, read from the XDG data directories, starts the browser with
//! the file URL of a saved design. Unvalidated: the core has no Linux build yet (SPEC-008 T1.6).
//!
//! `Exec` is split into arguments by the Desktop Entry Specification's quoting rules and started
//! without a shell; the field codes `%u`, `%U`, `%f` and `%F` take the file (a URL or a path), the
//! deprecated and icon codes are dropped, and `%%` is a literal `%`.
use crate::platform::WebBrowserLaunch;
use std::io;
use std::os::unix::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

/// Opens `file` (an absolute path the caller checked) with the default web browser.
/// [`WebBrowserLaunch::NoneRegistered`] when none is set or its entry has no `Exec`.
pub(crate) fn open_in_default_web_browser(file: &Path) -> io::Result<WebBrowserLaunch> {
    let Some(entry) = default_browser_entry()? else {
        return Ok(WebBrowserLaunch::NoneRegistered);
    };
    let Some(exec) = desktop_entries(&entry).find_map(|path| exec_line(&path)) else {
        return Ok(WebBrowserLaunch::NoneRegistered);
    };
    let path = file.to_str().ok_or_else(|| {
        io::Error::new(io::ErrorKind::InvalidInput, "the path is not valid Unicode")
    })?;
    let arguments = exec_arguments(&exec, &file_url(path), path).ok_or_else(|| {
        io::Error::new(
            io::ErrorKind::InvalidData,
            "the default web browser's desktop entry has a malformed Exec line",
        )
    })?;
    let (program, rest) = arguments.split_first().ok_or_else(|| {
        io::Error::new(io::ErrorKind::InvalidData, "the Exec line names no program")
    })?;
    let mut child = Command::new(program)
        .args(rest)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        // Its own process group, so a terminal's signals to the application do not reach it.
        .process_group(0)
        .spawn()?;
    // The browser outlives this call; a thread reaps it when it exits.
    std::thread::spawn(move || {
        if let Err(error) = child.wait() {
            eprintln!("The web browser process could not be reaped: {error}");
        }
    });
    Ok(WebBrowserLaunch::Started)
}

/// The desktop file ID `xdg-settings` reports, or `None` when none is set or the tool is absent.
fn default_browser_entry() -> io::Result<Option<String>> {
    let output = match Command::new("xdg-settings")
        .args(["get", "default-web-browser"])
        .stdin(Stdio::null())
        .stderr(Stdio::null())
        .output()
    {
        Ok(output) => output,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(None),
        Err(error) => return Err(error),
    };
    let entry = String::from_utf8_lossy(&output.stdout).trim().to_owned();
    let valid = output.status.success()
        && entry.ends_with(".desktop")
        && !entry.contains(['/', '\0'])
        && !entry.starts_with('.');
    Ok(valid.then_some(entry))
}

/// The candidate paths of desktop file `entry`, in XDG precedence: `$XDG_DATA_HOME` (default
/// `~/.local/share`), then each of `$XDG_DATA_DIRS` (default `/usr/local/share:/usr/share`).
fn desktop_entries(entry: &str) -> impl Iterator<Item = PathBuf> {
    let home = std::env::var_os("XDG_DATA_HOME")
        .map(PathBuf::from)
        .filter(|path| path.is_absolute())
        .or_else(|| std::env::var_os("HOME").map(|home| PathBuf::from(home).join(".local/share")));
    let system = std::env::var("XDG_DATA_DIRS")
        .ok()
        .filter(|value| !value.is_empty())
        .unwrap_or_else(|| "/usr/local/share:/usr/share".to_owned());
    let system: Vec<PathBuf> = system
        .split(':')
        .map(PathBuf::from)
        .filter(|path| path.is_absolute())
        .collect();
    let entry = entry.to_owned();
    home.into_iter()
        .chain(system)
        .map(move |directory| directory.join("applications").join(&entry))
}

/// The `Exec` value of the `[Desktop Entry]` group of the file at `path`, if it has one.
fn exec_line(path: &Path) -> Option<String> {
    let text = std::fs::read_to_string(path).ok()?;
    let mut in_entry = false;
    for line in text.lines() {
        let line = line.trim();
        if line.starts_with('[') {
            in_entry = line == "[Desktop Entry]";
        } else if in_entry && let Some(value) = line.strip_prefix("Exec=") {
            return Some(value.trim().to_owned());
        }
    }
    None
}

/// The `file://` URL of absolute path `path`, every byte outside `A–Z a–z 0–9 - . _ ~ /`
/// percent-encoded.
fn file_url(path: &str) -> String {
    let mut url = String::from("file://");
    for byte in path.bytes() {
        if byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'.' | b'_' | b'~' | b'/') {
            url.push(char::from(byte));
        } else {
            url.push_str(&format!("%{byte:02X}"));
        }
    }
    url
}

/// Splits `exec` into arguments and expands its field codes; `None` when quoting is unbalanced.
/// A line without a file field code receives the URL as its last argument.
fn exec_arguments(exec: &str, url: &str, path: &str) -> Option<Vec<String>> {
    let mut arguments = Vec::new();
    let mut current = String::new();
    let mut started = false;
    let mut quoted = false;
    let mut substituted = false;
    let mut characters = exec.chars();
    while let Some(character) = characters.next() {
        match character {
            '"' => {
                quoted = !quoted;
                started = true;
            }
            '\\' if quoted => current.push(characters.next()?),
            ' ' | '\t' if !quoted => {
                if started {
                    arguments.push(std::mem::take(&mut current));
                    started = false;
                }
            }
            '%' => match characters.next()? {
                'u' | 'U' => {
                    current.push_str(url);
                    substituted = true;
                    started = true;
                }
                'f' | 'F' => {
                    current.push_str(path);
                    substituted = true;
                    started = true;
                }
                '%' => {
                    current.push('%');
                    started = true;
                }
                // %i, %c, %k and the deprecated codes carry nothing for a browser.
                _ => {}
            },
            other => {
                current.push(other);
                started = true;
            }
        }
    }
    if quoted {
        return None;
    }
    if started {
        arguments.push(current);
    }
    if !substituted {
        arguments.push(url.to_owned());
    }
    Some(arguments)
}
