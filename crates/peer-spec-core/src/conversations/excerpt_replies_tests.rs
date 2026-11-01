//! Excerpt replies on drafts and messages (SPEC-033 REQ-251, REQ-252): the blank-draft rule,
//! carry-forward per revision, posting, the refused sources and limits, Edit comment and the
//! Markdown export.
use super::*;
use crate::review::test_support::ProposalFixture;

fn id() -> String {
    uuid::Uuid::new_v4().to_string()
}

/// The id of the fixture discussion's first message, the source the tests quote.
fn source(app: &Workbench, fixture: &ProposalFixture) -> String {
    app.list_messages(&fixture.conversation_id, 0).unwrap()[0]
        .id
        .clone()
}

fn reply_draft(app: &Workbench, fixture: &ProposalFixture) -> Draft {
    app.start_reply_draft(&fixture.conversation_id, &id())
        .unwrap()
}

fn excerpts(draft: &Draft) -> Vec<(&str, &str)> {
    draft
        .excerpt_replies
        .iter()
        .map(|reply| (reply.excerpt.as_str(), reply.note.as_str()))
        .collect()
}

/// An excerpt reply makes an empty live composer a saved draft; every new revision (text, an
/// attachment, a blank text) keeps it; posting stores it with the message, which may have no
/// text, and the draft's next revision starts without any. Removing the last one of a blank draft
/// clears the draft as a blank save would.
#[test]
fn excerpt_replies_carry_forward_post_with_the_message_and_leave_the_draft_empty() {
    let fixture = ProposalFixture::new();
    let app = fixture.app();
    let source = source(&app, &fixture);
    let live = reply_draft(&app, &fixture);
    let saved = app
        .add_draft_excerpt_reply(&live.id, live.revision, &source, "exact changes", "Which?")
        .unwrap();
    assert_eq!(saved.revision, live.revision + 1);
    assert_eq!(excerpts(&saved), [("exact changes", "Which?")]);
    assert!(!saved.excerpt_replies[0].source_withdrawn);
    // A blank text keeps a draft with an excerpt reply.
    let blank = app
        .save_draft(&saved.id, saved.revision, &saved.title, "  ")
        .unwrap();
    assert_eq!(excerpts(&blank), [("exact changes", "Which?")]);
    let typed = app
        .save_draft(&blank.id, blank.revision, &blank.title, "Also this")
        .unwrap();
    let attached = app
        .add_draft_attachment(&typed.id, typed.revision, "notes.txt", b"Kept notes")
        .unwrap();
    let second = app
        .add_draft_excerpt_reply(&attached.id, attached.revision, &source, "Suggest", "")
        .unwrap();
    let noted = app
        .update_draft_excerpt_reply_note(&second.id, second.revision, 1, "And this")
        .unwrap();
    assert_eq!(
        excerpts(&noted),
        [("exact changes", "Which?"), ("Suggest", "And this")]
    );
    assert_eq!(noted.attachments.len(), 1);
    let removed = app
        .remove_draft_excerpt_reply(&noted.id, noted.revision, 0)
        .unwrap();
    assert_eq!(excerpts(&removed), [("Suggest", "And this")]);
    assert!(matches!(
        app.remove_draft_excerpt_reply(&removed.id, removed.revision, 1),
        Err(WorkbenchError::NotFound(_))
    ));
    assert!(matches!(
        app.remove_draft_excerpt_reply(&removed.id, noted.revision, 0),
        Err(WorkbenchError::Conflict(_))
    ));

    let submission = app
        .submit_message(&removed.id, removed.revision, &id())
        .unwrap();
    let message = app
        .list_messages(&fixture.conversation_id, 0)
        .unwrap()
        .into_iter()
        .find(|message| message.id == submission.message_id)
        .unwrap();
    assert_eq!(message.body, "Also this");
    assert_eq!(message.excerpt_replies, removed.excerpt_replies);
    let after = app.read_draft(&removed.id).unwrap();
    assert!(after.excerpt_replies.is_empty() && after.body.is_empty());

    // A message of excerpt replies alone is sent; removing the last one of a blank draft clears it.
    let only = app
        .add_draft_excerpt_reply(
            &after.id,
            after.revision,
            &source,
            "Suggest",
            "Only a quote",
        )
        .unwrap();
    let submission = app.submit_message(&only.id, only.revision, &id()).unwrap();
    let posted = app.list_messages(&fixture.conversation_id, 0).unwrap();
    let posted = posted
        .iter()
        .find(|message| message.id == submission.message_id)
        .unwrap();
    assert_eq!(
        (posted.body.as_str(), posted.excerpt_replies.len()),
        ("", 1)
    );
    let empty = app.read_draft(&only.id).unwrap();
    let chip = app
        .add_draft_excerpt_reply(&empty.id, empty.revision, &source, "Suggest", "")
        .unwrap();
    let cleared = app
        .remove_draft_excerpt_reply(&chip.id, chip.revision, 0)
        .unwrap();
    assert!(cleared.excerpt_replies.is_empty());
    assert_eq!(app.read_draft(&chip.id).unwrap().revision, cleared.revision);
}

