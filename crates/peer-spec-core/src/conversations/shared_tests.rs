//! Shared posting applies the local posting rules (SPEC-009 revision 2026-10-10, items 4–5).
use super::*;
use crate::collaboration::identity::KeyPin;
use crate::review::test_support::ProposalFixture;

const HOST_TIME_MS: u64 = 1_700_000_000_123;

fn id() -> String {
    uuid::Uuid::new_v4().to_string()
}

fn ana(app: &Workbench) -> PersonId {
    let state = app.writer().unwrap();
    crate::people::upsert_remote(&state.store.connection, &KeyPin::from([3; 32]), "Ana").unwrap()
}

/// Runs one shared change in its own writer transaction and publishes it as the callers do.
fn apply(
    app: &Workbench,
    change: impl FnOnce(&Connection) -> Result<Replication, WorkbenchError>,
) -> Result<Replication, WorkbenchError> {
    let state = app.writer().unwrap();
    let transaction = state.store.connection.unchecked_transaction().unwrap();
    let replication = change(&transaction)?;
    transaction.commit().unwrap();
    replication.publish(&state).unwrap();
    Ok(replication)
}

/// Requires that a change was applied.
fn applied(replication: Result<Replication, WorkbenchError>) {
    assert!(matches!(replication.unwrap(), Replication::Applied { .. }));
}

fn posted(conversation_id: &str, body: &str, author: Actor, person: &PersonId) -> PostedMessage {
    PostedMessage {
        conversation_id: conversation_id.into(),
        message_id: id(),
        body: body.into(),
        author,
        person: person.clone(),
        recorded_at_ms: HOST_TIME_MS,
        sync: MessageSync::Committed,
        replies_to: None,
    }
}

fn proposal_status(fixture: &ProposalFixture, proposal_id: &str) -> String {
    fixture
        .database()
        .query_row(
            "SELECT status FROM proposals WHERE id=?1",
            [proposal_id],
            |row| row.get(0),
        )
        .unwrap()
}

fn resolve(app: &Workbench, conversation_id: &str) {
    let conversation = app.read_conversation(conversation_id).unwrap();
    app.set_conversation_resolved(
        conversation_id,
        conversation.message_version,
        conversation.resolution_version,
        true,
    )
    .unwrap();
}

#[test]
fn shared_conversations_and_messages_are_recorded_once_with_host_identity_and_time() {
    let fixture = ProposalFixture::new();
    let app = fixture.app();
    let ana = ana(&app);
    let shared = SharedConversation {
        id: id(),
        owner: DiscussionOwner::specification(&fixture.specification_id),
        scope: DiscussionScope::Global,
        title: None,
        anchor: None,
        resolved: false,
        recorded_at_ms: HOST_TIME_MS,
    };
    let created = apply(&app, |tx| insert_shared_conversation(tx, &shared)).unwrap();
    assert_eq!(
        created,
        Replication::Applied {
            conversation_id: shared.id.clone()
        }
    );
    assert_eq!(
        apply(&app, |tx| insert_shared_conversation(tx, &shared)).unwrap(),
        Replication::Unchanged
    );
    let elsewhere = SharedConversation {
        scope: DiscussionScope::Inline,
        ..shared.clone()
    };
    assert!(matches!(
        apply(&app, |tx| insert_shared_conversation(tx, &elsewhere)),
        Err(WorkbenchError::Conflict(_))
    ));

    let message = posted(
        &shared.id,
        "Why this name? It reads oddly.",
        Actor::LocalHuman,
        &ana,
    );
    assert!(matches!(
        apply(&app, |tx| post_shared_message(tx, &message)).unwrap(),
        Replication::Applied { .. }
    ));
    assert_eq!(
        apply(&app, |tx| post_shared_message(tx, &message)).unwrap(),
        Replication::Unchanged
    );
    let changed = PostedMessage {
        body: "Something else".into(),
        ..message.clone()
    };
    assert!(matches!(
        apply(&app, |tx| post_shared_message(tx, &changed)),
        Err(WorkbenchError::Conflict(_))
    ));

    // The provisional name comes from the first message, as for a local post.
    let conversation = app.read_conversation(&shared.id).unwrap();
    assert_eq!(conversation.title, "Why this name?");
    // Another person's post leaves the discussion unread here.
    assert_eq!(conversation.message_version, 1);
    assert_eq!(conversation.read_message_version, 0);
    let messages = app.list_messages(&shared.id, 0).unwrap();
    assert_eq!(messages.len(), 1);
    let stored = &messages[0];
    assert_eq!(stored.id, message.message_id);
    assert_eq!(stored.person.label, "Ana");
    assert!(!stored.person.is_self);
    assert_eq!(stored.sync, MessageSync::Committed);
    assert_eq!(stored.recorded_at, "2023-11-14T22:13:20.123Z");
    assert!(!stored.is_own());

    assert!(matches!(
        apply(&app, |tx| rename_shared_conversation(
            tx, &shared.id, "Naming"
        ))
        .unwrap(),
        Replication::Applied { .. }
    ));
    assert_eq!(
        apply(&app, |tx| rename_shared_conversation(
            tx, &shared.id, "Naming"
        ))
        .unwrap(),
        Replication::Unchanged
    );
    assert!(matches!(
        apply(&app, |tx| set_shared_resolution(
            tx,
            &shared.id,
            true,
            HOST_TIME_MS
        ))
        .unwrap(),
        Replication::Applied { .. }
    ));
    assert_eq!(
        apply(&app, |tx| set_shared_resolution(
            tx,
            &shared.id,
            true,
            HOST_TIME_MS
        ))
        .unwrap(),
        Replication::Unchanged
    );
    assert!(app.read_conversation(&shared.id).unwrap().resolved);
}

