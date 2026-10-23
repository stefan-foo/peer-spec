//! Bounded provider-reported work evidence, retained independently of mutable run previews.
//! Adapters report item lifecycle events; this module owns bounds, observation times and persistence.
use super::{persistence, unavailable};
use crate::{CoreState, Workbench, WorkbenchError};
use rusqlite::{Connection, OptionalExtension, params};
use serde::{Deserialize, Serialize};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

pub(super) const STEP_LIMIT: usize = 200;
/// Web searches and fetches a run retains besides [`STEP_LIMIT`], so its details can list every
/// query and URL (SPEC-026 D6).
pub(super) const WEB_STEP_LIMIT: usize = 500;
pub(super) const DETAIL_LIMIT: usize = 4096;
const LABEL_LIMIT: usize = 256;
/// Shortest interval between two persisted writes of a turn's evidence (work steps, context usage).
pub(super) const PERSIST_INTERVAL: Duration = Duration::from_millis(250);

/// A provider's reported activity class. Truncated and Notice are notices about the record, never
/// agent activity.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub enum RunWorkStepKind {
    ReasoningSummary,
    FileRead,
    Search,
    Command,
    FileEdit,
    ToolCall,
    /// A web search; the label and detail are the query (SPEC-026 D6).
    WebSearch,
    /// A fetched page; the label and detail are its URL (SPEC-026 D6).
    WebFetch,
    Truncated,
    /// What Peer Spec observed about the turn itself, such as a provider refusing a feature it
    /// asked for; the label is the notice.
    Notice,
}

impl RunWorkStepKind {
    /// Web steps count against [`WEB_STEP_LIMIT`] instead of [`STEP_LIMIT`].
    fn is_web(self) -> bool {
        matches!(self, Self::WebSearch | Self::WebFetch)
    }
}

/// Provider-reported work metadata: reasoning summaries and streamed thinking, but no raw reasoning, tool output or file contents.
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

/// One local run's committed work evidence for a conversation transcript. Missing capture is
/// explicit for older runs and turns that never started; status comes from the same row.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct ConversationRunWorkSteps {
    pub run_id: String,
    pub status: super::AgentRunStatus,
    pub steps: Option<Vec<RunWorkStep>>,
    /// The reasoning level the run used: the provider's effective one, else the requested one
    /// before the provider reported it (REQ-113.3, "Opus 5.5 · High").
    pub reasoning_effort: String,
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
    /// Reads all local runs of a live conversation in one batch, including absent captures.
    /// Invalid identities, unavailable conversations and corrupt evidence remain errors.
    pub fn conversation_work_steps(
        &self,
        conversation_id: &str,
    ) -> Result<Vec<ConversationRunWorkSteps>, WorkbenchError> {
        crate::conversations::valid_id(conversation_id)?;
        let reads = self.core.reads()?;
        crate::conversations::required_conversation(&reads, conversation_id)?;
        let mut query = reads.prepare("SELECT id,json_extract(snapshot,'$.status'),json_extract(snapshot,'$.work_steps'),COALESCE(json_extract(snapshot,'$.effective_reasoning_effort'),json_extract(snapshot,'$.requested_reasoning_effort')) FROM agent_runs WHERE conversation_id=?1 ORDER BY ordinal")?;
        let rows = query.query_map([conversation_id], |row| {
            Ok((
                row.get::<_, String>(0)?,
                row.get::<_, String>(1)?,
                row.get::<_, Option<String>>(2)?,
                row.get::<_, String>(3)?,
            ))
        })?;
        rows.map(|row| {
            let (run_id, status, steps, reasoning_effort) = row?;
            let status = serde_json::from_value(serde_json::Value::String(status))?;
            let steps = steps
                .map(|value| serde_json::from_str::<Vec<RecordedStep>>(&value))
                .transpose()?
                .map(|steps| steps.into_iter().map(|record| record.step).collect());
            Ok(ConversationRunWorkSteps {
                run_id,
                status,
                steps,
                reasoning_effort,
            })
        })
        .collect()
    }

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

