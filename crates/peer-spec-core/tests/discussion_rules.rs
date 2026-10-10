//! Discussion lists, message authors, editable messages and transcript pages (REQ-047.1, 047.3,
//! SCN-215): the rules that used to live in the native discussion navigator and conversation
//! session, checked against real SQLite state through the public core API.
use peer_spec_core::conversations::{
    Actor, Conversation, DISCUSSION_PAGE_SIZE, DiscussionCursor, DiscussionFilter, DiscussionPage,
    DiscussionScope, DiscussionSort, MESSAGE_PAGE_SIZE,
};
use peer_spec_core::{Workbench, WorkbenchError};
use std::path::PathBuf;

struct Fixture {
    root: PathBuf,
    specification_id: String,
}
impl Fixture {
    fn new() -> Self {
        let root =
            std::env::temp_dir().join(format!("peer-spec-discussions-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(root.join("spec")).unwrap();
        std::fs::write(root.join("spec/README.md"), "# Unchanged\n").unwrap();
        let app = Workbench::new(root.join("state").to_str().unwrap()).unwrap();
        let spec = app
            .open_specification(root.join("spec").to_str().unwrap())
            .unwrap();
        Self {
            root,
            specification_id: spec.id,
        }
    }
    fn app(&self) -> Workbench {
        Workbench::new(self.root.join("state").to_str().unwrap()).unwrap()
    }
    fn database(&self) -> rusqlite::Connection {
        rusqlite::Connection::open(self.root.join("state/workbench.sqlite")).unwrap()
    }
}
impl Drop for Fixture {
    fn drop(&mut self) {
        std::fs::remove_dir_all(&self.root).unwrap();
    }
}
fn id() -> String {
    uuid::Uuid::new_v4().to_string()
}

/// Posts a new global discussion and returns its conversation identity.
fn post_global(app: &Workbench, fixture: &Fixture, title: &str, body: &str) -> String {
    let draft = app
        .start_chat_draft(
            &peer_spec_core::conversations::DiscussionOwner::specification(
                &fixture.specification_id,
            ),
            &id(),
        )
        .unwrap();
    let draft = app
        .save_draft(&draft.id, draft.revision, title, body)
        .unwrap();
    app.submit_message(&draft.id, draft.revision, &id())
        .unwrap()
        .conversation_id
}

/// Posts a reply on an existing discussion and returns the new message identity.
fn reply(app: &Workbench, conversation_id: &str, body: &str) -> String {
    let draft = app.start_reply_draft(conversation_id, &id()).unwrap();
    let draft = app
        .save_draft(&draft.id, draft.revision, &draft.title, body)
        .unwrap();
    app.submit_message(&draft.id, draft.revision, &id())
        .unwrap();
    app.latest_human_message(conversation_id)
        .unwrap()
        .unwrap()
        .id
}

/// Appends a provider message the way a completed turn records it.
fn insert_agent_message(fixture: &Fixture, conversation_id: &str, model: &str) -> String {
    let message_id = id();
    let actor = format!("codex:{model}");
    let database = fixture.database();
    database
        .execute(
            "INSERT INTO messages(id,conversation_id,version,actor) VALUES(?1,?2,1,?3)",
            rusqlite::params![message_id, conversation_id, actor],
        )
        .unwrap();
    database
        .execute(
            "INSERT INTO message_versions(message_id,version,body,actor) VALUES(?1,1,'Agent reply',?2)",
            rusqlite::params![message_id, actor],
        )
        .unwrap();
    database
        .execute(
            "UPDATE conversations SET message_version=message_version+1 WHERE id=?1",
            [conversation_id],
        )
        .unwrap();
    message_id
}

fn insert_run(fixture: &Fixture, conversation_id: &str, status: &str, captured: i64) -> String {
    let run_id = id();
    fixture
        .database()
        .execute(
            "INSERT INTO agent_runs(id,conversation_id,snapshot) VALUES(?1,?2,?3)",
            rusqlite::params![
                run_id,
                conversation_id,
                format!(r#"{{"status":"{status}","captured_message_version":{captured}}}"#)
            ],
        )
        .unwrap();
    run_id
}

fn pages(
    app: &Workbench,
    specification_id: &str,
    scope: DiscussionScope,
    filter: DiscussionFilter,
    sort: DiscussionSort,
) -> Vec<DiscussionPage> {
    let mut result: Vec<DiscussionPage> = Vec::new();
    let mut cursor: Option<DiscussionCursor> = None;
    loop {
        let page = app
            .discussion_summaries(
                specification_id,
                scope.into(),
                filter,
                sort,
                cursor.as_ref(),
            )
            .unwrap();
        assert_eq!(page.has_more, page.next_cursor.is_some());
        cursor = page.next_cursor.clone();
        result.push(page);
        if cursor.is_none() {
            return result;
        }
    }
}

fn ids(pages: &[DiscussionPage]) -> Vec<String> {
    pages
        .iter()
        .flat_map(|page| page.items.iter().map(|item| item.id.clone()))
        .collect()
}

/// Every conversation of the specification in one scope, read through the older creation-order pager.
fn all_conversations(
    app: &Workbench,
    fixture: &Fixture,
    scope: DiscussionScope,
) -> Vec<Conversation> {
    let mut result: Vec<Conversation> = Vec::new();
    loop {
        let after = result.last().map_or(0, |conversation| conversation.ordinal);
        let page = app
            .list_discussions(&fixture.specification_id, scope, after)
            .unwrap();
        if page.is_empty() {
            return result;
        }
        result.extend(page);
    }
}

#[test]
fn the_authors_own_posts_and_corrections_are_read_but_never_hide_agent_replies() {
    let fixture = Fixture::new();
    let app = fixture.app();
    let unread = |id: &str| {
        let conversation = app.read_conversation(id).unwrap();
        conversation.message_version > conversation.read_message_version
    };

    let conversation = post_global(&app, &fixture, "Own posts", "First");
    assert!(!unread(&conversation), "a first post is read by its author");
    let second = reply(&app, &conversation, "Second");
    assert!(!unread(&conversation), "a reply is read by its author");
    app.correct_message(&second, 1, "Second, corrected")
        .unwrap();
    assert!(!unread(&conversation), "a correction is read by its author");

    // An agent reply the author has not seen stays unread through their next post.
    insert_agent_message(&fixture, &conversation, "gpt-test");
    assert!(unread(&conversation));
    reply(&app, &conversation, "Third");
    assert!(unread(&conversation));
    let summary = app.read_conversation(&conversation).unwrap();
    app.mark_conversation_read(&conversation, summary.message_version)
        .unwrap();
    assert!(!unread(&conversation));
}

#[test]
fn summaries_sort_filter_and_report_unread_across_pages() {
    let fixture = Fixture::new();
    let app = fixture.app();
    // More discussions than two pages; the oldest ones are the ones read and resolved below.
    let count = DISCUSSION_PAGE_SIZE + 8;
    let conversations: Vec<String> = (0..count)
        .map(|index| {
            post_global(
                &app,
                &fixture,
                &format!("Thread {index}"),
                &format!("Body {index}"),
            )
        })
        .collect();
    // The author's own post is already read; the others have an agent reply nobody has seen.
    for id in &conversations[..3] {
        let conversation = app.read_conversation(id).unwrap();
        assert_eq!(
            conversation.read_message_version,
            conversation.message_version
        );
    }
    for id in &conversations[3..] {
        insert_agent_message(&fixture, id, "gpt-test");
    }
    for id in &conversations[3..7] {
        let conversation = app.read_conversation(id).unwrap();
        app.set_conversation_resolved(
            id,
            conversation.message_version,
            conversation.resolution_version,
            true,
        )
        .unwrap();
    }
    // An agent reply to the oldest discussion makes it the most recently active one, and unread.
    insert_agent_message(&fixture, &conversations[0], "gpt-test");

    let model = all_conversations(&app, &fixture, DiscussionScope::Global);
    assert_eq!(model.len(), count);

    // Latest activity: newest committed message first; every discussion exactly once.
    let latest = pages(
        &app,
        &fixture.specification_id,
        DiscussionScope::Global,
        DiscussionFilter::All,
        DiscussionSort::LatestActivity,
    );
    assert_eq!(latest.len(), 2);
    assert_eq!(latest[0].items.len(), DISCUSSION_PAGE_SIZE);
    assert!(latest[0].has_more);
    assert!(!latest[1].has_more);
    assert_eq!(latest[1].items.len(), count - DISCUSSION_PAGE_SIZE);
    let mut expected = model.clone();
    expected.sort_by_key(|conversation| {
        std::cmp::Reverse((conversation.latest_message_ordinal, conversation.ordinal))
    });
    assert_eq!(
        ids(&latest),
        expected.iter().map(|c| c.id.clone()).collect::<Vec<_>>()
    );
    assert_eq!(latest[0].items[0].id, conversations[0]);

    // Creation orders ignore activity.
    let newest = pages(
        &app,
        &fixture.specification_id,
        DiscussionScope::Global,
        DiscussionFilter::All,
        DiscussionSort::NewestCreated,
    );
    assert_eq!(
        ids(&newest),
        conversations.iter().rev().cloned().collect::<Vec<_>>()
    );
    let oldest = pages(
        &app,
        &fixture.specification_id,
        DiscussionScope::Global,
        DiscussionFilter::All,
        DiscussionSort::OldestCreated,
    );
    assert_eq!(ids(&oldest), conversations);

    // Unread state is the core's, on every item and as a filter that pages like the rest.
    for summary in latest.iter().flat_map(|page| &page.items) {
        assert_eq!(
            summary.is_unread,
            summary.message_version > summary.read_message_version
        );
    }
    let unread = pages(
        &app,
        &fixture.specification_id,
        DiscussionScope::Global,
        DiscussionFilter::Unread,
        DiscussionSort::LatestActivity,
    );
    let expected_unread: Vec<String> = expected
        .iter()
        .filter(|c| c.message_version > c.read_message_version)
        .map(|c| c.id.clone())
        .collect();
    assert_eq!(expected_unread.len(), count - 2);
    assert_eq!(unread.len(), 2);
    assert_eq!(ids(&unread), expected_unread);
    assert!(unread.iter().flat_map(|p| &p.items).all(|s| s.is_unread));

    // Open and Resolved partition the discussions by the resolved flag.
    let open = pages(
        &app,
        &fixture.specification_id,
        DiscussionScope::Global,
        DiscussionFilter::Open,
        DiscussionSort::OldestCreated,
    );
    let resolved = pages(
        &app,
        &fixture.specification_id,
        DiscussionScope::Global,
        DiscussionFilter::Resolved,
        DiscussionSort::OldestCreated,
    );
    assert_eq!(ids(&open).len(), count - 4);
    assert_eq!(ids(&resolved), conversations[3..7].to_vec());
    assert_eq!(open.len(), 2);

    // Inline discussions are a different scope and never appear here.
    assert!(
        pages(
            &app,
            &fixture.specification_id,
            DiscussionScope::Inline,
            DiscussionFilter::All,
            DiscussionSort::LatestActivity
        )[0]
        .items
        .is_empty()
    );
}

#[test]
fn cursors_stay_valid_while_discussions_change_and_reject_other_orders() {
    let fixture = Fixture::new();
    let app = fixture.app();
    let count = DISCUSSION_PAGE_SIZE + 5;
    let conversations: Vec<String> = (0..count)
        .map(|index| post_global(&app, &fixture, &format!("Thread {index}"), "Body"))
        .collect();
    let first = app
        .discussion_summaries(
            &fixture.specification_id,
            DiscussionScope::Global.into(),
            DiscussionFilter::All,
            DiscussionSort::LatestActivity,
            None,
        )
        .unwrap();
    let cursor = first.next_cursor.clone().unwrap();
    let on_first_page: Vec<&str> = first.items.iter().map(|s| s.id.as_str()).collect();
    // The oldest discussion lies behind the cursor; a reply moves it to the front of the order.
    let moved = &conversations[0];
    assert!(!on_first_page.contains(&moved.as_str()));
    reply(&app, moved, "Moves to the front");
    let second = app
        .discussion_summaries(
            &fixture.specification_id,
            DiscussionScope::Global.into(),
            DiscussionFilter::All,
            DiscussionSort::LatestActivity,
            Some(&cursor),
        )
        .unwrap();
    // Nothing is repeated and nothing behind the cursor except the moved item is skipped.
    assert_eq!(second.items.len(), 4);
    assert!(second.items.iter().all(|s| &s.id != moved));
    assert!(
        second
            .items
            .iter()
            .all(|s| !on_first_page.contains(&s.id.as_str()))
    );
    assert!(!second.has_more);

    // A cursor belongs to its sort order and must come from the core.
    assert!(matches!(
        app.discussion_summaries(
            &fixture.specification_id,
            DiscussionScope::Global.into(),
            DiscussionFilter::All,
            DiscussionSort::NewestCreated,
            Some(&cursor)
        ),
        Err(WorkbenchError::InvalidInput(_))
    ));
    assert!(matches!(
        app.discussion_summaries(
            &fixture.specification_id,
            DiscussionScope::Global.into(),
            DiscussionFilter::All,
            DiscussionSort::LatestActivity,
            Some(&DiscussionCursor::new("not a cursor".into()))
        ),
        Err(WorkbenchError::InvalidInput(_))
    ));
}

#[test]
fn unattached_filter_lists_inline_discussions_without_a_verified_location() {
    use peer_spec_core::anchors::Utf16Range;
    let fixture = Fixture::new();
    let app = fixture.app();
    let source = app
        .read_document(&fixture.specification_id, "README.md")
        .unwrap();
    let draft = app
        .start_discussion_draft(
            &fixture.specification_id,
            &id(),
            "README.md",
            &source.revision,
            Utf16Range::new(0, 5),
        )
        .unwrap();
    let draft = app
        .save_draft(&draft.id, draft.revision, "Heading", "Check this heading.")
        .unwrap();
    let inline = app
        .submit_message(&draft.id, draft.revision, &id())
        .unwrap()
        .conversation_id;
    post_global(&app, &fixture, "Global", "Not anchored");
    let unattached = |app: &Workbench, scope| {
        pages(
            app,
            &fixture.specification_id,
            scope,
            DiscussionFilter::Unattached,
            DiscussionSort::LatestActivity,
        )
    };

    // The passage is still where it was, and a global discussion has no passage at all.
    assert!(ids(&unattached(&app, DiscussionScope::Inline)).is_empty());
    assert!(ids(&unattached(&app, DiscussionScope::Global)).is_empty());

    // Replacing the passage's file content leaves the retained evidence without a location.
    std::fs::write(
        fixture.root.join("spec/README.md"),
        "Entirely different text\n",
    )
    .unwrap();
    assert_eq!(
        ids(&unattached(&app, DiscussionScope::Inline)),
        vec![inline.clone()]
    );
    assert!(ids(&unattached(&app, DiscussionScope::Global)).is_empty());
    let inline_all = pages(
        &app,
        &fixture.specification_id,
        DiscussionScope::Inline,
        DiscussionFilter::All,
        DiscussionSort::LatestActivity,
    );
    assert_eq!(ids(&inline_all), [inline]);
}

#[test]
fn message_authors_are_typed_from_stored_values() {
    let fixture = Fixture::new();
    let app = fixture.app();
    let conversation = post_global(&app, &fixture, "Authors", "Human words");
    let agent_message = insert_agent_message(&fixture, &conversation, "gpt-test");
    let messages = app.list_messages(&conversation, 0).unwrap();
    assert_eq!(messages.len(), 2);
    assert_eq!(messages[0].actor, "local-human");
    assert_eq!(messages[0].author, Actor::LocalHuman);
    assert_eq!(messages[1].id, agent_message);
    assert_eq!(messages[1].actor, "codex:gpt-test");
    assert_eq!(
        messages[1].author,
        Actor::Provider {
            provider: "codex".into(),
            model: "gpt-test".into()
        }
    );
    assert!(messages[0].author.is_local_human());
    assert!(!messages[1].author.is_local_human());
}

#[test]
fn editable_message_is_the_newest_human_message_before_any_capture() {
    let fixture = Fixture::new();
    let app = fixture.app();
    let conversation = post_global(&app, &fixture, "Editable", "First");
    let first = app.latest_human_message(&conversation).unwrap().unwrap();
    let editable = |app: &Workbench| {
        app.conversation_snapshot(&conversation)
            .unwrap()
            .editable_message_id
    };
    assert_eq!(editable(&app), Some(first.id.clone()));

    // A run that captured this message version, whatever its state, closes the correction window.
    insert_run(&fixture, &conversation, "Completed", 1);
    assert_eq!(editable(&app), None);

    // A newer human message is editable again: the run captured only the earlier version.
    let second = reply(&app, &conversation, "Second");
    let snapshot = app.conversation_snapshot(&conversation).unwrap();
    assert_eq!(snapshot.conversation.message_version, 2);
    assert_eq!(snapshot.editable_message_id, Some(second.clone()));

    // An active turn blocks it until the turn settles; a settled earlier capture does not.
    let active = insert_run(&fixture, &conversation, "Running", 2);
    assert_eq!(editable(&app), None);
    fixture
        .database()
        .execute(
            "UPDATE agent_runs SET snapshot=?2 WHERE id=?1",
            rusqlite::params![
                active,
                r#"{"status":"Stopped","captured_message_version":0}"#
            ],
        )
        .unwrap();
    assert_eq!(editable(&app), Some(second.clone()));

    // A provider reply after the message ends the window: only the newest message may be edited.
    insert_agent_message(&fixture, &conversation, "gpt-test");
    assert_eq!(editable(&app), None);
}

#[test]
fn single_worker_turns_do_not_block_the_editable_message() {
    let fixture = Fixture::new();
    let app = fixture.app();
    let conversation = post_global(&app, &fixture, "Worker", "First");
    // A worker run (a Single worker job) that captured an older version and still runs.
    let second = reply(&app, &conversation, "Second");
    let worker = insert_run(&fixture, &conversation, "Running", 0);
    assert_eq!(
        app.conversation_snapshot(&conversation)
            .unwrap()
            .editable_message_id,
        None
    );
    fixture
        .database()
        .execute(
            "INSERT INTO editing_jobs(id,specification_id,conversation_id,mode,generation,ordinal,input,digest)
             VALUES(?1,?2,?3,'SingleWorker',1,1,'{}','digest')",
            rusqlite::params![worker, fixture.specification_id, conversation],
        )
        .unwrap();
    assert_eq!(
        app.conversation_snapshot(&conversation)
            .unwrap()
            .editable_message_id,
        Some(second)
    );
}

#[test]
fn transcript_pages_follow_posting_instead_of_resetting_to_the_first_page() {
    let fixture = Fixture::new();
    let app = fixture.app();
    let conversation = post_global(&app, &fixture, "Paged", "Message 0");
    let single = app.latest_message_page(&conversation).unwrap();
    assert_eq!(
        (single.after, single.messages.len(), single.has_more),
        (0, 1, false)
    );
    for index in 1..MESSAGE_PAGE_SIZE {
        reply(&app, &conversation, &format!("Message {index}"));
    }
    let all = app.message_page(&conversation, 0).unwrap();
    assert_eq!(all.messages.len(), MESSAGE_PAGE_SIZE);
    assert!(!all.has_more);

    // Exactly one full page: the newest page is the first page.
    let latest = app.latest_message_page(&conversation).unwrap();
    assert_eq!(
        (latest.after, latest.messages.len(), latest.has_more),
        (0, MESSAGE_PAGE_SIZE, false)
    );

    // Posting one more moves the newest page to the second page, holding just that message.
    reply(&app, &conversation, "Message 50");
    let first = app.message_page(&conversation, 0).unwrap();
    assert_eq!(first.messages.len(), MESSAGE_PAGE_SIZE);
    assert!(first.has_more);
    let boundary = first.messages.last().unwrap().ordinal;
    let latest = app.latest_message_page(&conversation).unwrap();
    assert_eq!(latest.after, boundary);
    assert_eq!(latest.messages.len(), 1);
    assert_eq!(latest.messages[0].body, "Message 50");
    assert!(!latest.has_more);
    assert_eq!(app.message_page(&conversation, boundary).unwrap(), latest);

    // A page holding a given message is the forward-walk page of that message.
    let containing_first = app
        .message_page_containing(&conversation, &first.messages[0].id)
        .unwrap();
    assert_eq!(containing_first, first);
    let containing_last_of_first = app
        .message_page_containing(&conversation, &first.messages[MESSAGE_PAGE_SIZE - 1].id)
        .unwrap();
    assert_eq!(containing_last_of_first, first);
    let containing_newest = app
        .message_page_containing(&conversation, &latest.messages[0].id)
        .unwrap();
    assert_eq!(containing_newest, latest);

    // A message of another conversation is unavailable.
    let other = post_global(&app, &fixture, "Other", "Elsewhere");
    let foreign = app.latest_human_message(&other).unwrap().unwrap();
    assert!(matches!(
        app.message_page_containing(&conversation, &foreign.id),
        Err(WorkbenchError::Unavailable(_))
    ));
}