/// A person's shared post keeps pending suggestions and reopens the discussion exactly as a local
/// post does; only the own person's post keeps the discussion read.
#[test]
fn shared_and_local_posts_have_the_same_posting_side_effects() {
    let local = ProposalFixture::new();
    let shared = ProposalFixture::new();
    let mut outcomes = Vec::new();
    for (fixture, remote) in [(&local, false), (&shared, true)] {
        let app = fixture.app();
        let proposal = fixture.propose(&app);
        app.mark_conversation_read(
            &fixture.conversation_id,
            app.read_conversation(&fixture.conversation_id)
                .unwrap()
                .message_version,
        )
        .unwrap();
        resolve(&app, &fixture.conversation_id);
        if remote {
            let ana = ana(&app);
            applied(apply(&app, |tx| {
                post_shared_message(
                    tx,
                    &posted(&fixture.conversation_id, "Not yet", Actor::LocalHuman, &ana),
                )
            }));
        } else {
            let draft = app
                .start_reply_draft(&fixture.conversation_id, &id())
                .unwrap();
            let draft = app
                .save_draft(&draft.id, draft.revision, &draft.title, "Not yet")
                .unwrap();
            app.submit_message(&draft.id, draft.revision, &id())
                .unwrap();
        }
        let conversation = app.read_conversation(&fixture.conversation_id).unwrap();
        outcomes.push((
            proposal_status(fixture, &proposal.summary.proposal_id),
            conversation.resolved,
            conversation.resolution_version,
            conversation.message_version,
            conversation.read_message_version == conversation.message_version,
        ));
    }
    assert_eq!(outcomes[0], ("\"Pending\"".into(), false, 2, 2, true));
    assert_eq!(outcomes[1], ("\"Pending\"".into(), false, 2, 2, false));
}

#[test]
fn a_remote_persons_message_is_not_own_and_only_its_author_corrects_it() {
    let fixture = ProposalFixture::new();
    let app = fixture.app();
    let ana = ana(&app);
    let message = posted(
        &fixture.conversation_id,
        "First thought",
        Actor::LocalHuman,
        &ana,
    );
    applied(apply(&app, |tx| post_shared_message(tx, &message)));
    assert!(matches!(
        app.correct_message(&message.message_id, 1, "Mine now"),
        Err(WorkbenchError::Conflict(_))
    ));
    assert_eq!(
        app.conversation_snapshot(&fixture.conversation_id)
            .unwrap()
            .editable_message_id,
        None
    );
    let correct = |version: i64, body: &str, person: &PersonId| {
        apply(&app, |tx| {
            correct_shared_message(tx, &message.message_id, version, body, person, HOST_TIME_MS)
        })
    };
    assert!(matches!(
        correct(2, "Second thought", &PersonId::own()),
        Err(WorkbenchError::Conflict(_))
    ));
    assert!(matches!(
        correct(3, "Second thought", &ana),
        Err(WorkbenchError::Conflict(_))
    ));
    assert!(matches!(
        correct(2, "Second thought", &ana).unwrap(),
        Replication::Applied { .. }
    ));
    assert_eq!(
        correct(2, "Second thought", &ana).unwrap(),
        Replication::Unchanged
    );
    assert!(matches!(
        correct(1, "Rewritten", &ana),
        Err(WorkbenchError::Conflict(_))
    ));
    let history = app.message_history(&message.message_id, 0).unwrap();
    assert_eq!(
        history
            .iter()
            .map(|version| (version.body.as_str(), version.person.label.as_str()))
            .collect::<Vec<_>>(),
        [("First thought", "Ana"), ("Second thought", "Ana")]
    );

    // The own person's message stays correctable locally.
    let draft = app
        .start_reply_draft(&fixture.conversation_id, &id())
        .unwrap();
    let draft = app
        .save_draft(&draft.id, draft.revision, &draft.title, "My reply")
        .unwrap();
    let own = app
        .submit_message(&draft.id, draft.revision, &id())
        .unwrap();
    let corrected = app
        .correct_message(&own.message_id, 1, "My better reply")
        .unwrap();
    assert!(corrected.is_own());
    assert!(corrected.person.is_self);
}

