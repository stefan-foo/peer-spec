//! Local history: this device's limited, clearable record of text document versions (SPEC-024
//! design §26, D47, D48, ADR-009).
//!
//! Every own change (`own_changes`) and every accepted agent change (`review`'s completion, which
//! every acceptance path ends in) appends entries naming the file's before and after objects.
//! History is not evidence: per document it keeps the entries of the last
//! [`MAXIMUM_DAYS`] local days on which the document changed and at most [`MAXIMUM_ENTRIES`],
//! and store-wide the objects only it keeps stay within [`STORE_CAP`]. Clearing deletes entries;
//! storage maintenance then sweeps the objects nothing else references. Nothing is recorded for a
//! specification shared to this device as a guest (D49), and history is never replicated.
//!
//! Dependency direction: leaf over SQLite and the object store layout; uses
//! `storage_maintenance` to tell which objects only history keeps. Used by `own_changes` and
//! `review`.
use crate::collaboration::replica::{self, Authority};
use crate::review::{Entry, EntryKind, ProposalOrigin, ProposalSummary};
use crate::{Workbench, WorkbenchError, files, storage};
use rusqlite::{Connection, OptionalExtension, TransactionBehavior, params};
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};
use std::path::Path;

/// The `local_history` table (schema 43). `undoes` links an Undo to the entry it inverts and a
/// Redo to its Undo; retention and the store cap drop linked entries together. `before_size` and
/// `after_size` are the stored objects' sizes when the entry was appended (`NULL` for an absent
/// side), so the store cap reads no files on each write.
pub(crate) const SCHEMA: &str = "
CREATE TABLE local_history (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    specification_id TEXT NOT NULL,
    relative_path TEXT NOT NULL,
    recorded_at TEXT NOT NULL,
    local_day TEXT NOT NULL,
    kind TEXT NOT NULL CHECK (kind IN ('OwnChange','Undo','Redo','Restore','AgentChange')),
    person_id TEXT,
    proposal_id TEXT,
    conversation_id TEXT,
    summary TEXT NOT NULL CHECK (length(summary) <= 200),
    before_digest TEXT,
    after_digest TEXT,
    undoes INTEGER,
    before_size INTEGER,
    after_size INTEGER
);
CREATE INDEX local_history_document ON local_history (specification_id, relative_path, id);";

/// Per document, entries of at most this many most recent distinct local days are kept (D48).
pub(crate) const MAXIMUM_DAYS: i64 = 5;
/// Per document, at most this many newest entries are kept (D48).
pub(crate) const MAXIMUM_ENTRIES: i64 = 100;
/// The total size of the distinct objects only local history references (design §26).
pub(crate) const STORE_CAP: u64 = 256 * 1024 * 1024;
/// The longest summary, in characters.
pub(crate) const SUMMARY_LIMIT: usize = 200;

/// What kind of change an entry records.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub enum HistoryKind {
    /// A person's direct edit, tweak or arrangement.
    OwnChange,
    /// The inverse of an own change or restore (`undoes` names it).
    Undo,
    /// An undone change written again (`undoes` names the undo entry).
    Redo,
    /// An earlier version written again.
    Restore,
    /// An accepted agent change (`proposal_id` and `conversation_id` name it).
    AgentChange,
}

impl HistoryKind {
    fn stored(self) -> &'static str {
        match self {
            Self::OwnChange => "OwnChange",
            Self::Undo => "Undo",
            Self::Redo => "Redo",
            Self::Restore => "Restore",
            Self::AgentChange => "AgentChange",
        }
    }

    pub(crate) fn parse(stored: &str) -> Result<Self, WorkbenchError> {
        [
            Self::OwnChange,
            Self::Undo,
            Self::Redo,
            Self::Restore,
            Self::AgentChange,
        ]
        .into_iter()
        .find(|kind| kind.stored() == stored)
        .ok_or_else(|| {
            WorkbenchError::RecoveryRequired(format!(
                "A local history entry has the unknown kind \"{stored}\"."
            ))
        })
    }
}

