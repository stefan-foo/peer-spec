//! Attachment uploads and raster transfers for admitted phones. Each read rechecks the inventory
//! item or message attachment. Uploads become ordinary desktop attachments in the phone submission.
use crate::{Cancellation, Workbench, WorkbenchError, attachments, base64, files};
use serde::Deserialize;
use serde_json::{Value, json};

const CHUNK_BYTES: usize = 1024 * 1024;
const MAX_BYTES: usize = 8 * CHUNK_BYTES;
const MAX_SIDE: u32 = 8192;
const MAX_PIXELS: u64 = 16_777_216;
const MAX_ENCODED_IMAGE: usize = (attachments::MAX_IMAGE_BYTES as usize).div_ceil(3) * 4;
const MAX_ENCODED_FILE: usize = (attachments::MAX_FILE_BYTES as usize).div_ceil(3) * 4;
// The last group of each independently padded base64 string can cost one extra quartet.
pub(super) const MAX_ENCODED_BYTES: usize =
    ((attachments::MAX_TOTAL_BYTES as usize).div_ceil(3) + attachments::MAX_ATTACHMENTS - 1) * 4;

/// An unnamed upload is a prepared photo. A file has an explicit leaf name. The desktop
/// decides the type, dimensions and digest from the bytes in both cases.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Upload {
    bytes: String,
    #[serde(default, deserialize_with = "file_name")]
    name: Option<String>,
}

/// Only absence identifies a photo. An explicit null or invalid name must not change its kind.
fn file_name<'de, D: serde::Deserializer<'de>>(input: D) -> Result<Option<String>, D::Error> {
    let name = String::deserialize(input)?;
    if name.len() > 255
        || name.contains(['/', '\\'])
        || name.chars().any(super::is_display_spoof_control)
        || matches!(name.trim(), "" | "." | "..")
    {
        return Err(serde::de::Error::custom("Invalid attachment name."));
    }
    Ok(Some(name))
}

/// Keep the supplied name for retry identity even if desktop file naming rules normalize it.
pub(super) struct CheckedUpload {
    pub candidate: attachments::Candidate,
    pub bytes: Vec<u8>,
    pub name: Option<String>,
}

/// Check an enlarged frame before materializing a JSON value tree. Extra bytes are reserved
/// for unescaped base64 strings, never for arbitrary arrays or other request fields.
pub(super) fn is_upload_frame(frame: &[u8]) -> bool {
    #[derive(Deserialize)]
    struct Envelope<'a> {
        op: &'a str,
        #[serde(deserialize_with = "encoded_length")]
        attachments: usize,
    }
    serde_json::from_slice::<Envelope<'_>>(frame).is_ok_and(|request| {
        request.op == "send"
            && request.attachments <= MAX_ENCODED_BYTES
            && frame.len() - request.attachments <= super::transport::MAX_REQUEST_BYTES
    })
}

/// Borrow base64 strings one at a time and stop at the count limit, even on an invalid frame.
fn encoded_length<'de, D: serde::Deserializer<'de>>(input: D) -> Result<usize, D::Error> {
    #[derive(Deserialize)]
    struct Encoded<'a> {
        bytes: &'a str,
        name: Option<serde::de::IgnoredAny>,
    }
    /// A length accumulator for the borrowed upload list.
    struct Length;
    impl<'de> serde::de::Visitor<'de> for Length {
        type Value = usize;

        fn expecting(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
            f.write_str("a list of attachment uploads")
        }

        fn visit_seq<A: serde::de::SeqAccess<'de>>(
            self,
            mut uploads: A,
        ) -> Result<usize, A::Error> {
            let mut total = 0;
            let mut decoded = 0;
            for _ in 0..attachments::MAX_ATTACHMENTS {
                let Some(upload) = uploads.next_element::<Encoded<'de>>()? else {
                    return Ok(total);
                };
                let n = upload.bytes.len();
                if n == 0 || !n.is_multiple_of(4) || n > MAX_ENCODED_FILE {
                    return Err(serde::de::Error::custom("Attachment too large."));
                }
                total += n;
                let padding = if upload.bytes.ends_with("==") {
                    2
                } else {
                    usize::from(upload.bytes.ends_with('='))
                };
                let size = n / 4 * 3 - padding;
                let limit = if upload.name.is_some() {
                    attachments::MAX_FILE_BYTES
                } else {
                    attachments::MAX_IMAGE_BYTES
                };
                if size > limit as usize {
                    return Err(serde::de::Error::custom("Attachment too large."));
                }
                decoded += size;
                if decoded > attachments::MAX_TOTAL_BYTES as usize {
                    return Err(serde::de::Error::custom("Attachments too large."));
                }
            }
            if uploads.next_element::<serde::de::IgnoredAny>()?.is_some() {
                return Err(serde::de::Error::custom("Too many attachments."));
            }
            Ok(total)
        }
    }
    input.deserialize_seq(Length)
}