#[test]
fn an_agent_message_names_whose_agent_wrote_it() {
    let fixture = ProposalFixture::new();
    let app = fixture.app();
    let ana = ana(&app);
    let codex = Actor::Provider {
        provider: "codex".into(),
        model: "gpt-test".into(),
    };
    applied(apply(&app, |tx| {
        post_shared_message(
            tx,
            &posted(
                &fixture.conversation_id,
                "Ana's agent answers",
                codex.clone(),
                &ana,
            ),
        )
    }));
    {
        let state = app.writer().unwrap();
        let transaction = state.store.connection.unchecked_transaction().unwrap();
        append_agent_message(
            &transaction,
            &fixture.conversation_id,
            &id(),
            "My agent answers",
            "codex:gpt-test",
            &crate::conversations::newest_message_id(&transaction, &fixture.conversation_id),
            &[],
        )
        .unwrap();
        transaction.commit().unwrap();
    }
    let unregistered = posted(
        &fixture.conversation_id,
        "Unknown",
        Actor::Provider {
            provider: "other".into(),
            model: "m".into(),
        },
        &ana,
    );
    assert!(matches!(
        apply(&app, |tx| post_shared_message(tx, &unregistered)),
        Err(WorkbenchError::InvalidInput(_))
    ));
    let messages = app.list_messages(&fixture.conversation_id, 0).unwrap();
    let agents: Vec<_> = messages
        .iter()
        .filter(|message| !message.author.is_local_human())
        .map(|message| {
            (
                message.body.as_str(),
                message.person.label.as_str(),
                message.person.is_self,
                message.is_own(),
            )
        })
        .collect();
    assert_eq!(
        agents,
        [
            ("Ana's agent answers", "Ana", false, false),
            ("My agent answers", "", true, false)
        ]
    );
    let exported = app.export_discussion(&fixture.conversation_id).unwrap();
    assert!(exported.contains("## Agent · Ana's agent\n\nAna's agent answers"));
    assert!(exported.contains("## Agent\n\nMy agent answers"));
}

#[test]
fn message_sync_moves_only_along_its_transitions() {
    let fixture = ProposalFixture::new();
    let app = fixture.app();
    let pending = PostedMessage {
        sync: MessageSync::Pending,
        ..posted(
            &fixture.conversation_id,
            "Sending",
            Actor::LocalHuman,
            &PersonId::own(),
        )
    };
    applied(apply(&app, |tx| post_shared_message(tx, &pending)));
    let sync =
        |state: MessageSync| apply(&app, |tx| set_message_sync(tx, &pending.message_id, state));
    let current = || {
        app.list_messages(&fixture.conversation_id, 0)
            .unwrap()
            .into_iter()
            .find(|message| message.id == pending.message_id)
            .unwrap()
            .sync
    };
    let version = || -> i64 {
        fixture
            .database()
            .query_row(
                "SELECT version FROM conversations WHERE id=?1",
                [&fixture.conversation_id],
                |r| r.get(0),
            )
            .unwrap()
    };
    assert_eq!(current(), MessageSync::Pending);
    let before = app.read_conversation(&fixture.conversation_id).unwrap();
    let version_before = version();
    assert!(matches!(
        sync(MessageSync::Rejected).unwrap(),
        Replication::Applied { .. }
    ));
    assert_eq!(current(), MessageSync::Rejected);
    assert!(matches!(
        sync(MessageSync::Committed),
        Err(WorkbenchError::Conflict(_))
    ));
    applied(sync(MessageSync::Pending));
    applied(sync(MessageSync::Committed));
    assert_eq!(current(), MessageSync::Committed);
    assert_eq!(
        sync(MessageSync::Committed).unwrap(),
        Replication::Unchanged
    );
    assert!(matches!(
        sync(MessageSync::Rejected),
        Err(WorkbenchError::Conflict(_))
    ));
    // Each of the three changes is a new discussion change version for its notice; the messages
    // themselves are unchanged.
    let after = app.read_conversation(&fixture.conversation_id).unwrap();
    assert_eq!(after.message_version, before.message_version);
    assert_eq!(version(), version_before + 3);
}

