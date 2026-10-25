//! Design drafts and sent design requests: their storage (SPEC-024 design §8).
//!
//! A design draft is the unsent work on one design or canvas (one per specification and path on
//! this device) and outlives the transient inline discussion drafts. A sent request belongs to
//! the posted message: its action and view facts (`design_requests`), its numbered places
//! (`design_places`, also held by drafts), the screen and role of each picture
//! (`design_pictures`; the bytes are the message's attachments) and the look-again state of its
//! runs (`design_checks`).
//!
//! Rows go with their owner explicitly: [`forget_discussion`] inside the discussion's deletion
//! transaction, and `design_pictures` with each message by trigger, as the attachment links do.
//! Depends on `storage` only; `conversations` calls it.
use crate::WorkbenchError;
use rusqlite::Connection;

/// Schema 40 → 41: the design tables and the trigger that removes a message's picture rows with
/// it. New tables and a trigger only; no existing row changes. Cut actions and place kinds (D58,
/// D61, D65) are not in the checks; bringing one back needs an upgrade that widens them.
const SCHEMA: &str = "
CREATE TABLE design_drafts (
    id TEXT PRIMARY KEY,
    specification_id TEXT NOT NULL,
    relative_path TEXT NOT NULL,
    revision INTEGER NOT NULL,
    body TEXT NOT NULL,
    preferences TEXT NOT NULL,
    visibility TEXT NOT NULL CHECK(visibility IN ('everyone','only_me')),
    viewport_width INTEGER NOT NULL,
    viewport_height INTEGER NOT NULL,
    size_name TEXT,
    look_again INTEGER NOT NULL CHECK(look_again IN (0,1)),
    UNIQUE(specification_id,relative_path)
);
CREATE TABLE design_requests (
    message_id TEXT PRIMARY KEY,
    relative_path TEXT NOT NULL,
    canvas_path TEXT,
    action TEXT NOT NULL CHECK(action IN ('Describe','Polish','Variations','ComponentEdit',
        'ComponentUse','AddStates','FillContent','CheckSizes','NewScreen')),
    action_detail TEXT,
    viewport_width INTEGER NOT NULL,
    viewport_height INTEGER NOT NULL,
    size_name TEXT,
    blocked TEXT NOT NULL,
    loaded_paths TEXT NOT NULL,
    look_again INTEGER NOT NULL CHECK(look_again IN (0,1))
);
-- Places of a draft (owner_kind 'Draft', owner_id design_drafts.id) or of a sent request
-- ('Message', owner_id messages.id).
CREATE TABLE design_places (
    owner_kind TEXT NOT NULL CHECK(owner_kind IN ('Draft','Message')),
    owner_id TEXT NOT NULL,
    number INTEGER NOT NULL CHECK(number BETWEEN 1 AND 24),
    kind TEXT NOT NULL CHECK(kind IN ('Element','Screen','Area')),
    specification_id TEXT NOT NULL,
    screen_path TEXT NOT NULL,
    screen_node TEXT,
    source_revision TEXT NOT NULL,
    evidence TEXT NOT NULL,
    evidence_digest TEXT NOT NULL,
    words TEXT NOT NULL,
    details TEXT NOT NULL,
    PRIMARY KEY(owner_kind,owner_id,number)
);
-- No foreign key to the attachment link, so deletion order does not matter.
CREATE TABLE design_pictures (
    message_id TEXT NOT NULL,
    ordinal INTEGER NOT NULL CHECK(ordinal BETWEEN 1 AND 10),
    role TEXT NOT NULL CHECK(role IN ('Request','LookAgain')),
    screen_path TEXT NOT NULL,
    variant INTEGER CHECK(variant BETWEEN 1 AND 3),
    attachment_ordinal INTEGER,
    no_picture_reason TEXT,
    CHECK((attachment_ordinal IS NULL)=(no_picture_reason IS NOT NULL)),
    PRIMARY KEY(message_id,ordinal)
);
CREATE TRIGGER design_pictures_deleted BEFORE DELETE ON messages BEGIN
    DELETE FROM design_pictures WHERE message_id=OLD.id;
END;
CREATE TABLE design_checks (
    run_id TEXT PRIMARY KEY,
    message_id TEXT NOT NULL,
    kind TEXT NOT NULL CHECK(kind IN ('Check','Turn')),
    state TEXT NOT NULL CHECK(state IN ('Pending','Posted','Skipped','Started')),
    reason TEXT,
    posted_message_id TEXT
);";

/// Schema 40 → 41 (design requests): [`SCHEMA`], inside the caller's upgrade transaction. A
/// schema 40 build refuses the upgraded store.
pub(crate) fn upgrade_to_41(connection: &Connection) -> Result<(), WorkbenchError> {
    connection.execute_batch(SCHEMA)?;
    Ok(())
}

/// Deletes the design requests, places and checks of a discussion's messages, inside the
/// discussion's deletion transaction and before its messages go (their picture rows go with each
/// message by trigger). Design drafts belong to a design, not a discussion, and are kept.
pub(crate) fn forget_discussion(
    connection: &Connection,
    conversation_id: &str,
) -> Result<(), WorkbenchError> {
    for sql in [
        "DELETE FROM design_requests WHERE message_id IN (SELECT id FROM messages WHERE conversation_id=?1)",
        "DELETE FROM design_places WHERE owner_kind='Message'
            AND owner_id IN (SELECT id FROM messages WHERE conversation_id=?1)",
        "DELETE FROM design_checks WHERE message_id IN (SELECT id FROM messages WHERE conversation_id=?1)",
    ] {
        connection.execute(sql, [conversation_id])?;
    }
    Ok(())
}
