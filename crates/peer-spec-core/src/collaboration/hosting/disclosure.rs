//! Disclosure of the host's own state to a session: the complete source manifest and the
//! discussions of the shared spaces (the specification's and its project's), diffed against the
//! [`SessionView`] so that only what the session does not hold yet becomes records.
//!
//! The same diff writes the disclosure baseline (against an empty view) and, later, the host's
//! local changes: new discussions, messages and corrections, renames, resolutions, deletions and
//! file changes. A change a guest command committed is already in the view and is never emitted
//! again. Within one discussion the order is creation, messages with their corrections, rename,
//! then resolution, because applying a person's message reopens a resolved discussion.
//!
//! A message's excerpt replies (SPEC-033) follow its `MessagePosted`, limited to sources the
//! session holds (a Peer Spec message, which stays on this device, is never quoted to others). A
//! new side chat's link follows its messages when the session holds its parent message; an
//! owner-only side chat is never disclosed, like any owner-only discussion.
use super::ShareScope;
use super::log::{LogWriter, SessionView};
use crate::collaboration::identity::KeyPin;
use crate::collaboration::protocol::events::{Actor, KnownEventKind};
use crate::collaboration::protocol::scalar::WireUuid;
use crate::collaboration::share::{
    AgentAuthor, DiscussionCreatedBody, DiscussionRef, DiscussionRenamedBody, ManifestFile,
    MessageCorrectedBody, MessagePostedBody, ProposalRejectedBody, Scope, SharedAnchor,
    SideChatLinkedBody, SourceRevisionBody, Space, WireExcerptReply, excerpt_reply_records,
};
use crate::conversations::{Actor as Author, VISIBLE_TO_EVERYONE};
use crate::{Cancellation, CoreState, WorkbenchError, files};
use rusqlite::{Connection, OptionalExtension, params};

#[cfg(test)]
mod tests {
    use super::*;
    use crate::review::test_support::ProposalFixture;

    #[test]
    fn shared_manifest_limits_remain_separate_from_local_listing() {
        let fixture = ProposalFixture::new();
        let app = fixture.app();
        let source = b"New source must not be installed for a refused manifest.\n";
        std::fs::write(fixture.root.join("spec/000-fresh.md"), source).unwrap();
        let large = fixture.root.join("spec/large.bin");
        std::fs::File::create(&large)
            .unwrap()
            .set_len(201 * 1024 * 1024)
            .unwrap();
        assert!(app.list_documents(&fixture.specification_id).is_ok());
        let refused = read_manifest(&app.core, &fixture.specification_id);
        assert!(
            matches!(refused, Err(WorkbenchError::Limit(message)) if message.contains("collaboration"))
        );
        assert!(
            !crate::storage::object_path(app.core.directory(), &files::digest(source))
                .unwrap()
                .exists()
        );

        std::fs::remove_file(large).unwrap();
        for index in 0..1_998 {
            std::fs::File::create(fixture.root.join(format!("spec/file-{index:04}.md"))).unwrap();
        }
        assert_eq!(
            app.list_documents(&fixture.specification_id).unwrap().len(),
            2_001
        );
        let refused = read_manifest(&app.core, &fixture.specification_id);
        assert!(
            matches!(refused, Err(WorkbenchError::Limit(message)) if message.contains("collaboration"))
        );
        assert!(
            !crate::storage::object_path(app.core.directory(), &files::digest(source))
                .unwrap()
                .exists()
        );
    }
}

/// Reads the specification's complete inventory, installs every file's bytes in the object
/// store and returns the manifest sorted by path. Runs without the writer. Entries the inventory
/// skipped (unreadable or not a specification path) are not part of the manifest.
pub(super) fn read_manifest(
    core: &CoreState,
    specification_id: &str,
) -> Result<Vec<ManifestFile>, WorkbenchError> {
    let cancellation = Cancellation::new();
    let root = core.specification_root(specification_id)?;
    let inventory = files::inventory_with_cancellation(&root, &cancellation)?;
    // A shared manifest retains every file as an object. Its existing capture bounds are
    // independent of metadata listing and local agent workspaces.
    let bytes = inventory
        .files
        .iter()
        .try_fold(0u64, |bytes, file| bytes.checked_add(file.metadata.len()));
    if inventory.files.len() > files::INVENTORY_LIMIT
        || bytes.is_none_or(|bytes| bytes > 200 * 1024 * 1024)
    {
        return Err(WorkbenchError::Limit(
            "The specification exceeds 2,000 files or 200 MiB for collaboration.".into(),
        ));
    }
    let mut manifest = Vec::with_capacity(inventory.files.len());
    for file in inventory.files {
        let bytes = files::read_verified_with_cancellation(
            &root,
            &file.relative,
            files::ASSET_LIMIT,
            &cancellation,
        )?;
        let digest = files::digest(&bytes);
        core.objects().install(&digest, &bytes)?;
        manifest.push(ManifestFile {
            relative_path: file.relative.into_string(),
            digest,
            size: bytes.len() as u64,
        });
    }
    manifest.sort_by(|a, b| a.relative_path.cmp(&b.relative_path));
    Ok(manifest)
}

