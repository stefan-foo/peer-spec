//! Bounded provider-reported work evidence, retained independently of mutable run previews.
//! Adapters report item lifecycle events; this module owns bounds, observation times and persistence.
use super::{persistence, unavailable};
use crate::{CoreState, Workbench, WorkbenchError};
use rusqlite::{Connection, OptionalExtension, params};
use serde::{Deserialize, Serialize};

pub(super) const STEP_LIMIT: usize = 200;
pub(super) const DETAIL_LIMIT: usize = 4096;
const LABEL_LIMIT: usize = 256;

/// A provider's reported activity class. Truncated is a retention notice, never agent activity.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub enum RunWorkStepKind {
    ReasoningSummary,
    FileRead,
    Search,
    Command,
    FileEdit,
    ToolCall,
    Truncated,
}

/// Provider-reported work metadata; no raw reasoning, tool output or file contents are retained.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct RunWorkStep {
    pub kind: RunWorkStepKind,
    pub label: String,
    pub detail: Option<String>,
    /// UTC observation time of a reported start; absent for completion-only evidence.
    pub started_at: Option<String>,
    /// UTC observation time of a reported completion; Stop never infers completion.
    pub ended_at: Option<String>,
}

/// A provider item identity is retained privately to join start, detail and completion events.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
struct RecordedStep {
    id: String,
    step: RunWorkStep,
}

/// One adapter observation. A completion with missing metadata updates only a known item.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct StepUpdate {
    pub id: String,
    pub kind: RunWorkStepKind,
    pub label: String,
    pub detail: Option<String>,
    pub started: bool,
    pub ended: bool,
    /// Summary deltas append; authoritative completed-item summaries replace them.
    pub append_detail: bool,
}

/// UTF-8 byte bounds include an explicit marker when reported text is shortened.
pub(super) fn bounded(text: &str, limit: usize) -> String {
    if text.len() <= limit {
        return text.to_owned();
    }
    let mut end = limit - '…'.len_utf8();
    while !text.is_char_boundary(end) {
        end -= 1;
    }
    format!("{}…", &text[..end])
}

fn load(db: &Connection, id: &str) -> Result<Option<Vec<RecordedStep>>, WorkbenchError> {
    let value: Option<String> = db
        .query_row(
            "SELECT json_extract(snapshot,'$.work_steps') FROM agent_runs WHERE id=?1",
            [id],
            |row| row.get(0),
        )
        .optional()?
        .ok_or_else(|| unavailable("Agent run is unavailable."))?;
    value
        .map(|value| serde_json::from_str(&value).map_err(Into::into))
        .transpose()
}

impl Workbench {
    /// Reads retained work evidence without starting a provider. None means no work capture was
    /// recorded (including older runs); an empty captured list reports no steps yet.
    pub fn run_work_steps(&self, run_id: &str) -> Result<Option<Vec<RunWorkStep>>, WorkbenchError> {
        crate::conversations::valid_id(run_id)?;
        let reads = self.core.reads()?;
        Ok(
            load(&reads, run_id)?
                .map(|steps| steps.into_iter().map(|record| record.step).collect()),
        )
    }
}

/// Starts evidence capture once the adapter starts a provider turn, without inventing a step.
pub(super) fn begin(core: &CoreState, run_id: &str) -> Result<(), WorkbenchError> {
    let state = core
        .writer()
        .map_err(|_| unavailable("Workbench storage is unavailable."))?;
    load(&state.store.connection, run_id)?;
    let changed = state.store.connection.execute("UPDATE agent_runs SET snapshot=json_set(snapshot,'$.work_steps',json('[]')) WHERE id=?1 AND json_type(snapshot,'$.work_steps') IS NULL", [run_id])?;
    if changed != 0 {
        persistence::publish_run(&state, run_id)?;
    }
    Ok(())
}

/// Atomically records provider observations and publishes the existing run revision notice.
pub(super) fn record(
    core: &CoreState,
    run_id: &str,
    updates: Vec<StepUpdate>,
) -> Result<(), WorkbenchError> {
    if updates.is_empty() {
        return Ok(());
    }
    let state = core
        .writer()
        .map_err(|_| unavailable("Workbench storage is unavailable."))?;
    let tx = state.store.connection.unchecked_transaction()?;
    let mut steps = load(&tx, run_id)?.unwrap_or_default();
    let before = steps.clone();
    let now: String = tx.query_row("SELECT strftime('%Y-%m-%dT%H:%M:%fZ','now')", [], |row| {
        row.get(0)
    })?;
    for update in updates {
        if update.id.is_empty() || update.id.len() > 2048 {
            continue;
        }
        if let Some(record) = steps.iter_mut().find(|record| record.id == update.id) {
            apply(&mut record.step, update, &now);
        } else if update.label.is_empty()
            || (update.kind == RunWorkStepKind::ReasoningSummary
                && update
                    .detail
                    .as_deref()
                    .is_none_or(|detail| detail.trim().is_empty()))
        {
            continue;
        } else if steps.len() < STEP_LIMIT - 1 {
            let mut step = RunWorkStep {
                kind: update.kind,
                label: String::new(),
                detail: None,
                started_at: None,
                ended_at: None,
            };
            apply(&mut step, update.clone(), &now);
            steps.push(RecordedStep {
                id: update.id,
                step,
            });
        } else if !steps
            .iter()
            .any(|record| record.step.kind == RunWorkStepKind::Truncated)
        {
            steps.push(RecordedStep {
                id: String::new(),
                step: RunWorkStep {
                    kind: RunWorkStepKind::Truncated,
                    label: "Further work steps were not retained".into(),
                    detail: None,
                    started_at: None,
                    ended_at: None,
                },
            });
        }
    }
    if steps != before {
        tx.execute(
            "UPDATE agent_runs SET snapshot=json_set(snapshot,'$.work_steps',json(?2)) WHERE id=?1",
            params![run_id, serde_json::to_string(&steps)?],
        )?;
        tx.commit()?;
        persistence::publish_run(&state, run_id)?;
    }
    Ok(())
}

