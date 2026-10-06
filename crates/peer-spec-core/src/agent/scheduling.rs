//! Durable specification editing queues. Submission owns input; dispatch owns fresh source and provider capacity.
//! Mode selections preserve existing work; presentation never infers approval or replays uncertain turns.
use super::{
    AgentActionIntent, AgentCaptureState, AgentChoice, AgentConfiguration, AgentRun,
    AgentRunStatus, Capability, CapturedRequest, ModelRef, TurnPreparation, capture, continuity,
    ownership, persistence,
};
use crate::{
    Cancellation, ChangeKind, SettingsArea, Workbench, WorkbenchError, WriterSection,
    storage::Store,
};
pub(super) use commands::{Enqueued, QueuedRequest};
use rusqlite::{OptionalExtension, params};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::sync::{Arc, Condvar, Mutex};
use std::thread::JoinHandle;

mod commands;
mod context;
mod dispatch;
mod presentation;
mod state;
mod types;
pub(super) use context::worker_context;
pub(crate) use dispatch::{QueueWakeups, SchedulingRuntime};
pub use presentation::{QueueBlocker, QueueBlockerKind};
pub(crate) use state::{
    SCHEMA, activate, publish_editing, require_source_authority, settle_mode_transition,
};
use state::{activity, settlement, source_receipt};
pub(super) use state::{
    claim_parallel_dispatch, generation, options, options_at, origin_job_receipts,
    require_available, require_dispatch, require_editing_admission,
};
pub use types::*;
fn encoded<T: Serialize>(value: &T) -> Result<String, WorkbenchError> {
    Ok(serde_json::to_string(value)?.trim_matches('"').to_owned())
}
fn decoded<T: serde::de::DeserializeOwned>(value: String) -> Result<T, WorkbenchError> {
    Ok(serde_json::from_value(serde_json::Value::String(value))?)
}
fn stale() -> WorkbenchError {
    WorkbenchError::Conflict(
        "Editing activity changed. Refresh and retry the displayed version.".into(),
    )
}
/// Advances the specification's queue revision so clients comparing it observe the change.
fn bump_revision(connection: &rusqlite::Connection, id: &str) -> Result<(), WorkbenchError> {
    connection.execute(
        "UPDATE editing_specs SET revision=revision+1 WHERE specification_id=?1",
        [id],
    )?;
    Ok(())
}
/// Pauses the specification's queue with a visible reason and advances its revision.
fn pause_queue(
    connection: &rusqlite::Connection,
    id: &str,
    reason: &str,
) -> Result<(), WorkbenchError> {
    connection.execute(
        "UPDATE editing_specs SET paused=1,reason=?2,revision=revision+1 WHERE specification_id=?1",
        params![id, reason],
    )?;
    Ok(())
}

#[cfg(test)]
mod tests;