/// One transfer budget covers the entire ordered list, including each attachment's base64 padding.
pub(super) fn inspect_uploads(
    uploads: Vec<Upload>,
) -> Result<Vec<CheckedUpload>, WorkbenchError> {
    if uploads.len() > attachments::MAX_ATTACHMENTS {
        return Err(WorkbenchError::Limit("Too many phone attachments.".into()));
    }
    if uploads.iter().map(|file| file.bytes.len()).sum::<usize>() > MAX_ENCODED_BYTES {
        return Err(WorkbenchError::Limit(
            "The phone attachments are too large.".into(),
        ));
    }
    let mut inspected = Vec::with_capacity(uploads.len());
    let mut total = 0;
    for (index, upload) in uploads.into_iter().enumerate() {
        let checked = upload.inspect(index + 1)?;
        total += checked.candidate.bytes;
        if total > attachments::MAX_TOTAL_BYTES {
            return Err(WorkbenchError::Limit(
                "The phone attachments exceed 32 MiB together.".into(),
            ));
        }
        inspected.push(checked);
    }
    Ok(inspected)
}

impl Upload {
    fn inspect(self, position: usize) -> Result<CheckedUpload, WorkbenchError> {
        let limit = if self.name.is_some() {
            MAX_ENCODED_FILE
        } else {
            MAX_ENCODED_IMAGE
        };
        if self.bytes.len() > limit {
            return Err(WorkbenchError::Limit(
                "The phone attachment is too large.".into(),
            ));
        }
        let bytes = base64::decode(&self.bytes, base64::STANDARD, true).ok_or_else(|| {
            WorkbenchError::InvalidInput("Invalid phone attachment encoding.".into())
        })?;
        let candidate = match &self.name {
            Some(name) => attachments::inspect(name, &bytes)?,
            None => attachments::inspect(&photo_name(&bytes, position)?, &bytes)?,
        };
        Ok(CheckedUpload {
            candidate,
            bytes,
            name: self.name,
        })
    }
}

fn photo_name(bytes: &[u8], position: usize) -> Result<String, WorkbenchError> {
    let (media_type, width, height) = attachments::image_header(bytes)
        .ok_or_else(|| WorkbenchError::InvalidInput("Unreadable phone image.".into()))?;
    let extension = match media_type {
        "image/png" => "png",
        "image/jpeg" => "jpg",
        "image/webp" => "webp",
        _ => {
            return Err(WorkbenchError::InvalidInput(
                "Unsupported phone image.".into(),
            ));
        }
    };
    check_dimensions(width, height)?;
    Ok(format!("phone-{position}.{extension}"))
}

/// Only portable images offer previews. There is no arbitrary file download endpoint.
fn previewable(item: &attachments::Attachment) -> bool {
    matches!(
        item.media_type.as_str(),
        "image/png" | "image/jpeg" | "image/webp"
    ) && item.bytes <= attachments::MAX_IMAGE_BYTES
        && item
            .width
            .zip(item.height)
            .is_some_and(|(w, h)| check_dimensions(w, h).is_ok())
}