fn apply(step: &mut RunWorkStep, update: StepUpdate, now: &str) {
    if !update.label.is_empty() {
        step.label = bounded(&update.label, LABEL_LIMIT);
    }
    if let Some(detail) = update
        .detail
        .filter(|_| !(update.ended && update.append_detail && step.ended_at.is_some()))
    {
        let detail = if update.append_detail {
            format!("{}{detail}", step.detail.as_deref().unwrap_or(""))
        } else {
            detail
        };
        step.detail = Some(bounded(&detail, DETAIL_LIMIT));
    }
    if update.started && step.started_at.is_none() {
        step.started_at = Some(now.to_owned());
    }
    if update.ended && step.ended_at.is_none() {
        step.ended_at = Some(now.to_owned());
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::agent::AgentRunStatus;
    use crate::review::test_support::ProposalFixture;

    fn update(id: usize, detail: &str) -> StepUpdate {
        StepUpdate {
            id: id.to_string(),
            kind: RunWorkStepKind::Command,
            label: "cargo test".into(),
            detail: Some(detail.into()),
            started: true,
            ended: false,
            append_detail: false,
        }
    }

    #[test]
    fn work_steps_bound_utf8_detail_and_list_and_keep_completion_after_truncation() {
        let fixture = ProposalFixture::new();
        let app = fixture.app();
        assert_eq!(app.run_work_steps(&fixture.run_id).unwrap(), None);
        begin(&app.core, &fixture.run_id).unwrap();
        assert_eq!(
            app.run_work_steps(&fixture.run_id).unwrap(),
            Some(Vec::new())
        );
        let detail = "🦀".repeat(2000);
        record(
            &app.core,
            &fixture.run_id,
            (0..250).map(|id| update(id, &detail)).collect(),
        )
        .unwrap();
        let steps = app.run_work_steps(&fixture.run_id).unwrap().unwrap();
        assert_eq!(steps.len(), STEP_LIMIT);
        assert_eq!(steps.last().unwrap().kind, RunWorkStepKind::Truncated);
        assert!(steps[0].detail.as_ref().unwrap().len() <= DETAIL_LIMIT);
        assert!(steps[0].detail.as_ref().unwrap().ends_with('…'));
        assert!(steps[0].started_at.is_some());
        assert_eq!(steps[0].ended_at, None);
        let mut completed = update(0, "cargo test\nExit status: 7");
        completed.started = false;
        completed.ended = true;
        record(&app.core, &fixture.run_id, vec![completed]).unwrap();
        let steps = app.run_work_steps(&fixture.run_id).unwrap().unwrap();
        assert_eq!(steps.len(), STEP_LIMIT);
        assert_eq!(
            steps[0].detail.as_deref(),
            Some("cargo test\nExit status: 7")
        );
        assert!(steps[0].ended_at.is_some());
        let revision = app.latest_change_sequence();
        record(
            &app.core,
            &fixture.run_id,
            vec![update(300, "ignored after truncation")],
        )
        .unwrap();
        assert_eq!(app.latest_change_sequence(), revision);
    }

    #[test]
    fn work_steps_survive_stale_preview_terminal_saves_and_restart() {
        let fixture = ProposalFixture::new();
        let app = fixture.app();
        let mut stale = app.agent_run(&fixture.run_id).unwrap();
        stale.status = AgentRunStatus::Running;
        persistence::save(&app.writer().unwrap().store.connection, &stale).unwrap();
        let before = app.latest_change_sequence();
        record(&app.core, &fixture.run_id, vec![update(0, "cargo test")]).unwrap();
        assert!(app.latest_change_sequence() > before);
        assert!(app.core.changes().notices_after(before).iter().any(|notice| matches!(&notice.kind, crate::ChangeKind::RunChanged { run_id, .. } if run_id == &fixture.run_id)));
        let expected = app.run_work_steps(&fixture.run_id).unwrap();
        stale.provisional_text = "Latest preview".into();
        persistence::save(&app.writer().unwrap().store.connection, &stale).unwrap();
        stale.status = AgentRunStatus::Stopped;
        persistence::save(&app.writer().unwrap().store.connection, &stale).unwrap();
        assert_eq!(app.run_work_steps(&fixture.run_id).unwrap(), expected);
        drop(app);
        assert_eq!(
            fixture.app().run_work_steps(&fixture.run_id).unwrap(),
            expected
        );
        assert_eq!(
            expected.unwrap()[0].ended_at,
            None,
            "Stop never invents a tool completion"
        );
    }

    #[test]
    fn work_steps_missing_run_and_corrupt_evidence_are_errors() {
        let fixture = ProposalFixture::new();
        let app = fixture.app();
        assert!(
            app.run_work_steps(&uuid::Uuid::new_v4().to_string())
                .is_err()
        );
        fixture.database().execute("UPDATE agent_runs SET snapshot=json_set(snapshot,'$.work_steps',json('{}')) WHERE id=?1", [&fixture.run_id]).unwrap();
        assert!(app.run_work_steps(&fixture.run_id).is_err());
    }
}
