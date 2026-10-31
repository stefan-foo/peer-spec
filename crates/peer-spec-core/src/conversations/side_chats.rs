//! Side chats (SPEC-033 REQ-253, REQ-258): a discussion started from an excerpt of a message of
//! another discussion, its parent.
//!
//! This module holds the side chats' tables; schema 45 creates them with the excerpt replies'
//! ([`super::excerpt_replies::SCHEMA`]). A side chat's link names its parent by plain ids, not
//! foreign keys: deleting a parent keeps its tombstone and leaves its side chats' links (D11).
//! Deleting a side chat removes its own link in the same transaction, since a deleted discussion
//! keeps its `conversations` row and no trigger fires.

/// Schema 44 → 45 (SPEC-033): the link of a posted side chat and of a saved, unposted one, and
/// the trigger that removes a draft's link with the draft. New tables, an index and a trigger
/// only; no existing row changes.
pub(crate) const SCHEMA: &str = "
CREATE TABLE side_chats (
    conversation_id TEXT PRIMARY KEY REFERENCES conversations(id),
    parent_conversation_id TEXT NOT NULL,
    parent_message_id TEXT NOT NULL,
    excerpt TEXT NOT NULL CHECK(length(excerpt) BETWEEN 1 AND 4000),
    -- NULL until the side chat's first agent turn established its context.
    context_start TEXT CHECK(context_start IN ('forked','transcript')),
    -- Why a transcript start: not_supported, not_eligible or rejected.
    context_start_reason TEXT
);
CREATE INDEX side_chats_parent ON side_chats(parent_conversation_id,parent_message_id);
-- Kept after posting, like the submitted draft it belongs to.
CREATE TABLE draft_side_chats (
    draft_id TEXT PRIMARY KEY REFERENCES drafts(id),
    parent_conversation_id TEXT NOT NULL,
    parent_message_id TEXT NOT NULL,
    excerpt TEXT NOT NULL CHECK(length(excerpt) BETWEEN 1 AND 4000)
);
CREATE TRIGGER draft_side_chats_deleted BEFORE DELETE ON drafts BEGIN
    DELETE FROM draft_side_chats WHERE draft_id=OLD.id;
END;";