/// An entry to append. Digests are object digests; `None` means the file was absent on that
/// side (added or deleted).
pub(crate) struct NewEntry<'a> {
    pub specification_id: &'a str,
    pub relative_path: &'a str,
    pub kind: HistoryKind,
    pub person_id: Option<&'a str>,
    pub proposal_id: Option<&'a str>,
    pub conversation_id: Option<&'a str>,
    pub summary: &'a str,
    pub before_digest: Option<&'a str>,
    pub after_digest: Option<&'a str>,
    pub undoes: Option<i64>,
}

/// When an entry is recorded: UTC time (RFC 3339) and the device's local date. `None` fields
/// are taken from the clock when the entry is inserted.
#[derive(Clone, Debug, Default)]
pub(crate) struct RecordedAt {
    pub at: Option<String>,
    pub local_day: Option<String>,
}

/// Appends `entry` inside the caller's open transaction and applies the document's retention.
/// `directory` is the data directory, whose object store gives the sides' sizes. Returns the new
/// entry's id. A summary longer than [`SUMMARY_LIMIT`] characters is refused.
pub(crate) fn append(
    connection: &Connection,
    directory: &Path,
    entry: &NewEntry<'_>,
) -> Result<i64, WorkbenchError> {
    append_at(connection, directory, entry, &RecordedAt::default())
}

/// [`append`] at an explicit time (tests and the debug clock override).
pub(crate) fn append_at(
    connection: &Connection,
    directory: &Path,
    entry: &NewEntry<'_>,
    recorded: &RecordedAt,
) -> Result<i64, WorkbenchError> {
    if entry.summary.chars().count() > SUMMARY_LIMIT {
        return Err(WorkbenchError::InvalidInput(format!(
            "A version summary has at most {SUMMARY_LIMIT} characters."
        )));
    }
    let size = |digest: Option<&str>| -> Result<Option<i64>, WorkbenchError> {
        digest
            .map(|digest| {
                i64::try_from(object_size(directory, digest)?).map_err(|_| {
                    WorkbenchError::Limit("A stored version is too large to record.".into())
                })
            })
            .transpose()
    };
    let id = connection.query_row(
        "INSERT INTO local_history(specification_id,relative_path,recorded_at,local_day,kind,
             person_id,proposal_id,conversation_id,summary,before_digest,after_digest,undoes,
             before_size,after_size)
         VALUES(?1,?2,COALESCE(?3,strftime('%Y-%m-%dT%H:%M:%SZ','now')),
             COALESCE(?4,date('now','localtime')),?5,?6,?7,?8,?9,?10,?11,?12,?13,?14)
         RETURNING id",
        params![
            entry.specification_id,
            entry.relative_path,
            recorded.at,
            recorded.local_day,
            entry.kind.stored(),
            entry.person_id,
            entry.proposal_id,
            entry.conversation_id,
            entry.summary,
            entry.before_digest,
            entry.after_digest,
            entry.undoes,
            size(entry.before_digest)?,
            size(entry.after_digest)?
        ],
        |row| row.get(0),
    )?;
    retain_document(connection, entry.specification_id, entry.relative_path)?;
    Ok(id)
}

/// Deletes the document's entries outside the days and count limits (D48), together with every
/// entry linked to one of them by `undoes` (an Undo and the entry it inverts, a Redo and its
/// Undo), so an undone entry never stays without its Undo or the other way round.
fn retain_document(
    connection: &Connection,
    specification_id: &str,
    relative_path: &str,
) -> Result<(), WorkbenchError> {
    connection.execute(
        "WITH RECURSIVE dropped(id) AS (
             SELECT id FROM local_history WHERE specification_id=?1 AND relative_path=?2 AND (
                 local_day NOT IN (SELECT DISTINCT local_day FROM local_history
                     WHERE specification_id=?1 AND relative_path=?2
                     ORDER BY local_day DESC LIMIT ?3)
                 OR id NOT IN (SELECT id FROM local_history
                     WHERE specification_id=?1 AND relative_path=?2 ORDER BY id DESC LIMIT ?4))
             UNION
             SELECT h.id FROM local_history h JOIN dropped d ON h.undoes=d.id
             UNION
             SELECT h.undoes FROM local_history h JOIN dropped d ON h.id=d.id
                 WHERE h.undoes IS NOT NULL)
         DELETE FROM local_history WHERE id IN (SELECT id FROM dropped)",
        params![
            specification_id,
            relative_path,
            MAXIMUM_DAYS,
            MAXIMUM_ENTRIES
        ],
    )?;
    Ok(())
}