/// Records `text` as the first notice of the admitted run `run_id`, inside the caller's admission
/// transaction (a turn that starts a new provider session on its own). The turn's evidence
/// capture ([`begin`]) keeps it.
pub(super) fn admission_notice(
    connection: &Connection,
    run_id: &str,
    text: &str,
) -> Result<(), WorkbenchError> {
    let steps = [RecordedStep {
        id: String::new(),
        step: RunWorkStep {
            kind: RunWorkStepKind::Notice,
            label: bounded(text, LABEL_LIMIT),
            detail: None,
            started_at: None,
            ended_at: None,
        },
    }];
    let changed = connection.execute(
        "UPDATE agent_runs SET snapshot=json_set(snapshot,'$.work_steps',json(?2)) WHERE id=?1",
        params![run_id, serde_json::to_string(&steps)?],
    )?;
    if changed != 1 {
        return Err(unavailable("Agent run is unavailable."));
    }
    Ok(())
}

/// Starts evidence capture once the adapter starts a provider turn, without inventing a step.
pub(super) fn begin(core: &CoreState, run_id: &str) -> Result<TurnWorkSteps, WorkbenchError> {
    let state = core
        .writer()
        .map_err(|_| unavailable("Workbench storage is unavailable."))?;
    let steps = load(&state.store.connection, run_id)?;
    let changed = state.store.connection.execute("UPDATE agent_runs SET snapshot=json_set(snapshot,'$.work_steps',json('[]')) WHERE id=?1 AND json_type(snapshot,'$.work_steps') IS NULL", [run_id])?;
    if changed != 0 {
        persistence::publish_run(&state, run_id)?;
    }
    Ok(TurnWorkSteps {
        steps: steps.unwrap_or_default(),
        dirty: false,
        last_persisted: Instant::now(),
    })
}

/// Bounded evidence owned by one active provider turn. Deltas stay in memory until the interval
/// passes; completions and turn teardown flush before the caller records a terminal outcome.
pub(super) struct TurnWorkSteps {
    steps: Vec<RecordedStep>,
    dirty: bool,
    last_persisted: Instant,
}

impl TurnWorkSteps {
    pub(super) fn record(
        &mut self,
        core: &CoreState,
        run_id: &str,
        updates: Vec<StepUpdate>,
    ) -> Result<(), WorkbenchError> {
        if updates.is_empty() {
            return Ok(());
        }
        let observed = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_err(|_| unavailable("System clock precedes Unix epoch."))?;
        let (year, month, day, hour, minute, second) =
            crate::storage::data_directory::utc_fields(observed.as_secs());
        let now = format!(
            "{year:04}-{month:02}-{day:02}T{hour:02}:{minute:02}:{second:02}.{:03}Z",
            observed.subsec_millis()
        );
        let completed = updates.iter().any(|update| update.ended);
        let steps = &mut self.steps;
        for update in updates {
            if update.id.is_empty() || update.id.len() > 2048 {
                continue;
            }
            if let Some(record) = steps.iter_mut().find(|record| record.id == update.id) {
                let before = record.step.clone();
                apply(&mut record.step, update, &now);
                self.dirty |= record.step != before;
            } else if update.label.is_empty()
                || (update.kind == RunWorkStepKind::ReasoningSummary
                    && update
                        .detail
                        .as_deref()
                        .is_none_or(|detail| detail.trim().is_empty()))
            {
                continue;
            } else if steps
                .iter()
                .filter(|record| {
                    !matches!(
                        record.step.kind,
                        RunWorkStepKind::Truncated | RunWorkStepKind::Notice
                    ) && record.step.kind.is_web() == update.kind.is_web()
                })
                .count()
                < if update.kind.is_web() {
                    WEB_STEP_LIMIT
                } else {
                    STEP_LIMIT - 1
                }
            {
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
                self.dirty = true;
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
                self.dirty = true;
            }
        }
        if completed {
            self.flush(core, run_id)
        } else {
            self.flush_due(core, run_id)
        }
    }

    /// Records `text` as a notice in the run's details, once per turn, and persists it.
    pub(super) fn notice(
        &mut self,
        core: &CoreState,
        run_id: &str,
        text: &str,
    ) -> Result<(), WorkbenchError> {
        let label = bounded(text, LABEL_LIMIT);
        if !self
            .steps
            .iter()
            .any(|record| record.step.kind == RunWorkStepKind::Notice && record.step.label == label)
        {
            self.steps.push(RecordedStep {
                id: String::new(),
                step: RunWorkStep {
                    kind: RunWorkStepKind::Notice,
                    label,
                    detail: None,
                    started_at: None,
                    ended_at: None,
                },
            });
            self.dirty = true;
        }
        self.flush(core, run_id)
    }