pub(super) fn message_attachment(item: &attachments::Attachment) -> Value {
    let mut metadata = json!({"name": item.name, "bytes": item.bytes});
    if previewable(item) {
        metadata["revision"] = json!(item.digest);
    }
    metadata
}

/// A digest identifies bytes, never authority. Resolve the live message again for every chunk.
pub(super) fn read_message(
    workbench: &Workbench,
    spec: &str,
    discussion: &str,
    message_id: &str,
    revision: &str,
    offset: usize,
    cancellation: &Cancellation,
) -> Result<Value, WorkbenchError> {
    check_range(offset, Some(revision))?;
    let unavailable = || WorkbenchError::Unavailable("The message image is unavailable.".into());
    let conversation = workbench.conversation_snapshot(discussion)?.conversation;
    if conversation.specification_id.as_deref() != Some(spec) {
        return Err(unavailable());
    }
    let page = workbench.message_page_containing(discussion, message_id)?;
    let attachment = page
        .messages
        .iter()
        .find(|message| message.id == message_id)
        .and_then(|message| {
            message.attachments.iter()
                .find(|item| item.digest == revision && previewable(item))
        })
        .ok_or_else(unavailable)?;
    cancellation.check()?;
    let bytes = crate::storage::read_object(workbench.core.directory(), &attachment.digest)?;
    chunk(
        &bytes,
        &attachment.media_type,
        revision,
        offset,
        cancellation,
    )
}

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
    check_range(offset, revision)?;
    let asset = workbench.read_asset_with_limit(spec, path, MAX_BYTES as u64, cancellation)?;
    if revision.is_some_and(|expected| expected != asset.revision) {
        return Err(WorkbenchError::Unavailable(
            "The image has changed. Reopen it.".into(),
        ));
    }
    chunk(
        &asset.bytes,
        &asset.mime_type,
        &asset.revision,
        offset,
        cancellation,
    )
}

fn check_range(offset: usize, revision: Option<&str>) -> Result<(), WorkbenchError> {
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
    Ok(())
}

fn check_dimensions(width: u32, height: u32) -> Result<(), WorkbenchError> {
    if width > MAX_SIDE || height > MAX_SIDE || u64::from(width) * u64::from(height) > MAX_PIXELS {
        return Err(WorkbenchError::Limit(
            "Image dimensions exceed the phone preview limit.".into(),
        ));
    }
    Ok(())
}