/// `text` cut to at most [`SUMMARY_LIMIT`] characters, ending with "…" when cut.
pub(crate) fn bounded_summary(text: &str) -> String {
    if text.chars().count() <= SUMMARY_LIMIT {
        return text.to_owned();
    }
    let mut cut: String = text.chars().take(SUMMARY_LIMIT - 1).collect();
    cut.push('…');
    cut
}

/// Whether `specification_id` is shared to this device as a guest, which records no history.
pub(crate) fn is_guest_replica(
    connection: &Connection,
    specification_id: &str,
) -> Result<bool, WorkbenchError> {
    Ok(matches!(
        replica::authority(connection, specification_id)?,
        Authority::Replica { .. }
    ))
}

/// Appends one `AgentChange` entry per changed text file of an accepted proposal (the entries
/// its operation applied), inside the transaction that settles the acceptance. A rename records
/// the new path with the old one in its summary. Nothing is recorded on a guest's replica.
pub(crate) fn record_agent_changes(
    connection: &Connection,
    directory: &Path,
    summary: &ProposalSummary,
    entries: &[Entry],
) -> Result<(), WorkbenchError> {
    if is_guest_replica(connection, &summary.specification_id)? {
        return Ok(());
    }
    let action = match &summary.origin {
        ProposalOrigin::LocalRun { .. } => "Agent change".to_owned(),
        ProposalOrigin::PeerPublication { publication } => {
            format!("Agent change ({})", publication.agent_model)
        }
        ProposalOrigin::Revert { .. } => "Agent change reverted".to_owned(),
    };
    let renamed = crate::review::rename_pairs(entries);
    for (index, entry) in entries.iter().enumerate() {
        if !files::is_editable_text(&entry.relative_path)
            || renamed.iter().any(|(deleted, _)| *deleted == index)
        {
            continue;
        }
        let renamed_from = renamed
            .iter()
            .find(|(_, added)| *added == index)
            .map(|(deleted, _)| &entries[*deleted]);
        let text = match (renamed_from, entry.kind) {
            (Some(old), _) => format!("{action}: renamed from {}", old.relative_path),
            (None, EntryKind::Modified) => action.clone(),
            (None, EntryKind::Added) => format!("{action}: added"),
            (None, EntryKind::Deleted) => format!("{action}: deleted"),
        };
        append(
            connection,
            directory,
            &NewEntry {
                specification_id: &summary.specification_id,
                relative_path: &entry.relative_path,
                kind: HistoryKind::AgentChange,
                person_id: None,
                proposal_id: Some(&summary.proposal_id),
                conversation_id: Some(&summary.conversation_id),
                summary: &bounded_summary(&text),
                // A renamed file's earlier version is the old path's bytes.
                before_digest: renamed_from.map_or(entry.before_digest.as_deref(), |old| {
                    old.before_digest.as_deref()
                }),
                after_digest: entry.after_digest.as_deref(),
                undoes: None,
            },
        )?;
    }
    Ok(())
}

/// Keeps the objects only local history references within [`STORE_CAP`], deleting the oldest
/// entries across documents first, in one transaction. Runs outside any open transaction.
/// Returns how many entries were dropped.
pub(crate) fn enforce_store_cap(
    connection: &Connection,
    directory: &Path,
) -> Result<usize, WorkbenchError> {
    enforce_store_cap_within(connection, directory, STORE_CAP)
}