/// Appends `SourceRevisionPublished` when `manifest` differs from the session's latest one.
pub(super) fn disclose_manifest(
    log: &mut LogWriter<'_>,
    manifest: Vec<ManifestFile>,
    actor: Actor,
) -> Result<(), WorkbenchError> {
    if log.view().manifest.as_ref() == Some(&manifest) {
        return Ok(());
    }
    log.push(
        KnownEventKind::SourceRevisionPublished,
        actor,
        &SourceRevisionBody {
            files: manifest,
            proposal: None,
            agent: None,
        },
    )?;
    Ok(())
}

/// Appends the host's decisions on this session's Editor agent edits that the session does not
/// hold yet (D12): an accepted edit becomes `SourceRevisionPublished` with the complete current
/// `manifest`, naming the proposal and the claimed agent, its actor the submitting member; a
/// rejected one becomes `ProposalRejected`. Without a manifest (no file change was read) accepted
/// edits wait for the next disclosure that reads the files. Runs before [`disclose_manifest`],
/// which then finds the manifest already disclosed.
pub(super) fn disclose_decisions(
    log: &mut LogWriter<'_>,
    manifest: Option<&[ManifestFile]>,
) -> Result<(), WorkbenchError> {
    let connection = log.connection();
    let session = log.session().to_string();
    for summary in crate::review::session_publications(connection, &session)? {
        let (Some(publication), Some(proposal)) =
            (summary.origin.publication(), wire_id(&summary.proposal_id))
        else {
            continue;
        };
        if log
            .view()
            .proposals
            .get(&proposal)
            .is_some_and(|viewed| viewed.decided())
        {
            continue;
        }
        match summary.status {
            crate::review::ProposalStatus::Accepted => {
                let Some(manifest) = manifest else {
                    continue;
                };
                let actor = person_actor(connection, log.view(), &publication.person_id)?;
                log.push(
                    KnownEventKind::SourceRevisionPublished,
                    actor,
                    &SourceRevisionBody {
                        files: manifest.to_vec(),
                        proposal: Some(proposal),
                        agent: Some(AgentAuthor {
                            provider: publication.agent_provider.clone(),
                            model: publication.agent_model.clone(),
                        }),
                    },
                )?;
            }
            crate::review::ProposalStatus::Rejected => {
                log.push(
                    KnownEventKind::ProposalRejected,
                    Actor::Host,
                    &ProposalRejectedBody {
                        proposal,
                        reason: REJECTED_BY_HOST.into(),
                    },
                )?;
            }
            crate::review::ProposalStatus::Pending | crate::review::ProposalStatus::Conflicted => {}
        }
    }
    Ok(())
}

/// The reason a guest shows for an agent edit the host rejected in review.
const REJECTED_BY_HOST: &str = "The host rejected this change.";

/// Whether the host decided an Editor agent edit of this session that the session has not
/// announced yet, so the next disclosure must run and read the files.
pub(super) fn awaits_decision(
    connection: &Connection,
    view: &SessionView,
    session: WireUuid,
) -> Result<bool, WorkbenchError> {
    let decided = view
        .proposals
        .values()
        .filter(|viewed| viewed.decided())
        .count();
    Ok(crate::review::decided_publications(connection, &session.to_string())? > decided)
}

/// One discussion of a shared space as the store holds it.
struct StoredConversation {
    id: String,
    ordinal: i64,
    title: String,
    provisional_title: bool,
    resolved: bool,
    inline: bool,
    space: Space,
    deleted: bool,
}

