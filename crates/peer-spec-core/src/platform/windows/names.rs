//! Windows name rules for single path components (design §4.3, T1.8).
//!
//! Two levels apply:
//! - every open, removal and rename source refuses names that would leave the single-component
//!   contract: separators (a backslash is a path separator to NT) and `:` (alternate data stream
//!   syntax, which would open a hidden stream of the file);
//! - every name Peer Spec creates additionally refuses names that other Windows programs cannot
//!   open: reserved device names (`CON`, `NUL`, `COM1`, … with any extension), trailing dots or
//!   spaces, the characters `<>"|?*` and control characters.
//!
//! Existing entries with legacy names (trailing dots, device names) stay readable, because the
//! handle-relative opens do not apply Win32 path parsing.
use crate::platform::OpenRefusal;
use crate::platform::windows::metadata::normalized_name;
use std::ffi::OsStr;
use std::fs::File;
use std::io;
use std::os::windows::ffi::OsStrExt;
use std::path::Path;
use windows_sys::Wdk::System::SystemServices::RtlEqualUnicodeString;
use windows_sys::Win32::Foundation::UNICODE_STRING;

/// Refuses a successful open through an 8.3 alias. Case-only spellings stay valid; the kernel's
/// own Unicode comparison avoids confusing them with aliases. A literal `~` is not an alias.
///
/// A generated 8.3 alias always contains `~` (its `BASENAME~N` tail), so a requested name without
/// one cannot be an alias and the handle query is skipped.
pub(in crate::platform::windows) fn require_long_name(file: &File, name: &OsStr) -> io::Result<()> {
    if !name.encode_wide().any(|unit| unit == u16::from(b'~')) {
        return Ok(());
    }
    let normalized = normalized_name(file)?;
    let stored = Path::new(&normalized).file_name().ok_or_else(|| {
        io::Error::new(
            io::ErrorKind::InvalidData,
            "The opened entry has no normalized file name",
        )
    })?;
    let mut requested: Vec<u16> = name.encode_wide().collect();
    let mut stored: Vec<u16> = stored.encode_wide().collect();
    let unicode = |units: &mut Vec<u16>| -> io::Result<UNICODE_STRING> {
        let length = u16::try_from(units.len() * 2).map_err(|_| {
            io::Error::new(io::ErrorKind::InvalidInput, "The file name is too long")
        })?;
        Ok(UNICODE_STRING {
            Length: length,
            MaximumLength: length,
            Buffer: units.as_mut_ptr(),
        })
    };
    let requested = unicode(&mut requested)?;
    let stored = unicode(&mut stored)?;
    // SAFETY: both initialized strings refer to live UTF-16 buffers of their declared lengths.
    if !unsafe { RtlEqualUnicodeString(&requested, &stored, true) } {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            OpenRefusal::ShortNameAlias,
        ));
    }
    Ok(())
}

/// Device names Win32 path parsing maps to devices, in any case and with any extension. `COM0`
/// and `LPT0` are reserved since Windows 11; `CONIN$` and `CONOUT$` name the console buffers.
const RESERVED_DEVICES: [&str; 26] = [
    "CON", "PRN", "AUX", "NUL", "COM0", "COM1", "COM2", "COM3", "COM4", "COM5", "COM6", "COM7",
    "COM8", "COM9", "LPT0", "LPT1", "LPT2", "LPT3", "LPT4", "LPT5", "LPT6", "LPT7", "LPT8", "LPT9",
    "CONIN$", "CONOUT$",
];

/// Refuses a name that is not exactly one component of an existing entry.
pub(in crate::platform::windows) fn require_component(name: &OsStr) -> io::Result<()> {
    let wide: Vec<u16> = std::os::windows::ffi::OsStrExt::encode_wide(name).collect();
    let refused = wide.is_empty()
        || wide == [u16::from(b'.')]
        || wide == [u16::from(b'.'), u16::from(b'.')]
        || wide.iter().any(|&unit| {
            unit == 0
                || unit == u16::from(b'\\')
                || unit == u16::from(b'/')
                || unit == u16::from(b':')
        });
    if refused {
        return Err(invalid(
            "The name is not a single file name (separators, `:` streams and NUL are refused)",
        ));
    }
    Ok(())
}

/// Refuses a name for a new entry that Windows programs could not open by path.
pub(in crate::platform::windows) fn require_creatable(name: &OsStr) -> io::Result<()> {
    require_component(name)?;
    let Some(text) = name.to_str() else {
        return Err(invalid("The name is not valid Unicode"));
    };
    if text.ends_with('.') || text.ends_with(' ') {
        return Err(invalid("Windows names cannot end with a dot or a space"));
    }
    if text
        .chars()
        .any(|character| character < ' ' || matches!(character, '<' | '>' | '"' | '|' | '?' | '*'))
    {
        return Err(invalid(
            "The name contains a character Windows does not allow",
        ));
    }
    if is_reserved_device(text) {
        return Err(invalid("The name is reserved for a Windows device"));
    }
    Ok(())
}

/// Whether `name` is a reserved device name, with or without an extension (`CON`, `nul.md`).
/// Superscript digits (`COM¹`) are reserved too.
pub(in crate::platform::windows) fn is_reserved_device(name: &str) -> bool {
    let stem = name.split('.').next().unwrap_or(name).trim_end_matches(' ');
    let stem = stem
        .replace('\u{00B9}', "1")
        .replace('\u{00B2}', "2")
        .replace('\u{00B3}', "3");
    RESERVED_DEVICES
        .iter()
        .any(|device| device.eq_ignore_ascii_case(&stem))
}

fn invalid(message: &'static str) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidInput, message)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn components_refuse_separators_and_stream_syntax() {
        for name in ["", ".", "..", "a\\b", "a/b", "notes.md:secret", "nul\0"] {
            assert!(require_component(OsStr::new(name)).is_err(), "{name:?}");
        }
        for name in ["notes.md", "CON.md", "trailing.", "…"] {
            assert!(require_component(OsStr::new(name)).is_ok(), "{name:?}");
        }
    }

    #[test]
    fn created_names_refuse_devices_trailing_dots_and_reserved_characters() {
        for name in [
            "CON",
            "con.md",
            "Nul.txt",
            "COM1",
            "lpt9.log",
            "COM¹",
            "a.",
            "a ",
            "a?b",
            "a|b",
            "COM0",
            "lpt0.md",
            "CONIN$",
            "conout$.txt",
        ] {
            assert!(require_creatable(OsStr::new(name)).is_err(), "{name:?}");
        }
        for name in [
            "CONSOLE.md",
            "COM10",
            "README.md",
            ".peer-spec",
            "Café 🚀.md",
        ] {
            assert!(require_creatable(OsStr::new(name)).is_ok(), "{name:?}");
        }
    }
}