/// [`enforce_store_cap`] with an explicit cap (tests use small ones).
///
/// Sizes come from the entries' recorded sizes, so a write within the cap reads no file; only an
/// entry appended without them (a store seeded outside [`append`]) has its objects measured.
pub(crate) fn enforce_store_cap_within(
    connection: &Connection,
    directory: &Path,
    cap: u64,
) -> Result<usize, WorkbenchError> {
    let transaction =
        rusqlite::Transaction::new_unchecked(connection, TransactionBehavior::Immediate)?;
    // Every object history names, shared or not, bounds what it keeps alone.
    let (named, unmeasured): (i64, i64) = transaction.query_row(
        "SELECT COALESCE(SUM(size),0),COUNT(*)-COUNT(size) FROM (
             SELECT MAX(size) AS size FROM (
                 SELECT before_digest AS digest,before_size AS size FROM local_history
                 UNION ALL SELECT after_digest,after_size FROM local_history)
             WHERE digest IS NOT NULL GROUP BY digest)",
        [],
        |row| Ok((row.get(0)?, row.get(1)?)),
    )?;
    if unmeasured == 0 && u64::try_from(named).is_ok_and(|named| named <= cap) {
        return Ok(0);
    }
    let rows = transaction
        .prepare(
            "SELECT id,undoes,before_digest,before_size,after_digest,after_size
             FROM local_history ORDER BY id",
        )?
        .query_map([], |row| {
            Ok(CapRow {
                id: row.get(0)?,
                undoes: row.get(1)?,
                sides: [
                    side(row.get(2)?, row.get(3)?),
                    side(row.get(4)?, row.get(5)?),
                ],
            })
        })?
        .collect::<Result<Vec<_>, _>>()?;
    let mut sizes: HashMap<&str, u64> = HashMap::new();
    let mut references: HashMap<&str, usize> = HashMap::new();
    for (digest, size) in rows.iter().flat_map(|row| row.sides.iter().flatten()) {
        let size = match size {
            Some(size) => *size,
            None => object_size(directory, digest)?,
        };
        let known = sizes.entry(digest.as_str()).or_default();
        *known = (*known).max(size);
        *references.entry(digest.as_str()).or_default() += 1;
    }
    if sizes.values().sum::<u64>() <= cap {
        return Ok(0);
    }
    let shared = crate::storage_maintenance::referenced_outside_local_history(&transaction)?;
    let mut total: u64 = sizes
        .iter()
        .filter(|(digest, _)| !shared.contains(**digest))
        .map(|(_, size)| size)
        .sum();
    let index: HashMap<i64, &CapRow> = rows.iter().map(|row| (row.id, row)).collect();
    let mut inverted_by: HashMap<i64, Vec<i64>> = HashMap::new();
    for row in &rows {
        if let Some(target) = row.undoes {
            inverted_by.entry(target).or_default().push(row.id);
        }
    }
    let mut dropped = HashSet::new();
    for row in &rows {
        if total <= cap {
            break;
        }
        // The entry goes with every entry `undoes` links it to (D48 retention keeps them whole).
        let mut pending = vec![row.id];
        while let Some(id) = pending.pop() {
            let Some(linked) = index.get(&id) else {
                continue;
            };
            if !dropped.insert(id) {
                continue;
            }
            for (digest, _) in linked.sides.iter().flatten() {
                let count = references.get_mut(digest.as_str()).ok_or_else(|| {
                    WorkbenchError::RecoveryRequired("Local history counts differ.".into())
                })?;
                *count -= 1;
                if *count == 0 && !shared.contains(digest) {
                    total -= sizes[digest.as_str()];
                }
            }
            pending.extend(linked.undoes);
            pending.extend(inverted_by.get(&id).into_iter().flatten());
        }
    }
    let mut delete = transaction.prepare("DELETE FROM local_history WHERE id=?1")?;
    for id in &dropped {
        delete.execute([id])?;
    }
    drop(delete);
    transaction.commit()?;
    Ok(dropped.len())
}

/// One entry as the store cap sees it: its link and each side's digest with its recorded size.
struct CapRow {
    id: i64,
    undoes: Option<i64>,
    sides: [Option<(String, Option<u64>)>; 2],
}

