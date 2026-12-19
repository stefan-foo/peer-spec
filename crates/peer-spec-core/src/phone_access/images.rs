//! Raster previews for admitted phones. Each chunk reopens the inventory item and verifies its
//! digest so an edit between requests cannot combine two different files.
use crate::{Cancellation, Workbench, WorkbenchError, attachments, base64, files};
use serde_json::{Value, json};

const CHUNK_BYTES: usize = 1024 * 1024;
const MAX_BYTES: usize = 8 * CHUNK_BYTES;
const MAX_SIDE: u32 = 8192;
const MAX_PIXELS: u64 = 16_777_216;

pub(super) fn supported(path: &str) -> bool {
    matches!(
        files::mime(path),
        Some("image/png" | "image/jpeg" | "image/webp")
    )
}

pub(super) fn read(
    workbench: &Workbench,
    spec: &str,
    path: &str,
    offset: usize,
    revision: Option<&str>,
    cancellation: &Cancellation,
) -> Result<Value, WorkbenchError> {
    if !supported(path) {
        return Err(WorkbenchError::InvalidInput(
            "Unsupported phone image format.".into(),
        ));
    }
    if offset >= MAX_BYTES
        || !offset.is_multiple_of(CHUNK_BYTES)
        || (offset != 0 && revision.is_none())
        || revision.is_some_and(|digest| {
            digest.len() != 64
                || !digest
                    .bytes()
                    .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
        })
    {
        return Err(WorkbenchError::InvalidInput(
            "Invalid image revision or offset.".into(),
        ));
    }
    let asset = workbench.read_asset_with_limit(spec, path, MAX_BYTES as u64, cancellation)?;
    if revision.is_some_and(|expected| expected != asset.revision) {
        return Err(WorkbenchError::Unavailable(
            "The image has changed. Reopen it.".into(),
        ));
    }
    let Some((media_type, width, height)) = attachments::image_header(&asset.bytes) else {
        return Err(WorkbenchError::InvalidInput(
            "Unreadable image header.".into(),
        ));
    };
    if media_type != asset.mime_type || offset >= asset.bytes.len() {
        return Err(WorkbenchError::InvalidInput(
            "Invalid image type or range.".into(),
        ));
    }
    if width > MAX_SIDE || height > MAX_SIDE || u64::from(width) * u64::from(height) > MAX_PIXELS {
        return Err(WorkbenchError::Limit(
            "Image dimensions exceed the phone preview limit.".into(),
        ));
    }
    let end = (offset + CHUNK_BYTES).min(asset.bytes.len());
    let bytes = base64::encode(&asset.bytes[offset..end], base64::STANDARD, true);
    cancellation.check()?;
    Ok(json!({
        "revision": asset.revision, "media_type": media_type, "width": width, "height": height,
        "byte_length": asset.bytes.len(), "offset": offset, "bytes": bytes,
        "next_offset": (end < asset.bytes.len()).then_some(end),
    }))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::phone_access::api::dispatch;
    use crate::review::test_support::ProposalFixture;

    #[test]
    fn phone_reads_scoped_image_chunks_at_one_revision_and_literal_source() {
        let fixture = ProposalFixture::new();
        let app = fixture.app();
        let spec = &fixture.specification_id;
        let root = fixture.root.join("spec");
        let image_path = root.join("sample.PNG");
        let mut png = base64::decode(
            "iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mP8z8BQDwAEhQGAhKmMIQAAAABJRU5ErkJggg==",
            base64::STANDARD, true,
        ).unwrap();
        png.resize(CHUNK_BYTES + 3, 0);
        std::fs::write(&image_path, &png).unwrap();
        let image = |path: &str, offset, revision: Option<&str>| {
            dispatch(
                &app,
                json!({"op":"image","spec":spec,"path":path,"offset":offset,"revision":revision}),
            )
        };
        let first = image("sample.PNG", 0, None).unwrap();
        assert_eq!(first["media_type"], "image/png");
        assert_eq!(first["next_offset"], CHUNK_BYTES);
        assert_eq!(first["byte_length"], png.len());
        assert_eq!(first["revision"], files::digest(&png));
        let revision = first["revision"].as_str();
        let last = image("sample.PNG", CHUNK_BYTES, revision).unwrap();
        assert_eq!(last["bytes"], "AAAA");
        assert!(last["next_offset"].is_null());
        let files = dispatch(&app, json!({"op":"files","spec":spec})).unwrap();
        assert!(
            files["files"]
                .as_array()
                .unwrap()
                .iter()
                .any(|f| f["path"] == "sample.PNG" && f["kind"] == "image")
        );
        let source = dispatch(
            &app,
            json!({"op":"document","spec":spec,"path":"rules.yaml"}),
        )
        .unwrap();
        assert_eq!(source["source"], "enabled: false\n");
        assert!(source.get("html").is_none());
        for (path, offset, pin) in [
            ("sample.PNG", 1, revision),
            ("sample.PNG", CHUNK_BYTES, None),
            ("sample.PNG", 2 * CHUNK_BYTES, revision),
            ("sample.PNG", 0, Some("bad")),
            ("../sample.PNG", 0, None),
            ("sample.svg", 0, None),
        ] {
            assert!(image(path, offset, pin).is_err());
        }
        png[CHUNK_BYTES] = 1;
        std::fs::write(&image_path, &png).unwrap();
        assert!(matches!(
            image("sample.PNG", CHUNK_BYTES, revision),
            Err(WorkbenchError::Unavailable(_))
        ));
        std::fs::write(root.join("wrong.jpg"), &png).unwrap();
        assert!(image("wrong.jpg", 0, None).is_err());
        png[16..20].copy_from_slice(&8000u32.to_be_bytes());
        png[20..24].copy_from_slice(&8000u32.to_be_bytes());
        std::fs::write(&image_path, &png).unwrap();
        assert!(matches!(
            image("sample.PNG", 0, None),
            Err(WorkbenchError::Limit(_))
        ));
        std::fs::File::create(&image_path)
            .unwrap()
            .set_len(MAX_BYTES as u64 + 1)
            .unwrap();
        assert!(image("sample.PNG", 0, None).is_err());
    }
}