/// Appends records for every change of the shared spaces' discussions that the session does not
/// hold. Discussions that existed when sharing started are disclosed only when the share
/// included existing discussions (`scope.disclosed_after_ordinal`); an owner-only discussion
/// is never disclosed, nor anything about it (SPEC-018 REQ-116.3, SPEC-009 REQ-044.1).
pub(super) fn disclose_discussions(
    log: &mut LogWriter<'_>,
    scope: &ShareScope,
) -> Result<(), WorkbenchError> {
    let connection = log.connection();
    for conversation in stored_conversations(connection, scope)? {
        let Some(wire) = wire_id(&conversation.id) else {
            continue;
        };
        let viewed = log.view().conversations.get(&wire).cloned();
        let mut created = None;
        if conversation.deleted {
            if viewed.is_some_and(|viewed| !viewed.deleted) {
                log.push(
                    KnownEventKind::DiscussionDeleted,
                    Actor::Host,
                    &DiscussionRef { conversation: wire },
                )?;
            }
            continue;
        }
        let viewed = match viewed {
            Some(viewed) if viewed.deleted => continue,
            Some(viewed) => viewed,
            None if conversation.ordinal <= scope.disclosed_after_ordinal => continue,
            None => {
                let creator = first_author(connection, log.view(), &conversation.id)?;
                let anchor = if conversation.inline {
                    anchor(connection, &conversation.id)?
                } else {
                    None
                };
                let body = DiscussionCreatedBody {
                    conversation: wire,
                    space: conversation.space,
                    scope: if conversation.inline {
                        Scope::Inline
                    } else {
                        Scope::Global
                    },
                    title: disclosed_title(connection, &conversation)?,
                    anchor,
                    resolved: false,
                };
                log.push(KnownEventKind::DiscussionCreated, creator, &body)?;
                created = Some(creator);
                log.view().conversations[&wire].clone()
            }
        };
        disclose_messages(log, &conversation.id, wire)?;
        if let Some(creator) = created {
            disclose_side_chat_link(log, &conversation.id, wire, creator)?;
        }
        if !conversation.provisional_title && viewed.title.as_deref() != Some(&conversation.title) {
            log.push(
                KnownEventKind::DiscussionRenamed,
                Actor::Host,
                &DiscussionRenamedBody {
                    conversation: wire,
                    title: conversation.title.clone(),
                },
            )?;
        }
        if log.view().conversations[&wire].resolved != conversation.resolved {
            let kind = if conversation.resolved {
                KnownEventKind::DiscussionResolved
            } else {
                KnownEventKind::DiscussionReopened
            };
            log.push(kind, Actor::Host, &DiscussionRef { conversation: wire })?;
        }
    }
    Ok(())
}

/// The title a new discussion is disclosed with. A provisional title that is the name of its
/// first message is left out: each guest names the discussion from that message as this device
/// did. Any other title, including a provisional one taken from the draft (an Edit request,
/// "Fix Mermaid diagram"), is what this device shows, so it is disclosed.
fn disclosed_title(
    connection: &Connection,
    conversation: &StoredConversation,
) -> Result<Option<String>, WorkbenchError> {
    // An empty provisional title is not a name yet.
    if conversation.title.is_empty() {
        return Ok(None);
    }
    if conversation.provisional_title
        && crate::conversations::first_message_title(connection, &conversation.id)?.as_deref()
            == Some(conversation.title.as_str())
    {
        return Ok(None);
    }
    Ok(Some(conversation.title.clone()))
}