/// A side of an entry: `None` when the file was absent; a negative size is not recorded.
fn side(digest: Option<String>, size: Option<i64>) -> Option<(String, Option<u64>)> {
    digest.map(|digest| (digest, size.and_then(|size| u64::try_from(size).ok())))
}

/// Applies every document's retention and the store cap (start-up maintenance, design §26).
pub(crate) fn enforce_limits(
    connection: &Connection,
    directory: &Path,
) -> Result<(), WorkbenchError> {
    let documents = connection
        .prepare("SELECT DISTINCT specification_id,relative_path FROM local_history")?
        .query_map([], |row| {
            Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?))
        })?
        .collect::<Result<Vec<_>, _>>()?;
    {
        let transaction =
            rusqlite::Transaction::new_unchecked(connection, TransactionBehavior::Immediate)?;
        for (specification_id, relative_path) in &documents {
            retain_document(&transaction, specification_id, relative_path)?;
        }
        transaction.commit()?;
    }
    enforce_store_cap(connection, directory)?;
    Ok(())
}

/// The size of a stored object, or 0 when it is no longer stored.
fn object_size(directory: &Path, digest: &str) -> Result<u64, WorkbenchError> {
    match std::fs::metadata(storage::object_path(directory, digest)?) {
        Ok(metadata) => Ok(metadata.len()),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(0),
        Err(error) => Err(error.into()),
    }
}

/// Whether a stored object exists.
fn stored(directory: &Path, digest: &str) -> Result<bool, WorkbenchError> {
    match std::fs::metadata(storage::object_path(directory, digest)?) {
        Ok(_) => Ok(true),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(false),
        Err(error) => Err(error.into()),
    }
}

/// One stored entry.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct HistoryEntry {
    pub id: i64,
    pub specification_id: String,
    pub relative_path: String,
    pub kind: HistoryKind,
    pub person_id: Option<String>,
    pub proposal_id: Option<String>,
    pub conversation_id: Option<String>,
    /// UTC, RFC 3339.
    pub recorded_at: String,
    /// The device's local time of `recorded_at`, `YYYY-MM-DD HH:MM`.
    pub recorded_local: String,
    pub summary: String,
    pub before_digest: Option<String>,
    pub after_digest: Option<String>,
    pub undoes: Option<i64>,
}

const ENTRY_COLUMNS: &str = "id,specification_id,relative_path,kind,person_id,proposal_id,
    conversation_id,recorded_at,strftime('%Y-%m-%d %H:%M',recorded_at,'localtime'),summary,
    before_digest,after_digest,undoes";

fn read_entry(row: &rusqlite::Row<'_>) -> rusqlite::Result<(HistoryEntry, String)> {
    Ok((
        HistoryEntry {
            id: row.get(0)?,
            specification_id: row.get(1)?,
            relative_path: row.get(2)?,
            // Replaced by the parsed kind below; the stored text is returned beside it.
            kind: HistoryKind::OwnChange,
            person_id: row.get(4)?,
            proposal_id: row.get(5)?,
            conversation_id: row.get(6)?,
            recorded_at: row.get(7)?,
            recorded_local: row.get(8)?,
            summary: row.get(9)?,
            before_digest: row.get(10)?,
            after_digest: row.get(11)?,
            undoes: row.get(12)?,
        },
        row.get(3)?,
    ))
}

fn parsed((mut entry, kind): (HistoryEntry, String)) -> Result<HistoryEntry, WorkbenchError> {
    entry.kind = HistoryKind::parse(&kind)?;
    Ok(entry)
}

/// The entry `id`, or `None` when it was dropped or cleared.
pub(crate) fn entry(
    connection: &Connection,
    id: i64,
) -> Result<Option<HistoryEntry>, WorkbenchError> {
    connection
        .query_row(
            &format!("SELECT {ENTRY_COLUMNS} FROM local_history WHERE id=?1"),
            [id],
            read_entry,
        )
        .optional()?
        .map(parsed)
        .transpose()
}

