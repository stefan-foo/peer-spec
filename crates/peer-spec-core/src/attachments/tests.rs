//! Attachment validation (magic bytes, header sizes, limits, names) and persistence through
//! drafts, submission, correction, deletion and the object sweep.
use super::*;
use crate::conversations::{DiscussionOwner, Draft};
use crate::review::test_support::ProposalFixture;

fn id() -> String {
    uuid::Uuid::new_v4().to_string()
}

pub(crate) fn png(width: u32, height: u32) -> Vec<u8> {
    let mut bytes = b"\x89PNG\r\n\x1a\n\0\0\0\x0dIHDR".to_vec();
    bytes.extend(width.to_be_bytes());
    bytes.extend(height.to_be_bytes());
    bytes.extend([8, 6, 0, 0, 0, 0x12, 0x34, 0x56, 0x78]);
    bytes
}

fn gif(width: u16, height: u16) -> Vec<u8> {
    let mut bytes = b"GIF89a".to_vec();
    bytes.extend(width.to_le_bytes());
    bytes.extend(height.to_le_bytes());
    bytes.extend([0, 0, 0, b';']);
    bytes
}

fn jpeg(width: u16, height: u16) -> Vec<u8> {
    let mut bytes = vec![0xff, 0xd8, 0xff, 0xe0, 0x00, 0x10];
    bytes.extend(b"JFIF\0\x01\x01\0\0\x01\0\x01\0\0");
    // Fill bytes before the frame header are allowed.
    bytes.extend([0xff, 0xff, 0xc0, 0x00, 0x11, 0x08]);
    bytes.extend(height.to_be_bytes());
    bytes.extend(width.to_be_bytes());
    bytes.extend([3, 1, 0x22, 0, 2, 0x11, 1, 3, 0x11, 1, 0xff, 0xd9]);
    bytes
}

fn webp(chunk: &[u8; 4], payload: &[u8]) -> Vec<u8> {
    let mut bytes = b"RIFF".to_vec();
    bytes.extend(((payload.len() + 12) as u32).to_le_bytes());
    bytes.extend(b"WEBP");
    bytes.extend(chunk);
    bytes.extend((payload.len() as u32).to_le_bytes());
    bytes.extend(payload);
    bytes
}

fn webp_lossy(width: u16, height: u16) -> Vec<u8> {
    let mut payload = vec![0x10, 0x02, 0x00, 0x9d, 0x01, 0x2a];
    payload.extend(width.to_le_bytes());
    payload.extend(height.to_le_bytes());
    webp(b"VP8 ", &payload)
}

fn webp_lossless(width: u32, height: u32) -> Vec<u8> {
    let bits = (width - 1) | (height - 1) << 14;
    let mut payload = vec![0x2f];
    payload.extend(bits.to_le_bytes());
    webp(b"VP8L", &payload)
}

fn webp_extended(width: u32, height: u32) -> Vec<u8> {
    let mut payload = vec![0, 0, 0, 0];
    payload.extend(&(width - 1).to_le_bytes()[..3]);
    payload.extend(&(height - 1).to_le_bytes()[..3]);
    webp(b"VP8X", &payload)
}

fn kind(name: &str, bytes: &[u8]) -> (&'static str, Option<(u32, u32)>) {
    let candidate = inspect(name, bytes).unwrap();
    (candidate.media_type, candidate.size)
}

#[test]
fn images_are_recognised_by_magic_bytes_with_their_header_size() {
    // The name never decides the type.
    assert_eq!(
        kind("photo.txt", &png(640, 480)),
        ("image/png", Some((640, 480)))
    );
    assert_eq!(kind("a.gif", &gif(32, 16)), ("image/gif", Some((32, 16))));
    assert_eq!(
        kind("a.png", &jpeg(1920, 1080)),
        ("image/jpeg", Some((1920, 1080)))
    );
    assert_eq!(
        kind("a", &webp_lossy(300, 200)),
        ("image/webp", Some((300, 200)))
    );
    assert_eq!(
        kind("a", &webp_lossless(5000, 4000)),
        ("image/webp", Some((5000, 4000)))
    );
    assert_eq!(
        kind("a", &webp_extended(8000, 1)),
        ("image/webp", Some((8000, 1)))
    );
    assert_eq!(kind("notes.png", b"# Notes\n"), ("text/plain", None));
    assert_eq!(
        kind("doc", b"%PDF-1.7\n\xff\xfe"),
        ("application/pdf", None)
    );
    assert_eq!(
        kind("data.bin", &[0, 1, 2, 0xff]),
        ("application/octet-stream", None)
    );
}

