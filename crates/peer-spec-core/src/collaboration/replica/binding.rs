//! Stored replica bindings (`replica_bindings`) and the change keys of `replica_sent`.
use crate::WorkbenchError;
use crate::collaboration::protocol::scalar::{Sequence, Sha256Digest, WireUuid};
use crate::collaboration::share::LinkTarget;
use crate::collaboration::trust::MemberRole;
use rusqlite::{Connection, OptionalExtension, params};

/// A binding's lifecycle (`replica_bindings.state`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum ReplicaState {
    /// Registered at genesis; the first manifest is not materialized yet.
    Joining,
    Active,
    /// Not connected since a restart; never reconnects on its own.
    Paused,
    /// The person left; readable, not connected.
    Left,
    /// The host ended the session or the membership; readable, never reconnects.
    Ended,
}

impl ReplicaState {
    pub(crate) fn as_str(self) -> &'static str {
        match self {
            Self::Joining => "joining",
            Self::Active => "active",
            Self::Paused => "paused",
            Self::Left => "left",
            Self::Ended => "ended",
        }
    }

    fn parse(value: &str) -> rusqlite::Result<Self> {
        Ok(match value {
            "joining" => Self::Joining,
            "active" => Self::Active,
            "paused" => Self::Paused,
            "left" => Self::Left,
            "ended" => Self::Ended,
            other => return Err(invalid(format!("unknown replica state {other:?}"))),
        })
    }

    /// Whether the replica still takes the person's changes for its host.
    pub(crate) fn submits(self) -> bool {
        matches!(self, Self::Joining | Self::Active | Self::Paused)
    }
}

/// One stored binding.
#[derive(Debug, Clone)]
pub(crate) struct Binding {
    pub specification_id: String,
    pub project_id: String,
    pub target: LinkTarget,
    pub host_label: String,
    pub role: MemberRole,
    pub last: Option<(Sequence, Sha256Digest)>,
    pub state: ReplicaState,
    /// The host's repository identity from Genesis (D16); `None` when it shares none.
    pub host_repository: Option<String>,
}

impl Binding {
    pub(crate) fn session(&self) -> WireUuid {
        self.target.session
    }
}

fn invalid(message: String) -> rusqlite::Error {
    rusqlite::Error::FromSqlConversionFailure(0, rusqlite::types::Type::Text, message.into())
}

const COLUMNS: &str = "specification_id,project_id,link_target,host_label,role,last_seq,last_hash,state,host_repository";

fn row(row: &rusqlite::Row<'_>) -> rusqlite::Result<Binding> {
    let target: LinkTarget = serde_json::from_str(&row.get::<_, String>(2)?)
        .map_err(|error| invalid(error.to_string()))?;
    let role: String = row.get(4)?;
    let last_seq: Option<i64> = row.get(5)?;
    let last_hash: Option<String> = row.get(6)?;
    let last = match (last_seq, last_hash) {
        (Some(seq), Some(hash)) => Some((
            Sequence(u64::try_from(seq).map_err(|_| invalid("negative sequence".into()))?),
            Sha256Digest::parse(&hash).map_err(|error| invalid(error.to_string()))?,
        )),
        (None, None) => None,
        _ => return Err(invalid("incomplete chain position".into())),
    };
    Ok(Binding {
        specification_id: row.get(0)?,
        project_id: row.get(1)?,
        target,
        host_label: row.get(3)?,
        role: MemberRole::from_name(&role)
            .ok_or_else(|| invalid(format!("unknown role {role:?}")))?,
        last,
        state: ReplicaState::parse(&row.get::<_, String>(7)?)?,
        host_repository: row.get(8)?,
    })
}

pub(crate) fn by_session(
    connection: &Connection,
    session: WireUuid,
) -> Result<Option<Binding>, WorkbenchError> {
    Ok(connection
        .query_row(
            &format!("SELECT {COLUMNS} FROM replica_bindings WHERE session=?1"),
            [session.to_string()],
            row,
        )
        .optional()?)
}

pub(crate) fn by_specification(
    connection: &Connection,
    specification_id: &str,
) -> Result<Option<Binding>, WorkbenchError> {
    Ok(connection
        .query_row(
            &format!("SELECT {COLUMNS} FROM replica_bindings WHERE specification_id=?1"),
            [specification_id],
            row,
        )
        .optional()?)
}

pub(crate) fn session_of(
    connection: &Connection,
    specification_id: &str,
) -> Result<Option<WireUuid>, WorkbenchError> {
    let session: Option<String> = connection
        .query_row(
            "SELECT session FROM replica_bindings WHERE specification_id=?1",
            [specification_id],
            |row| row.get(0),
        )
        .optional()?;
    session
        .map(|session| {
            WireUuid::parse(&session).map_err(|_| {
                WorkbenchError::RecoveryRequired("A replica binding has an invalid session.".into())
            })
        })
        .transpose()
}

pub(crate) fn set_state(
    connection: &Connection,
    session: WireUuid,
    state: ReplicaState,
) -> Result<(), WorkbenchError> {
    connection.execute(
        "UPDATE replica_bindings SET state=?2 WHERE session=?1",
        params![session.to_string(), state.as_str()],
    )?;
    Ok(())
}

