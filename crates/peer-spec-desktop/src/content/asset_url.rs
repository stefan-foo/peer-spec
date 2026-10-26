//! The asset URL grammar of the content surface, shared by the renderer shim that builds the URLs
//! (`renderer/hosts/tauri.js`, `assetURL`) and the asset protocol that parses them; the interface
//! never builds or parses one.
//!
//! `<asset origin>/<specification id>/<path segments>?revision=<sha-256>`: every segment
//! percent-encoded, the revision the lowercase hex SHA-256 the document was rendered against.
//! Parsing is strict because the URL
//! comes from page content; the core still checks the path against the specification inventory.
//!
//! The same origin also serves message attachments at `<asset origin>/attachment/<sha-256>`
//! ([`AttachmentRequest`]), built by `attachmentURL` in `renderer/hosts/tauri.js` for the content
//! frame and by the interface for its own images.
//!
//! Canvas pictures (SPEC-024 design §20) are served at `<asset origin>/canvas-picture/<name>`
//! ([`CanvasPictureRequest`]), the name being the core's 64-digit picture name; only the host
//! builds these URLs (`canvas_picture_url`).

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

/// What the asset protocol is asked for.
#[derive(Debug, PartialEq, Eq)]
pub(crate) enum AssetRoute {
    /// An image of a specification, by path and revision.
    Image(AssetRequest),
    /// A file attached to a message or draft, by digest.
    Attachment(AttachmentRequest),
    /// A kept picture of a canvas screen, by name.
    CanvasPicture(CanvasPictureRequest),
}

impl AssetRoute {
    /// Parses `url` for the asset origin `origin`; `None` for a URL of neither shape.
    pub(crate) fn parse(url: &Url, origin: &str) -> Option<Self> {
        AttachmentRequest::parse(url, origin)
            .map(Self::Attachment)
            .or_else(|| CanvasPictureRequest::parse(url, origin).map(Self::CanvasPicture))
            .or_else(|| AssetRequest::parse(url, origin).map(Self::Image))
    }
}

/// Whether `url` is on `origin` (`scheme://host`) with no port, credentials or fragment.
fn is_plain_url_of(url: &Url, origin: &str) -> bool {
    url.host_str()
        .is_some_and(|host| format!("{}://{host}", url.scheme()) == origin)
        && url.port().is_none()
        && url.username().is_empty()
        && url.password().is_none()
        && url.fragment().is_none()
}

/// The first path segment of an attachment URL. A specification image URL always carries
/// `?revision=` and an attachment URL never a query, so the two cannot be mistaken for one
/// another whatever a specification is called.
const ATTACHMENT_ROUTE: &str = "attachment";

/// One message attachment request from the content frame or the main window:
/// `<asset origin>/attachment/<digest>`, the digest being the lowercase hex SHA-256 of the bytes,
/// with no query. The core serves it only while a message, follow-up or draft references the digest.
#[derive(Debug, PartialEq, Eq)]
pub(crate) struct AttachmentRequest {
    pub(crate) digest: String,
}

/// The first path segment of a canvas picture URL; like an attachment URL it never has a query,
/// so a specification called "canvas-picture" keeps its images.
pub(crate) const CANVAS_PICTURE_ROUTE: &str = "canvas-picture";

/// One canvas picture request from the main window: `<asset origin>/canvas-picture/<name>`, the
/// name 64 lowercase hexadecimal digits, with no query.
#[derive(Debug, PartialEq, Eq)]
pub(crate) struct CanvasPictureRequest {
    pub(crate) name: String,
}

impl CanvasPictureRequest {
    /// Parses `url` for the asset origin `origin`; `None` for any URL that is not exactly this shape.
    pub(crate) fn parse(url: &Url, origin: &str) -> Option<Self> {
        if !is_plain_url_of(url, origin) || url.query().is_some() {
            return None;
        }
        let mut segments = url.path_segments()?;
        let (route, name, end) = (segments.next()?, segments.next()?, segments.next());
        (route == CANVAS_PICTURE_ROUTE && end.is_none() && is_revision(name)).then(|| Self {
            name: name.to_owned(),
        })
    }
}