    pub(super) fn flush_due(
        &mut self,
        core: &CoreState,
        run_id: &str,
    ) -> Result<(), WorkbenchError> {
        if self.last_persisted.elapsed() >= PERSIST_INTERVAL {
            self.flush(core, run_id)?;
        }
        Ok(())
    }

    pub(super) fn flush(&mut self, core: &CoreState, run_id: &str) -> Result<(), WorkbenchError> {
        if self.dirty {
            let state = core
                .writer()
                .map_err(|_| unavailable("Workbench storage is unavailable."))?;
            let changed = state.store.connection.execute(
            "UPDATE agent_runs SET snapshot=json_set(snapshot,'$.work_steps',json(?2)) WHERE id=?1",
            params![run_id, serde_json::to_string(&self.steps)?],
        )?;
            if changed != 1 {
                return Err(unavailable("Agent run is unavailable."));
            }
            persistence::publish_run(&state, run_id)?;
            self.dirty = false;
            self.last_persisted = Instant::now();
        }
        Ok(())
    }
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

    /// SPEC-026 D6: web searches and fetches are kept beyond the 200-step bound, up to their own
    /// 500, so the run's details list every query and URL; other work is still truncated.
    #[test]
    fn web_steps_are_exempt_from_the_step_bound_up_to_their_own() {
        let fixture = ProposalFixture::new();
        let app = fixture.app();
        let mut capture = begin(&app.core, &fixture.run_id).unwrap();
        let web = |id: usize, kind| StepUpdate {
            kind,
            label: format!("query {id}"),
            ..update(id, "detail")
        };
        let mut updates: Vec<StepUpdate> = (0..250).map(|id| update(id, "cargo test")).collect();
        updates.extend((1000..1300).map(|id| web(id, RunWorkStepKind::WebSearch)));
        updates.extend((2000..2300).map(|id| web(id, RunWorkStepKind::WebFetch)));
        capture.record(&app.core, &fixture.run_id, updates).unwrap();
        capture.flush(&app.core, &fixture.run_id).unwrap();
        let steps = app.run_work_steps(&fixture.run_id).unwrap().unwrap();
        let count = |kind| steps.iter().filter(|step| step.kind == kind).count();
        assert_eq!(count(RunWorkStepKind::Command), STEP_LIMIT - 1);
        assert_eq!(count(RunWorkStepKind::WebSearch), 300);
        assert_eq!(count(RunWorkStepKind::WebFetch), WEB_STEP_LIMIT - 300);
        assert_eq!(count(RunWorkStepKind::Truncated), 1);
    }