/// A source must be a posted message of the draft's own discussion: a message of another
/// discussion, an id that names no posted message and any source of an unposted discussion are
/// refused, and nothing is saved.
#[test]
fn excerpt_replies_refuse_sources_outside_the_posted_discussion() {
    let fixture = ProposalFixture::new();
    let app = fixture.app();
    let other_draft = app
        .start_chat_draft(
            &crate::conversations::DiscussionOwner::specification(fixture.specification_id.clone()),
            &id(),
        )
        .unwrap();
    let other_draft = app
        .save_draft(&other_draft.id, other_draft.revision, "Other", "Elsewhere")
        .unwrap();
    let other = app
        .submit_message(&other_draft.id, other_draft.revision, &id())
        .unwrap();
    let draft = reply_draft(&app, &fixture);
    for refused in [other.message_id.clone(), id()] {
        let error = app
            .add_draft_excerpt_reply(&draft.id, draft.revision, &refused, "Elsewhere", "")
            .unwrap_err();
        assert!(matches!(error, WorkbenchError::InvalidInput(_)), "{error}");
    }
    assert_eq!(app.read_draft(&draft.id).unwrap().revision, draft.revision);
    let unposted = app
        .start_chat_draft(
            &crate::conversations::DiscussionOwner::specification(fixture.specification_id.clone()),
            &id(),
        )
        .unwrap();
    let error = app
        .add_draft_excerpt_reply(
            &unposted.id,
            unposted.revision,
            &source(&app, &fixture),
            "Suggest",
            "",
        )
        .unwrap_err();
    assert!(matches!(error, WorkbenchError::InvalidInput(_)), "{error}");
}

/// An excerpt is not blank and at most 4,000 characters (counted as characters, not bytes); a
/// draft holds at most 20 excerpt replies. Both limits are typed `Limit` refusals.
#[test]
fn excerpt_replies_limit_the_excerpt_length_and_their_count() {
    let fixture = ProposalFixture::new();
    let app = fixture.app();
    let source = source(&app, &fixture);
    let draft = reply_draft(&app, &fixture);
    assert!(matches!(
        app.add_draft_excerpt_reply(&draft.id, draft.revision, &source, " \n ", ""),
        Err(WorkbenchError::InvalidInput(_))
    ));
    assert!(matches!(
        app.add_draft_excerpt_reply(&draft.id, draft.revision, &source, &"é".repeat(4_001), ""),
        Err(WorkbenchError::Limit(_))
    ));
    let mut draft = app
        .add_draft_excerpt_reply(&draft.id, draft.revision, &source, &"é".repeat(4_000), "")
        .unwrap();
    for _ in 1..MAX_EXCERPT_REPLIES {
        draft = app
            .add_draft_excerpt_reply(&draft.id, draft.revision, &source, "Suggest", "")
            .unwrap();
    }
    assert_eq!(draft.excerpt_replies.len(), MAX_EXCERPT_REPLIES);
    assert!(matches!(
        app.add_draft_excerpt_reply(&draft.id, draft.revision, &source, "Suggest", ""),
        Err(WorkbenchError::Limit(_))
    ));
}

/// A posted message's excerpt replies are immutable: Edit comment changes its text and keeps
/// them (D16). Copy complete discussion as Markdown writes each as a quote with its note before
/// the message's text.
#[test]
fn excerpt_replies_survive_edit_comment_and_precede_the_text_in_the_markdown_export() {
    let fixture = ProposalFixture::new();
    let app = fixture.app();
    let source = source(&app, &fixture);
    let draft = reply_draft(&app, &fixture);
    let draft = app
        .add_draft_excerpt_reply(
            &draft.id,
            draft.revision,
            &source,
            "exact\nchanges",
            "Which ones?",
        )
        .unwrap();
    let draft = app
        .save_draft(&draft.id, draft.revision, &draft.title, "Before")
        .unwrap();
    let posted = app
        .submit_message(&draft.id, draft.revision, &id())
        .unwrap();
    let message = |app: &Workbench| {
        app.list_messages(&fixture.conversation_id, 0)
            .unwrap()
            .into_iter()
            .find(|message| message.id == posted.message_id)
            .unwrap()
    };
    let before = message(&app);
    app.correct_message(&posted.message_id, before.version, "After")
        .unwrap();
    let after = message(&app);
    assert_eq!(after.body, "After");
    assert_eq!(after.excerpt_replies, before.excerpt_replies);

    let output = app.export_discussion(&fixture.conversation_id).unwrap();
    assert!(
        output.contains("## Comment\n\n> exact\n> changes\n\nWhich ones?\n\nAfter\n"),
        "{output}"
    );
}