/// Messages and corrections of one discussion that the session does not hold.
fn disclose_messages(
    log: &mut LogWriter<'_>,
    conversation_id: &str,
    conversation: WireUuid,
) -> Result<(), WorkbenchError> {
    let connection = log.connection();
    let messages: Vec<(String, i64, Option<String>)> = connection
        .prepare(
            "SELECT id,version,replies_to FROM messages WHERE conversation_id=?1 AND sync='committed'
             AND actor<>'peer-spec' ORDER BY ordinal",
        )?
        .query_map([conversation_id], |row| {
            Ok((row.get(0)?, row.get(1)?, row.get(2)?))
        })?
        .collect::<Result<_, _>>()?;
    for (id, version, replies_to) in messages {
        let Some(message) = wire_id(&id) else {
            continue;
        };
        let disclosed = i64::from(log.view().messages.get(&message).copied().unwrap_or(0));
        if disclosed >= version {
            continue;
        }
        let versions: Vec<(i64, String, Author, String)> = connection
            .prepare(
                "SELECT version,body,actor,person_id FROM message_versions
                 WHERE message_id=?1 AND version>?2 ORDER BY version",
            )?
            .query_map(params![id, disclosed], |row| {
                Ok((row.get(0)?, row.get(1)?, row.get(2)?, row.get(3)?))
            })?
            .collect::<Result<_, _>>()?;
        for (number, body, author, person) in versions {
            let actor = person_actor(connection, log.view(), &person)?;
            if number == 1 {
                let agent = match author {
                    Author::LocalHuman => None,
                    Author::Provider { provider, model } => Some(AgentAuthor { provider, model }),
                    // Peer Spec's own messages (the removed SPEC-024 look-again) stay on this device.
                    Author::PeerSpec => continue,
                };
                log.push(
                    KnownEventKind::MessagePosted,
                    actor,
                    &MessagePostedBody {
                        conversation,
                        message,
                        body,
                        agent,
                        // Message identities are UUIDs, as `wire_id` above requires.
                        replies_to: replies_to.as_deref().and_then(wire_id),
                    },
                )?;
                for record in excerpt_reply_records(message, disclosed_replies(log, &id)?) {
                    log.push(KnownEventKind::ExcerptRepliesRecorded, actor, &record)?;
                }
            } else {
                log.push(
                    KnownEventKind::MessageCorrected,
                    actor,
                    &MessageCorrectedBody {
                        message,
                        version: u32::try_from(number).map_err(|_| {
                            WorkbenchError::Limit("A message has too many versions.".into())
                        })?,
                        body,
                    },
                )?;
            }
        }
    }
    Ok(())
}

/// The excerpt replies of the message `message_id` the session may hear: those whose source it
/// holds, in order.
fn disclosed_replies(
    log: &LogWriter<'_>,
    message_id: &str,
) -> Result<Vec<WireExcerptReply>, WorkbenchError> {
    let replies = crate::conversations::excerpt_replies::list(
        log.connection(),
        crate::attachments::Holder::Message(message_id),
    )?;
    Ok(replies
        .into_iter()
        .filter_map(|reply| {
            let source = wire_id(&reply.source_message_id)?;
            log.view()
                .messages
                .contains_key(&source)
                .then_some(WireExcerptReply {
                    source_message: source,
                    excerpt: reply.excerpt,
                    note: reply.note,
                })
        })
        .collect())
}

/// Appends the link of the side chat `conversation_id` the session just learned of, when its
/// parent message is one the session holds.
fn disclose_side_chat_link(
    log: &mut LogWriter<'_>,
    conversation_id: &str,
    conversation: WireUuid,
    actor: Actor,
) -> Result<(), WorkbenchError> {
    let link: Option<(String, String, String)> = log
        .connection()
        .query_row(
            "SELECT parent_conversation_id,parent_message_id,excerpt FROM side_chats
             WHERE conversation_id=?1",
            [conversation_id],
            |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
        )
        .optional()?;
    let Some((parent_conversation, parent_message, excerpt)) = link else {
        return Ok(());
    };
    let (Some(parent_conversation), Some(parent_message)) =
        (wire_id(&parent_conversation), wire_id(&parent_message))
    else {
        return Ok(());
    };
    let view = log.view();
    let parent_held = view
        .conversations
        .get(&parent_conversation)
        .is_some_and(|viewed| !viewed.deleted)
        && view.messages.contains_key(&parent_message);
    if !parent_held || view.side_chats.contains(&conversation) {
        return Ok(());
    }
    log.push(
        KnownEventKind::SideChatLinked,
        actor,
        &SideChatLinkedBody {
            conversation,
            parent_conversation,
            parent_message,
            excerpt,
        },
    )?;
    Ok(())
}

fn stored_conversations(
    connection: &Connection,
    scope: &ShareScope,
) -> Result<Vec<StoredConversation>, WorkbenchError> {
    let mut statement = connection.prepare(&format!(
        "SELECT c.id,c.ordinal,c.title,c.title_origin='fallback',c.resolved,c.scope='inline',
                c.specification_id IS NOT NULL,
                EXISTS(SELECT 1 FROM discussion_deletions d WHERE d.conversation_id=c.id)
         FROM conversations c
         WHERE (c.specification_id=?1 OR (?2 IS NOT NULL AND c.project_id=?2)) AND {VISIBLE_TO_EVERYONE}
         ORDER BY c.ordinal"
    ))?;
    let rows = statement.query_map(params![scope.specification_id, scope.project_id], |row| {
        Ok(StoredConversation {
            id: row.get(0)?,
            ordinal: row.get(1)?,
            title: row.get(2)?,
            provisional_title: row.get(3)?,
            resolved: row.get(4)?,
            inline: row.get(5)?,
            space: if row.get::<_, bool>(6)? {
                Space::Specification
            } else {
                Space::Project
            },
            deleted: row.get(7)?,
        })
    })?;
    Ok(rows.collect::<Result<_, _>>()?)
}