    #[test]
    fn work_steps_bound_utf8_detail_and_list_and_keep_completion_after_truncation() {
        let fixture = ProposalFixture::new();
        let app = fixture.app();
        assert_eq!(app.run_work_steps(&fixture.run_id).unwrap(), None);
        let mut capture = begin(&app.core, &fixture.run_id).unwrap();
        assert_eq!(
            app.run_work_steps(&fixture.run_id).unwrap(),
            Some(Vec::new())
        );
        let detail = "🦀".repeat(2000);
        capture
            .record(
                &app.core,
                &fixture.run_id,
                (0..250).map(|id| update(id, &detail)).collect(),
            )
            .unwrap();
        capture.flush(&app.core, &fixture.run_id).unwrap();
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
        capture
            .record(&app.core, &fixture.run_id, vec![completed])
            .unwrap();
        let steps = app.run_work_steps(&fixture.run_id).unwrap().unwrap();
        assert_eq!(steps.len(), STEP_LIMIT);
        assert_eq!(
            steps[0].detail.as_deref(),
            Some("cargo test\nExit status: 7")
        );
        assert!(steps[0].ended_at.is_some());
        let revision = app.latest_change_sequence();
        capture
            .record(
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
        let mut capture = begin(&app.core, &fixture.run_id).unwrap();
        capture
            .record(&app.core, &fixture.run_id, vec![update(0, "cargo test")])
            .unwrap();
        capture.flush(&app.core, &fixture.run_id).unwrap();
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
    fn work_steps_coalesce_many_deltas_and_flush_completion_and_turn_end() {
        let fixture = ProposalFixture::new();
        let app = fixture.app();
        let mut capture = begin(&app.core, &fixture.run_id).unwrap();
        let before = app.latest_change_sequence();
        let version = || {
            fixture
                .database()
                .query_row(
                    "SELECT version FROM agent_runs WHERE id=?1",
                    [&fixture.run_id],
                    |row| row.get::<_, i64>(0),
                )
                .unwrap()
        };
        let initial_version = version();
        let delta = || StepUpdate {
            kind: RunWorkStepKind::ReasoningSummary,
            label: "Thinking".into(),
            append_detail: true,
            ..update(0, "x")
        };
        for _ in 0..1000 {
            capture
                .record(&app.core, &fixture.run_id, vec![delta()])
                .unwrap();
        }
        // Exercise the interval deterministically, without a timing-dependent sleep.
        capture.last_persisted = Instant::now() - PERSIST_INTERVAL;
        capture.flush_due(&app.core, &fixture.run_id).unwrap();
        assert_eq!(
            app.run_work_steps(&fixture.run_id).unwrap().unwrap()[0]
                .detail
                .as_ref()
                .unwrap()
                .len(),
            1000
        );
        let mut completed = delta();
        completed.ended = true;
        completed.started = false;
        capture
            .record(&app.core, &fixture.run_id, vec![completed])
            .unwrap();
        assert!(
            app.run_work_steps(&fixture.run_id).unwrap().unwrap()[0]
                .ended_at
                .is_some()
        );
        capture
            .record(
                &app.core,
                &fixture.run_id,
                vec![update(1, "unfinished at Stop")],
            )
            .unwrap();
        capture.flush(&app.core, &fixture.run_id).unwrap();
        let writes = version() - initial_version;
        let notices = app.core.changes().notices_after(before).iter().filter(|notice| matches!(&notice.kind, crate::ChangeKind::RunChanged { run_id, .. } if run_id == &fixture.run_id)).count();
        assert_eq!(writes as usize, notices);
        assert!(writes <= 4, "1000 deltas produced {writes} writes");
        assert_eq!(
            app.run_work_steps(&fixture.run_id).unwrap().unwrap()[1].ended_at,
            None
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

    #[test]
    fn conversation_work_steps_batch_matches_runs_and_preserves_absent_capture() {
        let fixture = ProposalFixture::new();
        let app = fixture.app();
        let older = uuid::Uuid::new_v4().to_string();
        fixture.database().execute("INSERT INTO agent_runs(id,conversation_id,snapshot) SELECT ?2,conversation_id,json_set(snapshot,'$.run_id',?2) FROM agent_runs WHERE id=?1", params![fixture.run_id, older]).unwrap();
        let mut capture = begin(&app.core, &fixture.run_id).unwrap();
        capture
            .record(&app.core, &fixture.run_id, vec![update(0, "cargo test")])
            .unwrap();
        capture.flush(&app.core, &fixture.run_id).unwrap();
        let rows = app
            .conversation_work_steps(&fixture.conversation_id)
            .unwrap();
        assert_eq!(rows.len(), 2);
        assert_eq!(rows[0].run_id, fixture.run_id);
        assert_eq!(
            rows[0].status,
            app.agent_run(&fixture.run_id).unwrap().status
        );
        assert_eq!(rows[0].steps, app.run_work_steps(&fixture.run_id).unwrap());
        assert_eq!(rows[1].run_id, older);
        assert_eq!(rows[1].steps, None);
        // The level the provider reported wins over the requested one (REQ-113.3).
        let run = app.agent_run(&fixture.run_id).unwrap();
        assert_eq!(
            rows[0].reasoning_effort,
            run.effective_reasoning_effort
                .unwrap_or(run.requested_reasoning_effort)
        );
        fixture.database().execute("UPDATE agent_runs SET snapshot=json_set(snapshot,'$.requested_reasoning_effort','high','$.effective_reasoning_effort',NULL) WHERE id=?1", [&older]).unwrap();
        fixture.database().execute("UPDATE agent_runs SET snapshot=json_set(snapshot,'$.requested_reasoning_effort','high','$.effective_reasoning_effort','low') WHERE id=?1", [&fixture.run_id]).unwrap();
        let rows = app
            .conversation_work_steps(&fixture.conversation_id)
            .unwrap();
        assert_eq!(rows[0].reasoning_effort, "low");
        assert_eq!(rows[1].reasoning_effort, "high");
        assert!(
            app.conversation_work_steps(&uuid::Uuid::new_v4().to_string())
                .is_err()
        );
        assert!(app.conversation_work_steps("invalid").is_err());
        fixture.database().execute("UPDATE agent_runs SET snapshot=json_set(snapshot,'$.work_steps',json('{}')) WHERE id=?1", [&fixture.run_id]).unwrap();
        assert!(
            app.conversation_work_steps(&fixture.conversation_id)
                .is_err()
        );
    }
}
