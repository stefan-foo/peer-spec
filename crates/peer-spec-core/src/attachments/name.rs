//! The display name of an attached file, sanitized so it can also be used as a file name on
//! macOS, Windows and Linux when a provider gets a copy.
use crate::WorkbenchError;

/// The most bytes a name keeps (the common file-system limit).
const MAX_NAME_BYTES: usize = 255;
/// An extension longer than this is not kept separately when a long name is shortened.
const MAX_KEPT_EXTENSION_BYTES: usize = 16;

/// Keeps only the last path component; replaces control and invisible formatting characters
/// (which could disguise an extension) and characters Windows refuses with `_`; drops leading
/// spaces and trailing dots and spaces; prefixes a Windows device name (`CON`, `COM1`, …) with
/// `_`; and shortens the name to 255 bytes, keeping a short extension. Refuses with
/// `InvalidInput` a name with nothing left.
pub(super) fn sanitized(name: &str) -> Result<String, WorkbenchError> {
    let last = name.rsplit(['/', '\\']).next().unwrap_or_default();
    let replaced: String = last
        .chars()
        .map(|c| if refused(c) { '_' } else { c })
        .collect();
    let trimmed = replaced
        .trim_start_matches(char::is_whitespace)
        .trim_end_matches(|c: char| c == '.' || c.is_whitespace());
    if trimmed.is_empty() {
        return Err(WorkbenchError::InvalidInput(
            "An attachment needs a file name.".into(),
        ));
    }
    let named = if is_device_name(trimmed) {
        format!("_{trimmed}")
    } else {
        trimmed.to_owned()
    };
    Ok(shortened(&named, MAX_NAME_BYTES))
}

fn refused(c: char) -> bool {
    c.is_control()
        || matches!(c, '<' | '>' | ':' | '"' | '|' | '?' | '*')
        || matches!(
            c,
            '\u{200b}'..='\u{200f}' | '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}' | '\u{feff}'
        )
}

/// Windows device names, with or without an extension, in any case.
fn is_device_name(name: &str) -> bool {
    let stem = name.split('.').next().unwrap_or_default().trim_end();
    let upper = stem.to_ascii_uppercase();
    matches!(upper.as_str(), "CON" | "PRN" | "AUX" | "NUL")
        || (upper.len() == 4
            && (upper.starts_with("COM") || upper.starts_with("LPT"))
            && upper.as_bytes()[3].is_ascii_digit()
            && upper.as_bytes()[3] != b'0')
}

/// `name` within `budget` bytes (more than [`MAX_KEPT_EXTENSION_BYTES`]): a longer name loses
/// the end of its stem and keeps a short extension.
pub(crate) fn shortened(name: &str, budget: usize) -> String {
    if name.len() <= budget {
        return name.to_owned();
    }
    let extension = name
        .rfind('.')
        .filter(|&dot| dot > 0 && name.len() - dot <= MAX_KEPT_EXTENSION_BYTES)
        .map_or("", |dot| &name[dot..]);
    let mut stem_end = budget - extension.len();
    while !name.is_char_boundary(stem_end) {
        stem_end -= 1;
    }
    let stem = name[..stem_end].trim_end_matches(|c: char| c == '.' || c.is_whitespace());
    format!("{stem}{extension}")
}
