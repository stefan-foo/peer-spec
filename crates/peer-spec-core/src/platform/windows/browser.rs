//! The default web browser on Windows (SPEC-024 D27): the command registered for opening `https`
//! links, started with the file URL of a saved design.
//!
//! The command comes from the association `AssocQueryStringW` resolves for the current user (it
//! reads the user's choice before the machine-wide registration), never from a caller. Its `%1`,
//! `%L` and `%*` placeholders take the file URL; the URL is percent-encoded down to characters
//! that need no quoting (no spaces, quotes or other separators), so the registered command line,
//! with its own quoting, stays intact whatever the path holds. The browser is started with
//! `CreateProcessW` without inheriting handles: the waiting application reads the shell helper's
//! standard error until it closes, and a browser that held a copy would keep that wait open.
use crate::platform::WebBrowserLaunch;
use std::io;
use std::os::windows::ffi::OsStrExt;
use std::os::windows::io::{FromRawHandle, OwnedHandle};
use std::path::{Path, PathBuf};
use windows_sys::Win32::Foundation::{ERROR_FILE_NOT_FOUND, ERROR_NO_ASSOCIATION, S_FALSE, S_OK};
use windows_sys::Win32::System::Threading::{CreateProcessW, PROCESS_INFORMATION, STARTUPINFOW};
use windows_sys::Win32::UI::Shell::{
    ASSOCF_IS_PROTOCOL, ASSOCF_NOTRUNCATE, ASSOCSTR_COMMAND, AssocQueryStringW,
};

/// Opens `file` (an absolute path the caller checked) with the command registered for `https`
/// links. [`WebBrowserLaunch::NoneRegistered`] when there is no such command, for example a
/// handler registered only through `DelegateExecute`; the caller then uses the `.html`
/// association, as it does for an unquoted command whose program is not its first word (a path
/// with spaces left unquoted cannot be split safely). Errors: the path cannot be a file URL, the
/// registered command names no installed program, or the program could not be started.
pub(crate) fn open_in_default_web_browser(file: &Path) -> io::Result<WebBrowserLaunch> {
    let Some(registered) = https_open_command()? else {
        return Ok(WebBrowserLaunch::NoneRegistered);
    };
    match launch_of(&registered, &file_url(file)?)? {
        Some((program, command_line)) => {
            start_without_inherited_handles(&program, &command_line)?;
            Ok(WebBrowserLaunch::Started)
        }
        None => Ok(WebBrowserLaunch::NoneRegistered),
    }
}

/// The program and command line that open `url` with the `registered` command, or `None` when
/// the command is unquoted and its first word names no program: Windows reads such a path with
/// spaces by guessing, which this launcher does not do.
fn launch_of(registered: &str, url: &str) -> io::Result<Option<(PathBuf, String)>> {
    let command_line = substitute_url(registered, url);
    match program_of(&command_line) {
        Some(program) => Ok(Some((program, command_line))),
        None if !registered.starts_with('"') => Ok(None),
        None => Err(io::Error::new(
            io::ErrorKind::NotFound,
            "the default web browser's registered command names no installed program",
        )),
    }
}

/// The `open` command registered for the `https` protocol, or `None` when none is registered.
fn https_open_command() -> io::Result<Option<String>> {
    let protocol = wide_z("https");
    let verb = wide_z("open");
    let flags = ASSOCF_IS_PROTOCOL | ASSOCF_NOTRUNCATE;
    let mut length = 0u32;
    // SAFETY: both strings are NUL-terminated and outlive the call; a null output buffer asks
    // only for the length in characters, written to `length`.
    let sized = unsafe {
        AssocQueryStringW(
            flags,
            ASSOCSTR_COMMAND,
            protocol.as_ptr(),
            verb.as_ptr(),
            std::ptr::null_mut(),
            &mut length,
        )
    };
    if is_unregistered(sized) {
        return Ok(None);
    }
    if sized != S_FALSE && sized != S_OK {
        return Err(io::Error::from_raw_os_error(sized));
    }
    let mut buffer = vec![0u16; length as usize];
    // SAFETY: `buffer` holds `length` characters, the size the first call reported.
    let read = unsafe {
        AssocQueryStringW(
            flags,
            ASSOCSTR_COMMAND,
            protocol.as_ptr(),
            verb.as_ptr(),
            buffer.as_mut_ptr(),
            &mut length,
        )
    };
    if is_unregistered(read) {
        return Ok(None);
    }
    if read != S_OK {
        return Err(io::Error::from_raw_os_error(read));
    }
    let end = buffer
        .iter()
        .position(|&unit| unit == 0)
        .unwrap_or(buffer.len());
    let command = String::from_utf16(&buffer[..end]).map_err(|_| {
        io::Error::new(
            io::ErrorKind::InvalidData,
            "the default web browser's registered command is not valid Unicode",
        )
    })?;
    let command = command.trim();
    Ok((!command.is_empty()).then(|| command.to_owned()))
}

/// Whether `result` says the protocol has no `open` command (missing key or no association).
fn is_unregistered(result: i32) -> bool {
    [ERROR_NO_ASSOCIATION, ERROR_FILE_NOT_FOUND]
        .into_iter()
        .any(|error| result == hresult_from_win32(error))
}

