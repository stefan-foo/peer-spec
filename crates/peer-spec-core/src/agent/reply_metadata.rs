//! Optional app metadata, separate from the agent's ordinary answer. The serialized writer
//! stages one bounded value per run and freezes it before final publication; late tools fail.
use crate::{CoreState, WorkbenchError};
use rusqlite::{Connection, params};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

pub(super) const TITLE_LIMIT: usize = 80;
pub(super) const REPLY_COUNT: usize = 3;
pub(super) const REPLY_LIMIT: usize = 120;

/// Small, replaceable title/reply hints. Absence leaves the app's existing title in place.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Metadata {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub suggested_replies: Vec<String>,
}

pub(crate) fn upgrade(connection: &Connection) -> Result<(), WorkbenchError> {
    connection.execute_batch(
        "CREATE TABLE agent_reply_metadata (
        run_id TEXT PRIMARY KEY REFERENCES agent_runs(id) ON DELETE CASCADE,
        metadata TEXT NOT NULL CHECK(json_valid(metadata)),
        frozen INTEGER NOT NULL CHECK(frozen IN(0,1)));",
    )?;
    Ok(())
}

impl Metadata {
    fn parse(value: &Value) -> Result<Self, WorkbenchError> {
        let result: Self = serde_json::from_value(value.clone())?;
        let line = |s: &str, limit| {
            !s.trim().is_empty()
                && s == s.trim()
                && s.chars().count() <= limit
                && !s.chars().any(char::is_control)
        };
        if result
            .title
            .as_deref()
            .is_some_and(|s| !line(s, TITLE_LIMIT))
            || result.suggested_replies.len() > REPLY_COUNT
            || result
                .suggested_replies
                .iter()
                .any(|s| !line(s, REPLY_LIMIT))
        {
            return Err(WorkbenchError::InvalidInput(format!(
                "Use a single-line title up to {TITLE_LIMIT} characters and up to {REPLY_COUNT} single-line suggested replies of {REPLY_LIMIT} characters each."
            )));
        }
        Ok(result)
    }
}

/// Authenticated tools call this only for their live run. Replaces hints without touching the
/// answer, conversation or final evidence. Frozen/finished runs reject changes.
pub(super) fn set(
    core: &CoreState,
    turn: &super::tools::LiveTurn,
    value: &Value,
) -> Result<Value, WorkbenchError> {
    turn.cancellation.check()?;
    let metadata = Metadata::parse(value)?;
    let state = core.writer()?;
    turn.cancellation.check()?;
    let run = super::persistence::load(&state.store.connection, &turn.run_id)?
        .ok_or_else(|| WorkbenchError::Unavailable("The run no longer exists.".into()))?;
    if !run.status.is_active() {
        return Err(WorkbenchError::Unavailable("The run has finished.".into()));
    }
    let changed = state.store.connection.execute("INSERT INTO agent_reply_metadata(run_id,metadata,frozen) VALUES(?1,?2,0)
        ON CONFLICT(run_id) DO UPDATE SET metadata=excluded.metadata WHERE agent_reply_metadata.frozen=0",
        params![turn.run_id, serde_json::to_string(&metadata)?])?;
    if changed == 0 {
        return Err(WorkbenchError::Unavailable(
            "The reply metadata is already frozen.".into(),
        ));
    }
    Ok(json!({"content":[{"type":"text","text":"Saved."}]}))
}

/// Serializes the last accepted hints against concurrent tools. Replayed publication reads the
/// same immutable value, including explicit absence when no metadata tool was called.
pub(super) fn freeze(core: &CoreState, run_id: &str) -> Result<Metadata, WorkbenchError> {
    let mut state = core.writer()?;
    let transaction = state.store.connection.transaction()?;
    transaction.execute(
        "INSERT INTO agent_reply_metadata(run_id,metadata,frozen) VALUES(?1,'{}',1)
        ON CONFLICT(run_id) DO UPDATE SET frozen=1",
        [run_id],
    )?;
    let value: String = transaction.query_row(
        "SELECT metadata FROM agent_reply_metadata WHERE run_id=?1",
        [run_id],
        |r| r.get(0),
    )?;
    transaction.commit()?;
    Ok(serde_json::from_str(&value)?)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn metadata_is_optional_bounded_and_explicit() {
        assert!(Metadata::parse(&json!({})).unwrap().title.is_none());
        assert!(
            Metadata::parse(&json!({"title":"A title","suggested_replies":["Apply it"]})).is_ok()
        );
        for value in [
            json!({"title":" "}),
            json!({"title":"a\nb"}),
            json!({"title":"x".repeat(81)}),
            json!({"suggested_replies":["a","b","c","d"]}),
            json!({"suggested_replies":["x".repeat(121)]}),
            json!({"unknown":true}),
        ] {
            assert!(Metadata::parse(&value).is_err(), "{value}");
        }
    }
}
