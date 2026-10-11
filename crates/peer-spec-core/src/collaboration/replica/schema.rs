//! The guest replica's tables (SPEC-009 revision 2026-10-10, "Guest replica", WP-C).
use crate::WorkbenchError;
use rusqlite::Connection;

/// Schema 21 → 22: the guest replica's binding, members, current source manifest, outbox and
/// the record of local changes already sent or received. Only new tables; no existing row
/// changes. Builds before schema 22 refuse an upgraded store as newer.
///
/// - `replica_bindings`: one joined specification, bound to its host session. `link_target` is the
///   JSON [`LinkTarget`](crate::collaboration::share::LinkTarget) the link reconnects from;
///   `last_seq`/`last_hash` are the applied chain position (both absent before genesis).
/// - `replica_members`: the session's member identities mapped to people; the own member maps
///   to `self`. A removed member stays recorded as `revoked` so its earlier records keep their
///   author.
/// - `replica_files`: the latest published source manifest.
/// - `replica_outbox`: explicitly submitted commands not yet answered, oldest first by rowid.
/// - `replica_sent`: local changes already submitted (`op` names the command) and host-originated
///   changes already applied (`op` NULL), keyed by a change key, so nothing is sent twice and
///   nothing the host sent is sent back. `refusal` keeps the host's or the replica's reason when
///   a submitted change was refused.
pub(crate) fn upgrade_to_22(connection: &Connection) -> Result<(), WorkbenchError> {
    connection.execute_batch(
        "CREATE TABLE replica_bindings (
            specification_id TEXT PRIMARY KEY REFERENCES specifications(id),
            project_id TEXT NOT NULL REFERENCES projects(id),
            session TEXT NOT NULL UNIQUE CHECK(length(session)=36),
            link_target TEXT NOT NULL CHECK(json_valid(link_target)),
            host_label TEXT NOT NULL CHECK(length(trim(host_label))>0),
            role TEXT NOT NULL CHECK(role IN ('viewer','commenter','editor')),
            last_seq INTEGER CHECK(last_seq IS NULL OR (typeof(last_seq)='integer' AND last_seq>=0)),
            last_hash TEXT CHECK(last_hash IS NULL OR (length(last_hash)=64 AND last_hash NOT GLOB '*[^0-9a-f]*')),
            state TEXT NOT NULL CHECK(state IN ('joining','active','paused','left','ended')),
            CHECK((last_seq IS NULL)=(last_hash IS NULL))
         );
         CREATE TABLE replica_members (
            session TEXT NOT NULL REFERENCES replica_bindings(session),
            member TEXT NOT NULL CHECK(length(member)=36),
            person_id TEXT NOT NULL REFERENCES people(id),
            role TEXT NOT NULL CHECK(role IN ('viewer','commenter','editor','revoked')),
            PRIMARY KEY(session,member)
         );
         CREATE TABLE replica_files (
            session TEXT NOT NULL REFERENCES replica_bindings(session),
            relative_path TEXT NOT NULL,
            digest TEXT NOT NULL CHECK(length(digest)=64 AND digest NOT GLOB '*[^0-9a-f]*'),
            size INTEGER NOT NULL CHECK(typeof(size)='integer' AND size>=0),
            PRIMARY KEY(session,relative_path)
         );
         CREATE TABLE replica_outbox (
            op TEXT PRIMARY KEY CHECK(length(op)=36),
            session TEXT NOT NULL REFERENCES replica_bindings(session),
            kind TEXT NOT NULL,
            input TEXT NOT NULL CHECK(json_valid(input)),
            created_at_ms INTEGER NOT NULL CHECK(typeof(created_at_ms)='integer' AND created_at_ms>=0)
         );
         CREATE INDEX replica_outbox_session ON replica_outbox(session);
         CREATE TABLE replica_sent (
            session TEXT NOT NULL REFERENCES replica_bindings(session),
            local_key TEXT NOT NULL,
            op TEXT CHECK(op IS NULL OR length(op)=36),
            refusal TEXT,
            PRIMARY KEY(session,local_key)
         );",
    )?;
    Ok(())
}

/// Schema 23 → 24 (D16, WP-G): the host's repository identity from Genesis and the guest's own
/// checkout linked to a replica. One added nullable column and one new table; no existing row
/// changes (replicas joined before keep no host identity until they join again). Builds before
/// schema 24 refuse an upgraded store as newer.
///
/// - `replica_bindings.host_repository`: the host's root-commit identity, lowercase hex, or
///   NULL when the host shares none.
/// - `replica_checkouts`: at most one linked checkout per replica specification: the canonical
///   repository root and its folder identity (`files::canonical_directory`), so a replaced folder
///   is refused rather than read.
pub(crate) fn upgrade_to_24(connection: &Connection) -> Result<(), WorkbenchError> {
    connection.execute_batch(
        "ALTER TABLE replica_bindings ADD COLUMN host_repository TEXT
            CHECK(host_repository IS NULL OR (length(host_repository) IN (40,64)
                AND host_repository NOT GLOB '*[^0-9a-f]*'));
         CREATE TABLE replica_checkouts (
            specification_id TEXT PRIMARY KEY REFERENCES replica_bindings(specification_id),
            path TEXT NOT NULL CHECK(length(path)>0),
            identity TEXT NOT NULL CHECK(length(identity)>0)
         );",
    )?;
    Ok(())
}

/// Schema 25 → 26 (D16, known gap "linked checkout skips project trust"): a linked checkout
/// names the registered project whose trust it goes through (`replica_checkouts.project_id`).
/// The agents of a joined specification read the linked checkout, so the project trust gate
/// (D39) applies to it as to a registered project: only a checkout whose repository root is that
/// of an opened, trusted local project can be linked, and new agent turns are refused once that
/// project is untrusted or closed. One added nullable column; no existing row changes. A
/// checkout linked before schema 26 has no project and refuses agent turns until the person
/// links it again. Builds before schema 26 refuse an upgraded store as newer.
pub(crate) fn upgrade_to_26(connection: &Connection) -> Result<(), WorkbenchError> {
    connection.execute_batch(
        "ALTER TABLE replica_checkouts ADD COLUMN project_id TEXT REFERENCES projects(id);",
    )?;
    Ok(())
}
