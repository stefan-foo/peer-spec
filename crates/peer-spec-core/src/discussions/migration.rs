//! Additive scope migration preserves every draft, original anchor and message identity.
use super::retained_source;
use crate::{WorkbenchError, anchors::SourceAnchor, storage::Store};
use rusqlite::params;
use std::collections::HashMap;

/// Verifies retained evidence before adding thread ownership; conflicting evidence blocks upgrade.
pub(crate) fn upgrade_scope(store: &Store) -> Result<(), WorkbenchError> {
    let transaction = store.connection.unchecked_transaction()?;
    let invalid_owner: bool = transaction.query_row(
        "SELECT EXISTS(SELECT 1 FROM discussion_anchors a LEFT JOIN drafts d ON d.id=a.draft_id
         LEFT JOIN conversations c ON c.id=d.conversation_id WHERE d.id IS NULL
         OR (d.conversation_id IS NOT NULL AND (c.id IS NULL OR c.specification_id!=d.specification_id)))",
        [], |row| row.get(0),
    )?;
    if invalid_owner {
        return Err(WorkbenchError::RecoveryRequired(
            "A retained anchor has invalid draft or specification ownership.".into(),
        ));
    }
    let mut associations: HashMap<String, (String, String)> = HashMap::new();
    {
        let mut query = transaction.prepare("SELECT a.draft_id,d.conversation_id,a.source_revision,a.original_evidence FROM discussion_anchors a JOIN drafts d ON d.id=a.draft_id ORDER BY a.draft_id")?;
        let mut rows = query.query([])?;
        while let Some(row) = rows.next()? {
            let draft_id: String = row.get(0)?;
            let conversation_id: Option<String> = row.get(1)?;
            let revision: String = row.get(2)?;
            let evidence: String = row.get(3)?;
            let bytes = retained_source(store, &revision)?;
            let anchor = SourceAnchor::decode(&evidence, &bytes)?;
            if let Some(conversation_id) = conversation_id {
                let digest = crate::files::digest(anchor.encode()?.as_bytes());
                if let Some((_, existing)) = associations.get(&conversation_id) {
                    if existing != &digest {
                        return Err(WorkbenchError::RecoveryRequired(
                            "A conversation has conflicting original discussion anchors.".into(),
                        ));
                    }
                } else {
                    associations.insert(conversation_id, (draft_id, digest));
                }
            }
        }
    }
    transaction.execute_batch("
        ALTER TABLE drafts ADD COLUMN scope TEXT NOT NULL DEFAULT 'global' CHECK(scope IN ('global','inline'));
        ALTER TABLE conversations ADD COLUMN scope TEXT NOT NULL DEFAULT 'global' CHECK(scope IN ('global','inline'));
        ALTER TABLE conversations ADD COLUMN read_message_version INTEGER NOT NULL DEFAULT 0 CHECK(read_message_version>=0 AND read_message_version<=message_version);
        CREATE TABLE conversation_anchors (
            conversation_id TEXT PRIMARY KEY REFERENCES conversations(id),
            draft_id TEXT NOT NULL REFERENCES discussion_anchors(draft_id)
        );
        CREATE TABLE discussion_reattachments (
            request_id TEXT NOT NULL UNIQUE,
            conversation_id TEXT NOT NULL REFERENCES conversation_anchors(conversation_id),
            version INTEGER NOT NULL CHECK(version>1),
            source_revision TEXT NOT NULL,
            evidence TEXT NOT NULL,
            actor TEXT NOT NULL,
            recorded_at TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ','now')),
            PRIMARY KEY(conversation_id,version)
        );
        UPDATE drafts SET scope='inline' WHERE id IN (SELECT draft_id FROM discussion_anchors);
    ")?;
    for (conversation_id, (draft_id, _)) in associations {
        transaction.execute(
            "INSERT INTO conversation_anchors(conversation_id,draft_id) VALUES(?1,?2)",
            params![conversation_id, draft_id],
        )?;
        transaction.execute(
            "UPDATE conversations SET scope='inline' WHERE id=?1",
            [&conversation_id],
        )?;
        transaction.execute(
            "UPDATE drafts SET scope='inline' WHERE conversation_id=?1",
            [&conversation_id],
        )?;
    }
    transaction.pragma_update(None, "user_version", 7)?;
    transaction.commit()?;
    Ok(())
}