/// `HRESULT_FROM_WIN32` for an error code in the Win32 facility.
fn hresult_from_win32(error: u32) -> i32 {
    ((error & 0xFFFF) | 0x8007_0000) as i32
}

/// The `file:` URL of an absolute drive (`C:\…`) or UNC (`\\server\share\…`) path, verbatim
/// prefixes removed. Every byte of each name outside `A–Z a–z 0–9 - . _ ~` is percent-encoded
/// as UTF-8, so the URL holds no spaces, quotes, `%` placeholders or other command-line syntax.
fn file_url(path: &Path) -> io::Result<String> {
    let text = path.to_str().ok_or_else(|| {
        io::Error::new(io::ErrorKind::InvalidInput, "the path is not valid Unicode")
    })?;
    let text = if let Some(unc) = text.strip_prefix(r"\\?\UNC\") {
        format!(r"\\{unc}")
    } else {
        text.strip_prefix(r"\\?\").unwrap_or(text).to_owned()
    };
    let not_absolute = || {
        io::Error::new(
            io::ErrorKind::InvalidInput,
            "the path is not an absolute file path",
        )
    };
    let (prefix, rest) = if let Some(unc) = text.strip_prefix(r"\\") {
        let (server, rest) = unc.split_once('\\').ok_or_else(not_absolute)?;
        if server.is_empty() {
            return Err(not_absolute());
        }
        (format!("file://{}", encode(server)), rest)
    } else {
        let bytes = text.as_bytes();
        if bytes.len() < 3 || !bytes[0].is_ascii_alphabetic() || &text[1..3] != r":\" {
            return Err(not_absolute());
        }
        (format!("file:///{}:", &text[..1]), &text[3..])
    };
    let names: Vec<String> = rest.split('\\').map(encode).collect();
    Ok(format!("{prefix}/{}", names.join("/")))
}

/// Percent-encodes every UTF-8 byte of `name` outside the URL's unreserved characters.
fn encode(name: &str) -> String {
    let mut encoded = String::with_capacity(name.len());
    for byte in name.bytes() {
        if byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'.' | b'_' | b'~') {
            encoded.push(char::from(byte));
        } else {
            encoded.push_str(&format!("%{byte:02X}"));
        }
    }
    encoded
}

/// The registered `command` with `%1`, `%L`/`%l` and `%*` replaced by `url` in one pass (so a
/// `%` inside the URL is never read as a placeholder); other `%` sequences stay as written. A
/// command without a placeholder receives the URL as its last argument.
fn substitute_url(command: &str, url: &str) -> String {
    let mut result = String::with_capacity(command.len() + url.len());
    let mut substituted = false;
    let mut characters = command.chars().peekable();
    while let Some(character) = characters.next() {
        if character == '%' && matches!(characters.peek(), Some('1' | 'L' | 'l' | '*')) {
            characters.next();
            result.push_str(url);
            substituted = true;
        } else {
            result.push(character);
        }
    }
    if !substituted {
        result.push(' ');
        result.push_str(url);
    }
    result
}

/// The program a command line starts: its quoted first token, or the text before the first
/// space. Only an absolute path to an existing regular file is accepted, so a bare name is never
/// searched for along `PATH` or in the current directory.
fn program_of(command_line: &str) -> Option<PathBuf> {
    let program = match command_line.strip_prefix('"') {
        Some(quoted) => &quoted[..quoted.find('"')?],
        None => command_line.split([' ', '\t']).next()?,
    };
    let program = PathBuf::from(program);
    (program.is_absolute() && program.is_file()).then_some(program)
}

/// Starts `program` with the full `command_line`, inheriting no handles, and returns once the
/// process exists without waiting for it.
fn start_without_inherited_handles(program: &Path, command_line: &str) -> io::Result<()> {
    let application: Vec<u16> = program
        .as_os_str()
        .encode_wide()
        .chain(std::iter::once(0))
        .collect();
    let mut arguments = wide_z(command_line);
    // SAFETY: STARTUPINFOW and PROCESS_INFORMATION are plain data; zero is their empty state.
    let mut startup: STARTUPINFOW = unsafe { std::mem::zeroed() };
    startup.cb = std::mem::size_of::<STARTUPINFOW>() as u32;
    let mut started: PROCESS_INFORMATION = unsafe { std::mem::zeroed() };
    // SAFETY: both strings are NUL-terminated, `arguments` is writable as CreateProcessW
    // requires, and the structures outlive the call. No handles are inherited.
    let created = unsafe {
        CreateProcessW(
            application.as_ptr(),
            arguments.as_mut_ptr(),
            std::ptr::null(),
            std::ptr::null(),
            0,
            0,
            std::ptr::null(),
            std::ptr::null(),
            &startup,
            &mut started,
        )
    };
    if created == 0 {
        return Err(io::Error::last_os_error());
    }
    // SAFETY: on success both handles are fresh and owned only here; dropping closes them.
    unsafe {
        drop(OwnedHandle::from_raw_handle(started.hProcess as _));
        drop(OwnedHandle::from_raw_handle(started.hThread as _));
    }
    Ok(())
}

