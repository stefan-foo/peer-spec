//! The asset URL grammar of the content surface, shared by the renderer shim that builds the URLs
//! (`renderer/hosts/tauri.js`, `assetURL`) and the asset protocol that parses them; the interface
//! never builds or parses one.
//!
//! `<asset origin>/<specification id>/<path segments>?revision=<sha-256>`: every segment
//! percent-encoded, the revision the lowercase hex SHA-256 the document was rendered against. The
//! path grammar is the one `ReaderAssetRequest.swift` parses for the native app, where the
//! specification id is the URL host instead of the first segment. Parsing is strict because the URL
//! comes from page content; the core still checks the path against the specification inventory.

use tauri::Url;

/// One image request from the content frame.
#[derive(Debug, PartialEq, Eq)]
pub(crate) struct AssetRequest {
    pub(crate) specification_id: String,
    /// Specification-relative path, segments joined by `/`.
    pub(crate) relative_path: String,
    /// The content digest the rendered document named for the image.
    pub(crate) revision: String,
}

impl AssetRequest {
    /// Parses `url` for the asset origin `origin` (`scheme://host`); `None` for any URL that is
    /// not exactly the shape above.
    pub(crate) fn parse(url: &Url, origin: &str) -> Option<Self> {
        let url_origin = format!("{}://{}", url.scheme(), url.host_str()?);
        if url_origin != origin
            || url.port().is_some()
            || !url.username().is_empty()
            || url.password().is_some()
            || url.fragment().is_some()
        {
            return None;
        }
        let revision = url.query()?.strip_prefix("revision=")?;
        if !is_revision(revision) {
            return None;
        }
        // The segments are still percent-encoded, so an encoded slash cannot add a separator.
        let mut segments = url.path_segments()?.map(decoded_segment);
        let specification_id = segments.next()??;
        let path = segments.collect::<Option<Vec<_>>>()?;
        if path.is_empty() {
            return None;
        }
        Some(Self {
            specification_id,
            relative_path: path.join("/"),
            revision: revision.to_owned(),
        })
    }
}

fn is_revision(value: &str) -> bool {
    value.len() == 64
        && value
            .bytes()
            .all(|byte| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte))
}

/// A percent-decoded, non-empty UTF-8 segment that is neither `.` nor `..` and holds no `/` or NUL.
fn decoded_segment(encoded: &str) -> Option<String> {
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

#[cfg(test)]
mod tests {
    use super::*;

    const ORIGIN: &str = "http://peerspec-asset.localhost";
    const REVISION: &str = "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef";

    fn parse(text: &str) -> Option<AssetRequest> {
        AssetRequest::parse(&Url::parse(text).expect("test URL"), ORIGIN)
    }

    #[test]
    fn a_well_formed_url_names_the_specification_path_and_revision() {
        assert_eq!(
            parse(&format!(
                "{ORIGIN}/spec%2D1/images/diagram%20one.png?revision={REVISION}"
            )),
            Some(AssetRequest {
                specification_id: "spec-1".into(),
                relative_path: "images/diagram one.png".into(),
                revision: REVISION.into(),
            })
        );
    }

    #[test]
    fn urls_outside_the_grammar_are_refused() {
        for refused in [
            // Another origin, a port, credentials or a fragment.
            format!("http://peerspec-renderer.localhost/s/a.png?revision={REVISION}"),
            format!("http://peerspec-asset.localhost:8080/s/a.png?revision={REVISION}"),
            format!("http://user@peerspec-asset.localhost/s/a.png?revision={REVISION}"),
            format!("{ORIGIN}/s/a.png?revision={REVISION}#x"),
            // A missing, malformed or extra query.
            format!("{ORIGIN}/s/a.png"),
            format!("{ORIGIN}/s/a.png?revision={}", REVISION.to_uppercase()),
            format!("{ORIGIN}/s/a.png?revision={REVISION}&x=1"),
            // No path after the specification, an encoded separator or NUL, an empty segment.
            format!("{ORIGIN}/s?revision={REVISION}"),
            format!("{ORIGIN}/s/a%2Fb.png?revision={REVISION}"),
            format!("{ORIGIN}/s/a%00.png?revision={REVISION}"),
            format!("{ORIGIN}/s//a.png?revision={REVISION}"),
            format!("{ORIGIN}/s/%2E%2E/a.png?revision={REVISION}"),
        ] {
            assert_eq!(parse(&refused), None, "{refused}");
        }
    }
}