/// The undo entry that currently undoes `entry_id`: the newest `Undo` naming it that no `Redo`
/// names. `None` when the entry is not undone.
pub(crate) fn active_undo(
    connection: &Connection,
    entry_id: i64,
) -> Result<Option<i64>, WorkbenchError> {
    Ok(connection
        .query_row(
            "SELECT u.id FROM local_history u WHERE u.kind='Undo' AND u.undoes=?1
               AND NOT EXISTS(SELECT 1 FROM local_history r WHERE r.kind='Redo' AND r.undoes=u.id)
             ORDER BY u.id DESC LIMIT 1",
            [entry_id],
            |row| row.get(0),
        )
        .optional()?)
}

/// Which entries [`Workbench::clear_local_history`] removes.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub enum HistoryScope {
    /// One document's entries (Version history's Clear history…).
    Document {
        specification_id: String,
        relative_path: String,
    },
    /// Every entry (Settings → Storage).
    All,
}

/// One kept version of a document, newest first in [`VersionHistory`].
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct VersionEntry {
    pub entry_id: i64,
    pub kind: HistoryKind,
    /// The person of an own change (`self` for this device's person); `None` for an agent change.
    pub person_id: Option<String>,
    /// The accepted proposal of an agent change; its discussion is `conversation_id`.
    pub proposal_id: Option<String>,
    pub conversation_id: Option<String>,
    /// UTC, RFC 3339.
    pub recorded_at: String,
    pub summary: String,
    /// The file's revision before and after; `None` when the file was absent on that side.
    pub before_revision: Option<String>,
    pub after_revision: Option<String>,
    /// Whether both sides' bytes are still stored (an absent side counts as stored).
    pub stored: bool,
    /// An own change or restore that an undo currently inverts.
    pub undone: bool,
}

/// The oldest kept version: the oldest entry's before side.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct OldestVersion {
    pub entry_id: i64,
    pub revision: String,
    pub stored: bool,
}

/// A document's kept versions (design §26): the entries newest first and the oldest kept version
/// (`None` without entries or when the oldest entry added the file).
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct VersionHistory {
    pub entries: Vec<VersionEntry>,
    pub oldest: Option<OldestVersion>,
}

fn version_history(
    connection: &Connection,
    directory: &Path,
    specification_id: &str,
    relative_path: &str,
) -> Result<VersionHistory, WorkbenchError> {
    let rows = connection
        .prepare(&format!(
            "SELECT {ENTRY_COLUMNS} FROM local_history
             WHERE specification_id=?1 AND relative_path=?2 ORDER BY id DESC"
        ))?
        .query_map(params![specification_id, relative_path], read_entry)?
        .collect::<Result<Vec<_>, _>>()?;
    let undone: HashSet<i64> = connection
        .prepare(
            "SELECT u.undoes FROM local_history u
             WHERE u.kind='Undo' AND u.specification_id=?1 AND u.relative_path=?2
               AND NOT EXISTS(SELECT 1 FROM local_history r WHERE r.kind='Redo' AND r.undoes=u.id)",
        )?
        .query_map(params![specification_id, relative_path], |row| row.get(0))?
        .collect::<Result<_, _>>()?;
    let is_stored = |digest: &Option<String>| -> Result<bool, WorkbenchError> {
        digest
            .as_deref()
            .map_or(Ok(true), |digest| stored(directory, digest))
    };
    let mut entries = Vec::with_capacity(rows.len());
    for row in rows {
        let entry = parsed(row)?;
        entries.push(VersionEntry {
            stored: is_stored(&entry.before_digest)? && is_stored(&entry.after_digest)?,
            undone: undone.contains(&entry.id),
            entry_id: entry.id,
            kind: entry.kind,
            person_id: entry.person_id,
            proposal_id: entry.proposal_id,
            conversation_id: entry.conversation_id,
            recorded_at: entry.recorded_at,
            summary: entry.summary,
            before_revision: entry.before_digest,
            after_revision: entry.after_digest,
        });
    }
    let oldest = match entries.last() {
        Some(VersionEntry {
            entry_id,
            before_revision: Some(revision),
            ..
        }) => Some(OldestVersion {
            entry_id: *entry_id,
            stored: stored(directory, revision)?,
            revision: revision.clone(),
        }),
        _ => None,
    };
    Ok(VersionHistory { entries, oldest })
}