#[test]
fn damaged_and_empty_files_are_refused() {
    let mut truncated = png(10, 10);
    truncated.truncate(20);
    let mut zero = png(10, 10);
    zero[16..20].copy_from_slice(&0u32.to_be_bytes());
    let scan_first = vec![0xff, 0xd8, 0xff, 0xda, 0x00, 0x02, 0xff, 0xd9];
    for bytes in [
        truncated,
        zero,
        scan_first,
        webp(b"VP8 ", &[0; 10]),
        Vec::new(),
    ] {
        let error = inspect("image.png", &bytes).unwrap_err();
        assert!(matches!(error, WorkbenchError::InvalidInput(_)), "{error}");
    }
}

#[test]
fn size_limits_are_typed_limit_refusals() {
    let error = inspect("wide.png", &png(MAX_IMAGE_SIDE + 1, 10)).unwrap_err();
    assert!(matches!(error, WorkbenchError::Limit(_)), "{error}");
    assert!(inspect("edge.png", &png(MAX_IMAGE_SIDE, MAX_IMAGE_SIDE)).is_ok());
    let mut large = png(100, 100);
    large.resize(MAX_IMAGE_BYTES as usize + 1, 0);
    let error = inspect("large.png", &large).unwrap_err();
    assert!(matches!(error, WorkbenchError::Limit(_)), "{error}");
    large.truncate(MAX_IMAGE_BYTES as usize);
    assert!(inspect("large.png", &large).is_ok());
    let file = vec![b'a'; MAX_FILE_BYTES as usize + 1];
    let error = inspect("big.log", &file).unwrap_err();
    assert!(matches!(error, WorkbenchError::Limit(_)), "{error}");
    assert!(inspect("big.log", &file[1..]).is_ok());
}

#[test]
fn names_are_sanitized_for_display_and_as_file_names() {
    let named = |name: &str| inspect(name, b"x").map(|candidate| candidate.name);
    assert_eq!(named("C:\\Users\\me\\report.pdf").unwrap(), "report.pdf");
    assert_eq!(named("../../etc/passwd").unwrap(), "passwd");
    assert_eq!(named("a<b>:c\"d|e?f*.txt").unwrap(), "a_b__c_d_e_f_.txt");
    assert_eq!(named("tab\there\u{7}.md").unwrap(), "tab_here_.md");
    // An invisible right-to-left override cannot disguise the extension.
    assert_eq!(named("invoice\u{202e}gpj.exe").unwrap(), "invoice_gpj.exe");
    assert_eq!(named("  notes.txt. . ").unwrap(), "notes.txt");
    assert_eq!(named(".gitignore").unwrap(), ".gitignore");
    assert_eq!(named("CON.txt").unwrap(), "_CON.txt");
    assert_eq!(named("com1").unwrap(), "_com1");
    assert_eq!(named("console.txt").unwrap(), "console.txt");
    let long = format!("{}.png", "é".repeat(200));
    let shortened = named(&long).unwrap();
    assert!(
        shortened.len() <= 255 && shortened.ends_with("é.png"),
        "{shortened}"
    );
    for nothing in ["", "   ", "..", "dir/", "folder\\. "] {
        let error = named(nothing).unwrap_err();
        assert!(
            matches!(error, WorkbenchError::InvalidInput(_)),
            "{nothing:?}: {error}"
        );
    }
}

fn chat_draft(app: &Workbench, fixture: &ProposalFixture) -> Draft {
    app.start_chat_draft(
        &DiscussionOwner::specification(&fixture.specification_id),
        &id(),
    )
    .unwrap()
}

fn attachment_rows(fixture: &ProposalFixture) -> i64 {
    fixture
        .database()
        .query_row("SELECT COUNT(*) FROM attachments", [], |r| r.get(0))
        .unwrap()
}