/// The stored anchor of an inline discussion: its source revision and exact original evidence.
fn anchor(
    connection: &Connection,
    conversation_id: &str,
) -> Result<Option<SharedAnchor>, WorkbenchError> {
    Ok(connection
        .query_row(
            "SELECT a.source_revision,a.original_evidence FROM conversation_anchors c
             JOIN discussion_anchors a ON a.draft_id=c.draft_id WHERE c.conversation_id=?1",
            [conversation_id],
            |row| {
                Ok(SharedAnchor {
                    source_revision: row.get(0)?,
                    evidence: row.get(1)?,
                })
            },
        )
        .optional()?)
}

/// The actor of a discussion's creation: the person of its first message.
fn first_author(
    connection: &Connection,
    view: &SessionView,
    conversation_id: &str,
) -> Result<Actor, WorkbenchError> {
    let person: Option<String> = connection
        .query_row(
            "SELECT v.person_id FROM messages m JOIN message_versions v
                ON v.message_id=m.id AND v.version=1
             WHERE m.conversation_id=?1 ORDER BY m.ordinal LIMIT 1",
            [conversation_id],
            |row| row.get(0),
        )
        .optional()?;
    match person {
        Some(person) => person_actor(connection, view, &person),
        None => Ok(Actor::Host),
    }
}

/// The record actor for a stored person: the host for the own person, the session member with
/// that person's key, or `External` for a remote person who is not a member of this session
/// (the wire has no other way to name them).
pub(super) fn person_actor(
    connection: &Connection,
    view: &SessionView,
    person_id: &str,
) -> Result<Actor, WorkbenchError> {
    if person_id == crate::people::SELF_PERSON_ID {
        return Ok(Actor::Host);
    }
    let pin: Option<String> = connection
        .query_row("SELECT pin FROM people WHERE id=?1", [person_id], |row| {
            row.get(0)
        })
        .optional()?
        .flatten();
    Ok(pin
        .and_then(|pin| KeyPin::parse(&pin).ok())
        .and_then(|pin| view.member_of(&pin))
        .map_or(Actor::External, Actor::Member))
}

/// The wire identity of a stored UUID (canonical lowercase); `None` for a non-UUID identity.
pub(crate) fn wire_id(local: &str) -> Option<WireUuid> {
    uuid::Uuid::parse_str(local).ok().map(WireUuid)
}

/// The stored identity of a discussion named by its wire identity, whatever its letter case.
pub(super) fn local_conversation(
    connection: &Connection,
    wire: WireUuid,
) -> Result<Option<String>, WorkbenchError> {
    let wire = wire.to_string();
    Ok(connection
        .query_row(
            "SELECT id FROM conversations WHERE id=?1 OR lower(id)=?1 LIMIT 1",
            [wire],
            |row| row.get(0),
        )
        .optional()?)
}

/// The stored identity of a message of a discussion of `specification_id` named by its wire
/// identity, whatever its letter case; `None` for a message held only elsewhere. A replica applies
/// the host's notes only to messages of its own specification.
pub(crate) fn local_message_of(
    connection: &Connection,
    specification_id: &str,
    wire: WireUuid,
) -> Result<Option<String>, WorkbenchError> {
    let wire = wire.to_string();
    Ok(connection
        .query_row(
            "SELECT m.id FROM messages m JOIN conversations c ON c.id=m.conversation_id
             WHERE (m.id=?1 OR lower(m.id)=?1) AND c.specification_id=?2 LIMIT 1",
            params![wire, specification_id],
            |row| row.get(0),
        )
        .optional()?)
}

/// The stored identity of a message named by its wire identity, whatever its letter case.
pub(crate) fn local_message(
    connection: &Connection,
    wire: WireUuid,
) -> Result<Option<String>, WorkbenchError> {
    let wire = wire.to_string();
    Ok(connection
        .query_row(
            "SELECT id FROM messages WHERE id=?1 OR lower(id)=?1 LIMIT 1",
            [wire],
            |row| row.get(0),
        )
        .optional()?)
}