fn chunk(
    data: &[u8],
    expected_type: &str,
    revision: &str,
    offset: usize,
    cancellation: &Cancellation,
) -> Result<Value, WorkbenchError> {
    let Some((media_type, width, height)) = attachments::image_header(data) else {
        return Err(WorkbenchError::InvalidInput(
            "Unreadable image header.".into(),
        ));
    };
    if media_type != expected_type || offset >= data.len() {
        return Err(WorkbenchError::InvalidInput(
            "Invalid image type or range.".into(),
        ));
    }
    check_dimensions(width, height)?;
    let end = (offset + CHUNK_BYTES).min(data.len());
    let bytes = base64::encode(&data[offset..end], base64::STANDARD, true);
    cancellation.check()?;
    Ok(json!({
        "revision": revision, "media_type": media_type, "width": width, "height": height,
        "byte_length": data.len(), "offset": offset, "bytes": bytes,
        "next_offset": (end < data.len()).then_some(end),
    }))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::phone_access::api::dispatch;
    use crate::review::test_support::ProposalFixture;

    const PNG: &str = "iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mP8z8BQDwAEhQGAhKmMIQAAAABJRU5ErkJggg==";
    const OTHER_PNG: &str = "iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAQAAAC1HAwCAAAAC0lEQVR42mNk+A8AAQUBAScY42YAAAAASUVORK5CYII=";

    #[test]
    fn phone_agent_accepts_a_photo_with_its_request() {
        use crate::agent::{ModelRef, ProviderKind};
        use crate::preferences::InlineChatDefaults;
        let fixture = ProposalFixture::new();
        let app = fixture.app();
        app.configure_agent(InlineChatDefaults {
            model: ModelRef {
                provider: ProviderKind::Fake,
                model_id: "fake-model".into(),
            },
            reasoning_effort: "standard".into(),
        })
        .unwrap();
        let request = json!({
            "op":"send", "spec":fixture.specification_id, "id":null,
            "request_id":uuid::Uuid::new_v4().to_string(), "text":"Explain this screen.",
            "mode":"explain", "attachments":[{"bytes":PNG}], "document_path":"README.md",
        });
        let receipt = dispatch(&app, request).unwrap();
        let id = receipt["id"].as_str().unwrap();
        let messages = app.list_messages(id, 0).unwrap();
        assert_eq!(messages[0].attachments[0].media_type, "image/png");
        assert_eq!(messages[0].viewer_contexts.len(), 1);
        assert_eq!(app.list_agent_runs(id).unwrap().len(), 1);
        app.stop_all_agents().unwrap();
        assert!(
            app.wait_for_agents_to_stop(std::time::Duration::from_secs(10))
                .unwrap()
        );
    }

    #[test]
    fn phone_chat_image_is_idempotent_and_readable_only_through_its_message() {
        let fixture = ProposalFixture::new();
        let app = fixture.app();
        let spec = &fixture.specification_id;
        let mut request = json!({
            "op":"send", "spec":spec, "id":null, "request_id":uuid::Uuid::new_v4().to_string(),
            "text":"Review these screens.", "mode":"chat", "attachments":[{"bytes":PNG},{"bytes":OTHER_PNG}],
        });
        let receipt = dispatch(&app, request.clone()).unwrap();
        assert_eq!(dispatch(&app, request.clone()).unwrap(), receipt);
        let id = receipt["id"].as_str().unwrap();
        let messages = app.list_messages(id, 0).unwrap();
        assert_eq!(messages.len(), 1);
        assert_eq!(messages[0].attachments.len(), 2);
        assert_eq!(messages[0].attachments[0].name, "phone-1.png");
        assert_eq!(messages[0].attachments[1].name, "phone-2.png");
        assert!(app.list_agent_runs(id).unwrap().is_empty());
        let thread = dispatch(&app, json!({"op":"thread","spec":spec,"id":id})).unwrap();
        let message = &thread["messages"][0];
        assert_eq!(message["attachments"].as_array().unwrap().len(), 2);
        let revision = &message["attachments"][0]["revision"];
        assert_eq!(revision, &messages[0].attachments[0].digest);
        let read = json!({
            "op":"message_image","spec":spec,"id":id,"message_id":message["id"],
            "offset":0,"revision":revision,
        });
        let chunk = dispatch(&app, read.clone()).unwrap();
        assert_eq!(chunk["bytes"], PNG);
        assert_eq!(chunk["media_type"], "image/png");
        let mut second = read.clone();
        second["revision"] = message["attachments"][1]["revision"].clone();
        assert_eq!(dispatch(&app, second).unwrap()["bytes"], OTHER_PNG);
        for key in ["spec", "id", "message_id", "revision"] {
            let mut changed = read.clone();
            changed[key] = json!("a".repeat(64));
            assert!(dispatch(&app, changed).is_err(), "{key}");
        }
        request["attachments"].as_array_mut().unwrap().reverse();
        assert!(matches!(
            dispatch(&app, request.clone()),
            Err(WorkbenchError::InvalidInput(_))
        ));
        request["attachments"] = json!([{"bytes":PNG},{"bytes":PNG}]);
        assert!(matches!(
            dispatch(&app, request.clone()),
            Err(WorkbenchError::InvalidInput(_))
        ));
        request["attachments"] = json!([]);
        assert!(matches!(
            dispatch(&app, request),
            Err(WorkbenchError::InvalidInput(_))
        ));

        fixture
            .database()
            .execute("UPDATE specifications SET available=0 WHERE id=?1", [spec])
            .unwrap();
        assert!(matches!(
            dispatch(&app, read),
            Err(WorkbenchError::Unavailable(_))
        ));
    }

    #[test]
    fn phone_files_preserve_order_and_retry_identity_without_offering_downloads() {
        let fixture = ProposalFixture::new();
        let app = fixture.app();
        let spec = &fixture.specification_id;
        let mut request = json!({
            "op":"send", "spec":spec, "request_id":uuid::Uuid::new_v4().to_string(),
            "text":"Compare these files.", "mode":"chat",
            "attachments":[
                {"name":"račun.txt","bytes":"aGVsbG8="},
                {"bytes":PNG},
                {"name":"račun.pdf","bytes":base64::encode(b"%PDF-1.4", base64::STANDARD, true)}
            ],
        });
        let receipt = dispatch(&app, request.clone()).unwrap();
        assert_eq!(dispatch(&app, request.clone()).unwrap(), receipt);
        let id = receipt["id"].as_str().unwrap();
        let rows = app.list_messages(id, 0).unwrap();
        assert_eq!(rows.len(), 1);
        let files = &rows[0].attachments;
        assert_eq!(files[0].media_type, "text/plain");
        assert_eq!(files[1].name, "phone-2.png");
        assert_eq!(files[2].media_type, "application/pdf");
        let data = dispatch(&app, json!({"op":"thread","spec":spec,"id":id})).unwrap();
        let posted = &data["messages"][0]["attachments"];
        assert_eq!(posted[0], json!({"name":"račun.txt","bytes":5}));
        assert_eq!(posted[1]["revision"], files[1].digest);
        assert_eq!(posted[2], json!({"name":"račun.pdf","bytes":8}));
        assert!(dispatch(&app, json!({
            "op":"message_image","spec":spec,"id":id,"message_id":rows[0].id,
            "offset":0,"revision":files[0].digest
        })).is_err());
        request["attachments"][0]["name"] = json!("other.txt");
        assert!(matches!(dispatch(&app, request.clone()), Err(WorkbenchError::InvalidInput(_))));
        request["attachments"][0]["name"] = json!("račun.txt");
        request["attachments"][0]["bytes"] = json!("YQ==");
        assert!(matches!(dispatch(&app, request), Err(WorkbenchError::InvalidInput(_))));
    }

    #[test]
    fn phone_files_reject_non_leaf_and_spoofed_names_and_use_desktop_content_checks() {
        for name in ["", "..", "folder/file", r"folder\file", "a\u{2060}b", "a\nb", &"č".repeat(128)] {
            assert!(serde_json::from_value::<Upload>(json!({"name":name, "bytes":"YQ=="})).is_err());
        }
        assert!(serde_json::from_value::<Upload>(json!({"name":null,"bytes":PNG})).is_err());
        let file: Upload = serde_json::from_value(json!({"name":"CON.txt","bytes":PNG})).unwrap();
        let checked = file.inspect(1).unwrap();
        assert_eq!(checked.candidate.name, "_CON.txt");
        assert_eq!(checked.candidate.media_type, "image/png");
        let empty = Upload { name: Some("empty".into()), bytes: String::new() };
        assert!(empty.inspect(1).is_err());
    }

    #[test]
    fn phone_file_frames_distinguish_the_last_byte_of_the_padded_size_limit() {
        let mut frame = br#"{"op":"send","attachments":[{"name":"notes","bytes":""#.to_vec();
        frame.resize(frame.len() + MAX_ENCODED_FILE, b'A');
        let last = frame.len() - 1;
        frame.extend_from_slice(br#""}]}"#);
        assert!(!is_upload_frame(&frame));
        frame[last] = b'=';
        assert!(is_upload_frame(&frame));
    }

    #[test]
    fn phone_image_upload_rejects_unsupported_corrupt_and_oversized_input() {
        for data in [
            "!",
            "YQ==",
            "aGVsbG8=",
            "R0lGODlhAQABAIAAAAAAAP///ywAAAAAAQABAAACAUwAOw==",
        ] {
            assert!(Upload { name: None, bytes: data.into() }.inspect(1).is_err());
        }
        let mut png = base64::decode(PNG, base64::STANDARD, true).unwrap();
        png[16..20].copy_from_slice(&8000u32.to_be_bytes());
        png[20..24].copy_from_slice(&8000u32.to_be_bytes());
        let huge = Upload {
            name: None,
            bytes: base64::encode(&png, base64::STANDARD, true),
        };
        assert!(matches!(huge.inspect(1), Err(WorkbenchError::Limit(_))));
        let oversized = Upload {
            name: None,
            bytes: "A".repeat(MAX_ENCODED_IMAGE + 4),
        };
        assert!(matches!(
            oversized.inspect(1),
            Err(WorkbenchError::Limit(_))
        ));
        let uploads = |count| (0..count).map(|_| Upload { name: None, bytes: PNG.into() }).collect();
        assert_eq!(inspect_uploads(uploads(10)).unwrap().len(), 10);
        assert!(matches!(
            inspect_uploads(uploads(11)),
            Err(WorkbenchError::Limit(_))
        ));
    }

    #[test]
    fn phone_larger_frames_are_only_for_attachment_bytes() {
        let large = "A".repeat(2 * super::super::transport::MAX_REQUEST_BYTES);
        let mut request = json!({"op":"send","attachments":[{"bytes":large},{"bytes":PNG}]});
        assert!(is_upload_frame(&serde_json::to_vec(&request).unwrap()));
        request["op"] = json!("pair");
        assert!(!is_upload_frame(&serde_json::to_vec(&request).unwrap()));
        request["op"] = json!("send");
        request["attachments"][0]["name"] = json!("č".repeat(32768));
        assert!(!is_upload_frame(&serde_json::to_vec(&request).unwrap()));
        request["attachments"][0]["name"] = json!("č.txt");
        assert!(is_upload_frame(&serde_json::to_vec(&request).unwrap()));
        request["text"] = json!(large);
        assert!(!is_upload_frame(&serde_json::to_vec(&request).unwrap()));
        let excessive = json!({"op":"send","attachments":vec![json!({"bytes":PNG}); 11]});
        assert!(!is_upload_frame(&serde_json::to_vec(&excessive).unwrap()));
    }

    #[test]
    fn phone_image_batch_checks_decoded_size_even_with_room_for_padding() {
        let mut frame = br#"{"op":"send","attachments":["#.to_vec();
        let mut remaining = attachments::MAX_TOTAL_BYTES as usize;
        while remaining > 0 {
            let size = remaining.min(attachments::MAX_IMAGE_BYTES as usize);
            frame.extend_from_slice(br#"{"bytes":""#);
            frame.resize(frame.len() + size.div_ceil(3) * 4, b'A');
            remaining -= size;
            if remaining != 0 {
                frame.extend_from_slice(br#""},"#);
            }
        }
        // 32 MiB has a remainder of two bytes, so the last quartet needs one '='.
        let last = frame.len() - 1;
        frame.extend_from_slice(br#""}]}"#);
        assert!(!is_upload_frame(&frame));
        frame[last] = b'=';
        assert!(is_upload_frame(&frame));
    }

    #[test]
    fn phone_reads_scoped_image_chunks_at_one_revision_and_literal_source() {
        let fixture = ProposalFixture::new();
        let app = fixture.app();
        let spec = &fixture.specification_id;
        let root = fixture.root.join("spec");
        let image_path = root.join("sample.PNG");
        let mut png = base64::decode(PNG, base64::STANDARD, true).unwrap();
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