/// The guest's own checkout linked to a replica (D16): the canonical repository root, its
/// folder identity and the registered local project whose trust (D39) the link goes through;
/// `None` only for a checkout linked before schema 26.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct LinkedCheckout {
    pub path: String,
    pub identity: String,
    pub project_id: Option<String>,
}

/// The checkout linked to `specification_id`, if any.
pub(crate) fn linked_checkout(
    connection: &Connection,
    specification_id: &str,
) -> Result<Option<LinkedCheckout>, WorkbenchError> {
    Ok(connection
        .query_row(
            "SELECT path,identity,project_id FROM replica_checkouts WHERE specification_id=?1",
            [specification_id],
            |row| {
                Ok(LinkedCheckout {
                    path: row.get(0)?,
                    identity: row.get(1)?,
                    project_id: row.get(2)?,
                })
            },
        )
        .optional()?)
}

/// Links `checkout` to `specification_id`, replacing an earlier link; `None` unlinks.
pub(crate) fn set_linked_checkout(
    connection: &Connection,
    specification_id: &str,
    checkout: Option<&LinkedCheckout>,
) -> Result<(), WorkbenchError> {
    match checkout {
        Some(checkout) => connection.execute(
            "INSERT INTO replica_checkouts(specification_id,path,identity,project_id)
             VALUES(?1,?2,?3,?4)
             ON CONFLICT(specification_id) DO UPDATE SET path=excluded.path,
                identity=excluded.identity,project_id=excluded.project_id",
            params![
                specification_id,
                checkout.path,
                checkout.identity,
                checkout.project_id
            ],
        )?,
        None => connection.execute(
            "DELETE FROM replica_checkouts WHERE specification_id=?1",
            [specification_id],
        )?,
    };
    Ok(())
}

/// The key of a submitted or received change in `replica_sent`.
pub(crate) mod key {
    pub(crate) fn conversation(id: &str) -> String {
        format!("conversation:{id}")
    }
    pub(crate) fn message(id: &str) -> String {
        format!("message:{id}")
    }
    pub(crate) fn version(message: &str, version: i64) -> String {
        format!("version:{message}:{version}")
    }
    /// A chosen title, by its digest so the key stays short.
    pub(crate) fn title(conversation: &str, title: &str) -> String {
        format!(
            "title:{conversation}:{}",
            crate::files::digest(title.as_bytes())
        )
    }
    pub(crate) fn resolution(conversation: &str, resolution_version: i64) -> String {
        format!("resolution:{conversation}:{resolution_version}")
    }
    pub(crate) fn proposal(id: &str) -> String {
        format!("proposal:{id}")
    }
    /// The own agent's outcome of a message (`agent-requests`).
    pub(crate) fn outcome(message: &str, outcome: &str) -> String {
        format!("outcome:{message}:{outcome}")
    }
}

/// Records a change the host originated (or one already covered), so it is never sent.
pub(crate) fn mark_received(
    connection: &Connection,
    session: WireUuid,
    local_key: &str,
) -> Result<(), WorkbenchError> {
    connection.execute(
        "INSERT OR IGNORE INTO replica_sent(session,local_key,op) VALUES(?1,?2,NULL)",
        params![session.to_string(), local_key],
    )?;
    Ok(())
}

/// Records a change submitted under `op`, or refused locally with `refusal` (no `op`).
pub(crate) fn mark_sent(
    connection: &Connection,
    session: WireUuid,
    local_key: &str,
    op: Option<WireUuid>,
    refusal: Option<&str>,
) -> Result<(), WorkbenchError> {
    connection.execute(
        "INSERT INTO replica_sent(session,local_key,op,refusal) VALUES(?1,?2,?3,?4)
         ON CONFLICT(session,local_key) DO UPDATE SET op=excluded.op,refusal=excluded.refusal",
        params![
            session.to_string(),
            local_key,
            op.map(|op| op.to_string()),
            refusal
        ],
    )?;
    Ok(())
}

/// Whether `local_key` names a change this replica submitted (not one it received).
pub(crate) fn submitted(
    connection: &Connection,
    session: WireUuid,
    local_key: &str,
) -> Result<bool, WorkbenchError> {
    Ok(connection.query_row(
        "SELECT EXISTS(SELECT 1 FROM replica_sent WHERE session=?1 AND local_key=?2 AND op IS NOT NULL)",
        params![session.to_string(), local_key],
        |row| row.get(0),
    )?)
}

/// After the host changed a discussion: its current chosen title and resolution are the host's,
/// so neither is sent back.
pub(crate) fn mark_conversation_state(
    connection: &Connection,
    session: WireUuid,
    conversation_id: &str,
) -> Result<(), WorkbenchError> {
    let (title, origin, resolution_version): (String, String, i64) = connection.query_row(
        "SELECT title,title_origin,resolution_version FROM conversations WHERE id=?1",
        [conversation_id],
        |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
    )?;
    if origin == "user" {
        mark_received(connection, session, &key::title(conversation_id, &title))?;
    }
    mark_received(
        connection,
        session,
        &key::resolution(conversation_id, resolution_version),
    )
}