impl AttachmentRequest {
    /// Parses `url` for the asset origin `origin`; `None` for any URL that is not exactly this shape.
    pub(crate) fn parse(url: &Url, origin: &str) -> Option<Self> {
        if !is_plain_url_of(url, origin) || url.query().is_some() {
            return None;
        }
        let mut segments = url.path_segments()?;
        let (route, digest, end) = (segments.next()?, segments.next()?, segments.next());
        (route == ATTACHMENT_ROUTE && end.is_none() && is_revision(digest)).then(|| Self {
            digest: digest.to_owned(),
        })
    }
}

impl AssetRequest {
    /// Parses `url` for the asset origin `origin` (`scheme://host`); `None` for any URL that is
    /// not exactly the shape above.
    pub(crate) fn parse(url: &Url, origin: &str) -> Option<Self> {
        if !is_plain_url_of(url, origin) {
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

    fn parse_attachment(text: &str) -> Option<AttachmentRequest> {
        AttachmentRequest::parse(&Url::parse(text).expect("test URL"), ORIGIN)
    }

    #[test]
    fn an_attachment_url_names_the_digest_and_nothing_else() {
        assert_eq!(
            parse_attachment(&format!("{ORIGIN}/attachment/{REVISION}")),
            Some(AttachmentRequest {
                digest: REVISION.into()
            })
        );
        for refused in [
            format!("http://peerspec-renderer.localhost/attachment/{REVISION}"),
            format!("{ORIGIN}/attachment/{REVISION}?revision={REVISION}"),
            format!("{ORIGIN}/attachment/{REVISION}#x"),
            format!("{ORIGIN}/attachment/{REVISION}/"),
            format!("{ORIGIN}/attachment/{REVISION}/more"),
            format!("{ORIGIN}/attachment/{}", REVISION.to_uppercase()),
            format!("{ORIGIN}/attachment/{}", &REVISION[1..]),
            format!("{ORIGIN}/attachment/..%2F{REVISION}"),
            format!("{ORIGIN}/other/{REVISION}"),
            format!("{ORIGIN}/attachment"),
        ] {
            assert_eq!(parse_attachment(&refused), None, "{refused}");
        }
        // A specification may be called "attachment": its image URL keeps its own grammar.
        let image = format!("{ORIGIN}/attachment/a.png?revision={REVISION}");
        assert_eq!(parse_attachment(&image), None);
        assert!(parse(&image).is_some());
    }

    #[test]
    fn a_canvas_picture_url_names_the_picture_and_nothing_else() {
        let parse_picture =
            |text: &str| CanvasPictureRequest::parse(&Url::parse(text).expect("test URL"), ORIGIN);
        assert_eq!(
            parse_picture(&format!("{ORIGIN}/canvas-picture/{REVISION}")),
            Some(CanvasPictureRequest {
                name: REVISION.into()
            })
        );
        for refused in [
            format!("{ORIGIN}/canvas-picture/{REVISION}?revision={REVISION}"),
            format!("{ORIGIN}/canvas-picture/{REVISION}/more"),
            format!("{ORIGIN}/canvas-picture/{}", REVISION.to_uppercase()),
            format!("{ORIGIN}/canvas-picture/..%2F{REVISION}"),
            format!("http://peerspec-renderer.localhost/canvas-picture/{REVISION}"),
        ] {
            assert_eq!(parse_picture(&refused), None, "{refused}");
        }
        let url = Url::parse(&format!("{ORIGIN}/canvas-picture/{REVISION}")).expect("test URL");
        assert!(matches!(
            AssetRoute::parse(&url, ORIGIN),
            Some(AssetRoute::CanvasPicture(_))
        ));
        // A specification may be called "canvas-picture": its image URL keeps its own grammar.
        let image = format!("{ORIGIN}/canvas-picture/a.png?revision={REVISION}");
        assert_eq!(parse_picture(&image), None);
        assert!(parse(&image).is_some());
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
