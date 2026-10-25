//! URL checks shared by the content protocols that parse addresses from page content (the asset
//! protocol, [`super::asset_url`], and the extension protocol, [`super::plugin`]).

use tauri::Url;

/// Whether `url` is on `origin` (`scheme://host`) with no port, credentials or fragment.
pub(super) fn is_plain_url_of(url: &Url, origin: &str) -> bool {
    url.host_str()
        .is_some_and(|host| format!("{}://{host}", url.scheme()) == origin)
        && url.port().is_none()
        && url.username().is_empty()
        && url.password().is_none()
        && url.fragment().is_none()
}

/// A percent-decoded, non-empty UTF-8 segment that is neither `.` nor `..` and holds no `/` or NUL.
pub(super) fn decoded_segment(encoded: &str) -> Option<String> {
    let mut bytes = Vec::with_capacity(encoded.len());
    let mut input = encoded.bytes();
    while let Some(byte) = input.next() {
        if byte == b'%' {
            let high = char::from(input.next()?).to_digit(16)?;
            let low = char::from(input.next()?).to_digit(16)?;
            bytes.push(u8::try_from(high * 16 + low).ok()?);
        } else {
            bytes.push(byte);
        }
    }
    let segment = String::from_utf8(bytes).ok()?;
    let valid =
        !segment.is_empty() && segment != "." && segment != ".." && !segment.contains(['/', '\0']);
    valid.then_some(segment)
}