/// `text` as a NUL-terminated UTF-16 string.
fn wide_z(text: &str) -> Vec<u16> {
    text.encode_utf16().chain(std::iter::once(0)).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Spaces, non-ASCII names, `#`, `%` and quotes become escapes, so the URL needs no quoting.
    #[test]
    fn file_urls_encode_every_separator_and_non_ascii_name() {
        assert_eq!(
            file_url(Path::new(
                r#"C:\Users\Ana Šoć\specs\a b#1%2\checkout "x".html"#
            ))
            .unwrap(),
            "file:///C:/Users/Ana%20%C5%A0o%C4%87/specs/a%20b%231%252/checkout%20%22x%22.html"
        );
        assert_eq!(
            file_url(Path::new(r"\\?\D:\design.htm")).unwrap(),
            "file:///D:/design.htm"
        );
        assert_eq!(
            file_url(Path::new(r"\\server\share\d e.html")).unwrap(),
            "file://server/share/d%20e.html"
        );
        assert_eq!(
            file_url(Path::new(r"\\?\UNC\server\share\x.html")).unwrap(),
            "file://server/share/x.html"
        );
        for relative in [r"designs\x.html", r"C:x.html", r"\x.html", r"\\server"] {
            assert!(file_url(Path::new(relative)).is_err(), "{relative}");
        }
    }

    /// The registered quoting is kept; `%1`, `%L` and `%*` take the URL once; a `%` sequence in
    /// the URL is not substituted again.
    #[test]
    fn registered_placeholders_take_the_url_once() {
        let url = "file:///C:/a%20b/%31.html";
        assert_eq!(
            substitute_url(
                r#""C:\Program Files\Google\Chrome\Application\chrome.exe" --single-argument %1"#,
                url
            ),
            r#""C:\Program Files\Google\Chrome\Application\chrome.exe" --single-argument file:///C:/a%20b/%31.html"#
        );
        assert_eq!(
            substitute_url(r#""C:\Firefox\firefox.exe" -osint -url "%1""#, url),
            r#""C:\Firefox\firefox.exe" -osint -url "file:///C:/a%20b/%31.html""#
        );
        assert_eq!(
            substitute_url(r#""C:\b.exe" %L %2"#, url),
            r#""C:\b.exe" file:///C:/a%20b/%31.html %2"#
        );
        assert_eq!(
            substitute_url(r#""C:\b.exe" -- %*"#, url),
            r#""C:\b.exe" -- file:///C:/a%20b/%31.html"#
        );
        assert_eq!(
            substitute_url(r#""C:\b.exe""#, url),
            r#""C:\b.exe" file:///C:/a%20b/%31.html"#
        );
    }

    /// The program is the quoted first token (spaces allowed) or the unquoted first word, and
    /// only an existing absolute file counts.
    #[test]
    fn the_program_is_an_existing_absolute_file() {
        let folder = std::env::temp_dir().join(format!("peer browser Š {}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        let program = folder.join("browser.exe");
        std::fs::write(&program, b"").unwrap();
        let quoted = format!(
            r#""{}" --single-argument file:///C:/x.html"#,
            program.display()
        );
        assert_eq!(program_of(&quoted), Some(program.clone()));
        assert_eq!(program_of(r#""browser.exe" file:///C:/x.html"#), None);
        assert_eq!(program_of(r#""C:\missing\browser.exe" %1"#), None);
        assert_eq!(program_of(r#""C:\unterminated.exe %1"#), None);
        // Unquoted, a path with spaces is cut at the first space and names nothing.
        let unquoted = format!("{} file:///C:/x.html", program.display());
        assert_eq!(program_of(&unquoted), None);
        let system = PathBuf::from(std::env::var_os("SystemRoot").unwrap()).join("notepad.exe");
        if !system.to_string_lossy().contains(' ') && system.is_file() {
            let line = format!("{} file:///C:/x.html", system.display());
            assert_eq!(program_of(&line), Some(system));
        }
        std::fs::remove_dir_all(&folder).unwrap();
    }

    /// An unquoted registered path with spaces counts as no registered browser, so the caller
    /// falls back to the `.html` association; a quoted command naming nothing is an error.
    #[test]
    fn an_unquoted_path_with_spaces_falls_back_to_the_html_association() {
        let folder =
            std::env::temp_dir().join(format!("peer browser fallback {}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        let program = folder.join("browser.exe");
        std::fs::write(&program, b"").unwrap();
        let url = "file:///C:/x.html";
        let unquoted = format!("{} %1", program.display());
        assert!(launch_of(&unquoted, url).unwrap().is_none());
        let quoted = format!(r#""{}" %1"#, program.display());
        assert_eq!(
            launch_of(&quoted, url).unwrap(),
            Some((program.clone(), format!(r#""{}" {url}"#, program.display())))
        );
        assert_eq!(
            launch_of(r#""C:\missing\browser.exe" %1"#, url)
                .unwrap_err()
                .kind(),
            io::ErrorKind::NotFound
        );
        std::fs::remove_dir_all(&folder).unwrap();
    }
}