#[test]
fn a_live_composer_becomes_a_saved_draft_whose_revisions_keep_their_attachments() {
    let fixture = ProposalFixture::new();
    let app = fixture.app();
    let live = chat_draft(&app, &fixture);
    let first = app
        .add_draft_attachment(&live.id, live.revision, "image.png", &png(800, 600))
        .unwrap();
    assert_eq!(first.revision, live.revision + 1);
    assert_eq!(first.body, "");
    assert_eq!(first.attachments.len(), 1);
    let image = &first.attachments[0];
    assert_eq!(
        (
            image.name.as_str(),
            image.media_type.as_str(),
            image.width,
            image.height
        ),
        ("image.png", "image/png", Some(800), Some(600))
    );
    assert_eq!(image.digest, crate::files::digest(&png(800, 600)));
    assert!(image.is_image());
    assert!(
        crate::storage::object_path(&fixture.root.join("state"), &image.digest)
            .unwrap()
            .is_file()
    );
    let error = app
        .add_draft_attachment(&live.id, live.revision, "late.txt", b"late")
        .unwrap_err();
    assert!(matches!(error, WorkbenchError::Conflict(_)), "{error}");

    let second = app
        .add_draft_attachment(&first.id, first.revision, "notes.md", b"# Notes")
        .unwrap();
    let typed = app
        .save_draft(&second.id, second.revision, "Discussion", "See these")
        .unwrap();
    assert_eq!(typed.attachments, second.attachments);
    // Blank text keeps a draft that still has attachments, after a restart too.
    let blank = app
        .save_draft(&typed.id, typed.revision, "Discussion", "")
        .unwrap();
    assert_eq!(blank.attachments.len(), 2);
    drop(app);
    let app = fixture.app();
    assert_eq!(app.read_draft(&blank.id).unwrap(), blank);

    let removed = app
        .remove_draft_attachment(&blank.id, blank.revision, &blank.attachments[0].id)
        .unwrap();
    assert_eq!(removed.attachments, blank.attachments[1..]);
    // The remaining attachment moved to the first place, so the next one lands after it.
    let appended = app
        .add_draft_attachment(&removed.id, removed.revision, "third.txt", b"third")
        .unwrap();
    assert_eq!(
        appended
            .attachments
            .iter()
            .map(|item| item.name.as_str())
            .collect::<Vec<_>>(),
        [blank.attachments[1].name.as_str(), "third.txt"]
    );
    let removed = app
        .remove_draft_attachment(&appended.id, appended.revision, &appended.attachments[1].id)
        .unwrap();
    assert_eq!(removed.attachments, blank.attachments[1..]);
    let error = app
        .remove_draft_attachment(&removed.id, removed.revision, &blank.attachments[0].id)
        .unwrap_err();
    assert!(matches!(error, WorkbenchError::NotFound(_)), "{error}");
    // Removing the last one from blank text clears the draft as a blank save does.
    let cleared = app
        .remove_draft_attachment(&removed.id, removed.revision, &removed.attachments[0].id)
        .unwrap();
    assert!(cleared.attachments.is_empty());
    assert_eq!(app.read_draft(&cleared.id).unwrap(), cleared);
    let saved: i64 = fixture
        .database()
        .query_row(
            "SELECT COUNT(*) FROM drafts WHERE id=?1",
            [&cleared.id],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(saved, 0, "an empty unposted draft is not kept");
    assert_eq!(
        attachment_rows(&fixture),
        0,
        "records go with their last link"
    );
}

#[test]
fn a_draft_holds_at_most_ten_attachments() {
    let fixture = ProposalFixture::new();
    let app = fixture.app();
    let mut draft = chat_draft(&app, &fixture);
    for index in 0..MAX_ATTACHMENTS {
        draft = app
            .add_draft_attachment(&draft.id, draft.revision, &format!("{index}.txt"), b"x")
            .unwrap();
    }
    let error = app
        .add_draft_attachment(&draft.id, draft.revision, "eleventh.txt", b"x")
        .unwrap_err();
    assert!(matches!(error, WorkbenchError::Limit(_)), "{error}");
    assert_eq!(
        app.read_draft(&draft.id).unwrap(),
        draft,
        "a refusal keeps the draft"
    );
}

#[test]
fn a_draft_holds_at_most_32_mb_of_attachments() {
    let fixture = ProposalFixture::new();
    let app = fixture.app();
    let mut draft = chat_draft(&app, &fixture);
    let file = vec![b'a'; 17 * 1024 * 1024];
    draft = app
        .add_draft_attachment(&draft.id, draft.revision, "one.log", &file)
        .unwrap();
    let error = app
        .add_draft_attachment(&draft.id, draft.revision, "two.log", &file[1..])
        .unwrap_err();
    assert!(matches!(error, WorkbenchError::Limit(_)), "{error}");
}

#[test]
fn submission_posts_the_revisions_attachments_and_corrections_keep_them() {
    let fixture = ProposalFixture::new();
    let app = fixture.app();
    let draft = app
        .start_reply_draft(&fixture.conversation_id, &id())
        .unwrap();
    let draft = app
        .add_draft_attachment(&draft.id, draft.revision, "screen.png", &png(1200, 800))
        .unwrap();
    let draft = app
        .add_draft_attachment(&draft.id, draft.revision, "log.txt", b"line 1\nline 2\n")
        .unwrap();
    let draft = app
        .save_draft(&draft.id, draft.revision, &draft.title, "What failed here?")
        .unwrap();
    let submission = app
        .submit_message(&draft.id, draft.revision, &id())
        .unwrap();
    let posted = app
        .list_messages(&fixture.conversation_id, 0)
        .unwrap()
        .into_iter()
        .find(|message| message.id == submission.message_id)
        .unwrap();
    assert_eq!(posted.attachments, draft.attachments);
    let cleared = app.read_draft(&draft.id).unwrap();
    assert_eq!((cleared.body.as_str(), cleared.attachments.len()), ("", 0));

    let corrected = app
        .correct_message(&posted.id, posted.version, "What failed in this run?")
        .unwrap();
    assert_eq!(corrected.attachments, posted.attachments);
    let history = app.message_history(&posted.id, 0).unwrap();
    assert!(
        history
            .iter()
            .all(|version| version.attachments == posted.attachments)
    );

    let served = app
        .attachment_object(&posted.attachments[0].digest)
        .unwrap();
    assert_eq!(served.media_type, "image/png");
    assert_eq!(served.name, posted.attachments[0].name);
    assert_eq!(std::fs::read(&served.path).unwrap(), png(1200, 800));
    let error = app
        .attachment_object(&crate::files::digest(b"never attached"))
        .unwrap_err();
    assert!(matches!(error, WorkbenchError::NotFound(_)), "{error}");
    let error = app.attachment_object("../objects").unwrap_err();
    assert!(matches!(error, WorkbenchError::InvalidInput(_)), "{error}");
}

#[test]
fn deleting_the_discussion_removes_its_attachments_and_the_sweep_their_objects() {
    let fixture = ProposalFixture::new();
    let app = fixture.app();
    let reply = app
        .start_reply_draft(&fixture.conversation_id, &id())
        .unwrap();
    let reply = app
        .add_draft_attachment(&reply.id, reply.revision, "posted.png", &png(10, 10))
        .unwrap();
    let reply = app
        .save_draft(
            &reply.id,
            reply.revision,
            &reply.title,
            "Posted with an image",
        )
        .unwrap();
    app.submit_message(&reply.id, reply.revision, &id())
        .unwrap();
    // A pending attachment of the discussion's reply draft, and a superseded revision's.
    let pending = app.read_draft(&reply.id).unwrap();
    let pending = app
        .add_draft_attachment(&pending.id, pending.revision, "removed.txt", b"removed")
        .unwrap();
    let pending = app
        .add_draft_attachment(&pending.id, pending.revision, "kept.txt", b"kept")
        .unwrap();
    let pending = app
        .remove_draft_attachment(&pending.id, pending.revision, &pending.attachments[0].id)
        .unwrap();
    // Another discussion's draft keeps its own.
    let other = chat_draft(&app, &fixture);
    let other = app
        .add_draft_attachment(&other.id, other.revision, "other.txt", b"other")
        .unwrap();
    let data = fixture.root.join("state");
    let exists = |bytes: &[u8]| {
        crate::storage::object_path(&data, &crate::files::digest(bytes))
            .unwrap()
            .is_file()
    };
    app.clear_storage(&crate::Cancellation::new(), std::time::Duration::ZERO)
        .unwrap();
    assert!(exists(&png(10, 10)) && exists(b"kept") && exists(b"other"));
    assert!(
        !exists(b"removed"),
        "a superseded revision protects nothing"
    );
    assert_eq!(app.read_draft(&pending.id).unwrap().attachments.len(), 1);

    let preview = app
        .preview_discussion_deletion(&fixture.conversation_id)
        .unwrap();
    app.delete_discussion(&fixture.conversation_id, &preview.revision_token)
        .unwrap();
    let links: i64 = fixture
        .database()
        .query_row(
            "SELECT (SELECT COUNT(*) FROM message_attachments)
                  + (SELECT COUNT(*) FROM draft_attachments WHERE draft_id=?1)",
            [&pending.id],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(links, 0);
    assert_eq!(
        attachment_rows(&fixture),
        1,
        "only the other draft's record is left"
    );
    let error = app
        .attachment_object(&crate::files::digest(&png(10, 10)))
        .unwrap_err();
    assert!(matches!(error, WorkbenchError::NotFound(_)), "{error}");
    app.clear_storage(&crate::Cancellation::new(), std::time::Duration::ZERO)
        .unwrap();
    assert!(!exists(&png(10, 10)) && !exists(b"kept"));
    assert!(exists(b"other"));
    assert_eq!(app.read_draft(&other.id).unwrap(), other);
}