#[test]
fn an_inline_shared_discussion_keeps_its_original_anchor() {
    let fixture = ProposalFixture::new_inline();
    let app = fixture.app();
    let (source_revision, evidence): (String, String) = fixture
        .database()
        .query_row(
            "SELECT a.source_revision,a.original_evidence FROM conversation_anchors c
             JOIN discussion_anchors a ON a.draft_id=c.draft_id WHERE c.conversation_id=?1",
            [&fixture.conversation_id],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )
        .unwrap();
    let shared = SharedConversation {
        id: id(),
        owner: DiscussionOwner::specification(&fixture.specification_id),
        scope: DiscussionScope::Inline,
        title: Some("About this passage".into()),
        anchor: Some(SharedAnchor {
            source_revision: source_revision.clone(),
            evidence: evidence.clone(),
        }),
        resolved: false,
        recorded_at_ms: HOST_TIME_MS,
    };
    let unanchored = SharedConversation {
        anchor: None,
        ..shared.clone()
    };
    assert!(matches!(
        apply(&app, |tx| insert_shared_conversation(tx, &unanchored)),
        Err(WorkbenchError::InvalidInput(_))
    ));
    applied(apply(&app, |tx| insert_shared_conversation(tx, &shared)));
    let anchor = app
        .read_conversation_anchor(&shared.id, None)
        .unwrap()
        .unwrap();
    assert_eq!(anchor.original.original_revision(), source_revision);
    assert_eq!(
        app.read_conversation(&shared.id).unwrap().title,
        "About this passage"
    );
}

/// SPEC-020 D11: an agent answer records the message it replies to, locally and when shared; a
/// person's message never replies, and the replied-to message must be in the same discussion.
#[test]
fn an_agent_answer_records_the_message_it_replies_to() {
    let fixture = ProposalFixture::new();
    let app = fixture.app();
    let ana = ana(&app);
    let question = app.list_messages(&fixture.conversation_id, 0).unwrap()[0]
        .id
        .clone();
    let codex = Actor::Provider {
        provider: "codex".into(),
        model: "gpt-test".into(),
    };
    let answer = PostedMessage {
        replies_to: Some(question.clone()),
        ..posted(
            &fixture.conversation_id,
            "Ana's agent answers",
            codex.clone(),
            &ana,
        )
    };
    applied(apply(&app, |tx| post_shared_message(tx, &answer)));
    let elsewhere = PostedMessage {
        replies_to: Some(id()),
        ..answer.clone()
    };
    assert!(matches!(
        apply(&app, |tx| post_shared_message(tx, &elsewhere)),
        Err(WorkbenchError::Conflict(_))
    ));
    let unknown = PostedMessage {
        replies_to: Some(id()),
        ..posted(&fixture.conversation_id, "Lost", codex, &ana)
    };
    assert!(matches!(
        apply(&app, |tx| post_shared_message(tx, &unknown)),
        Err(WorkbenchError::InvalidInput(_))
    ));
    let person = PostedMessage {
        replies_to: Some(question.clone()),
        ..posted(&fixture.conversation_id, "Me too", Actor::LocalHuman, &ana)
    };
    assert!(matches!(
        apply(&app, |tx| post_shared_message(tx, &person)),
        Err(WorkbenchError::InvalidInput(_))
    ));
    let own = id();
    {
        let state = app.writer().unwrap();
        let transaction = state.store.connection.unchecked_transaction().unwrap();
        append_agent_message(
            &transaction,
            &fixture.conversation_id,
            &own,
            "My agent answers",
            "codex:gpt-test",
            &question,
            &[],
        )
        .unwrap();
        transaction.commit().unwrap();
    }
    let messages = app.list_messages(&fixture.conversation_id, 0).unwrap();
    let replies = |message_id: &str| {
        messages
            .iter()
            .find(|message| message.id == message_id)
            .unwrap()
            .replies_to
            .clone()
    };
    assert_eq!(replies(&question), None);
    assert_eq!(replies(&answer.message_id), Some(question.clone()));
    assert_eq!(replies(&own), Some(question));
}