/// Deletes the entries of `scope` in one transaction and returns the size of the objects that no
/// longer have a reference (maintenance sweeps them).
fn clear(
    connection: &Connection,
    directory: &Path,
    scope: &HistoryScope,
) -> Result<u64, WorkbenchError> {
    let transaction =
        rusqlite::Transaction::new_unchecked(connection, TransactionBehavior::Immediate)?;
    let (filter, arguments): (&str, Vec<&str>) = match scope {
        HistoryScope::Document {
            specification_id,
            relative_path,
        } => (
            "WHERE specification_id=?1 AND relative_path=?2",
            vec![specification_id, relative_path],
        ),
        HistoryScope::All => ("", Vec::new()),
    };
    let mut removed = HashSet::new();
    {
        let mut query = transaction.prepare(&format!(
            "SELECT before_digest,after_digest FROM local_history {filter}"
        ))?;
        let mut rows = query.query(rusqlite::params_from_iter(&arguments))?;
        while let Some(row) = rows.next()? {
            removed.extend(row.get::<_, Option<String>>(0)?);
            removed.extend(row.get::<_, Option<String>>(1)?);
        }
    }
    transaction.execute(
        &format!("DELETE FROM local_history {filter}"),
        rusqlite::params_from_iter(&arguments),
    )?;
    let kept = history_digests(&transaction)?;
    let shared = crate::storage_maintenance::referenced_outside_local_history(&transaction)?;
    let mut freed = 0;
    for digest in removed.difference(&kept) {
        if !shared.contains(digest) {
            freed += object_size(directory, digest)?;
        }
    }
    transaction.commit()?;
    Ok(freed)
}

/// Every object local history names.
fn history_digests(connection: &Connection) -> Result<HashSet<String>, WorkbenchError> {
    let mut digests = HashSet::new();
    let mut query = connection.prepare("SELECT before_digest,after_digest FROM local_history")?;
    let mut rows = query.query([])?;
    while let Some(row) = rows.next()? {
        digests.extend(row.get::<_, Option<String>>(0)?);
        digests.extend(row.get::<_, Option<String>>(1)?);
    }
    Ok(digests)
}

impl Workbench {
    /// The kept versions of a document of this device, newest first (design §26). Reads records
    /// through the read pool and checks which objects are still stored; changes nothing.
    pub fn version_history(
        &self,
        specification_id: &str,
        relative_path: &str,
    ) -> Result<VersionHistory, WorkbenchError> {
        let reads = self.core.reads()?;
        version_history(
            &reads,
            self.core.directory(),
            specification_id,
            relative_path,
        )
    }

    /// Deletes the local history entries of `scope` (Clear history…) and returns the size of the
    /// stored copies that nothing else uses any more; storage maintenance removes them. Files,
    /// discussions, change cards and proposals are untouched; the undo stacks of open documents
    /// then refuse with "No longer in history".
    pub fn clear_local_history(&self, scope: &HistoryScope) -> Result<u64, WorkbenchError> {
        let state = self.writer()?;
        clear(&state.store.connection, &state.store.directory, scope)
    }

    /// The size of the stored copies only local history keeps (Settings → Storage).
    pub fn local_history_size(&self) -> Result<u64, WorkbenchError> {
        let reads = self.core.reads()?;
        let shared = crate::storage_maintenance::referenced_outside_local_history(&reads)?;
        let mut size = 0;
        for digest in history_digests(&reads)?.difference(&shared) {
            size += object_size(self.core.directory(), digest)?;
        }
        Ok(size)
    }
}

#[cfg(test)]
#[path = "local_history_tests.rs"]
mod tests;
