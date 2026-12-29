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
pub(super) const SUBAGENT_LIMIT: usize = 32;
pub(super) const SUBAGENT_ID_LIMIT: usize = 256;
/// The longest commentary detail kept: the agent's own words are larger than a reasoning summary
/// and are read in full, but stay bounded so a run's evidence does not grow with its text
/// (SPEC-034 D5). The posted answer keeps its own, larger bound.
pub(super) const COMMENTARY_LIMIT: usize = 16 * 1024;
const LABEL_LIMIT: usize = 256;
/// The work a run keeps of all its subagents together. Their oldest steps make room for new ones,
/// so what a subagent does now stays known however long it works.
const SUBAGENT_WORK_LIMIT: usize = 256 * 1024;
/// What a step counts against [`SUBAGENT_WORK_LIMIT`] besides its text.
const STEP_WEIGHT: usize = 256;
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
    /// A message the agent wrote before its last one in the turn; the detail is its text
    /// (SPEC-034 D5). Only the turn's last message is posted as the answer.
    Commentary,
    /// An image requested through PeerSpec's own tools. The returned image, if explicitly
    /// reported, is joined when the steps are read.
    ViewedImage,
    /// A child agent the turn's agent started, from its start to its reported end; the label is
    /// its name and [`RunWorkStep::subagents`] holds it with its own work.
    Subagent,
    Truncated,
    /// What PeerSpec observed about the turn itself, such as a provider refusing a feature it
    /// asked for; the label is the notice.
    Notice,
}

/// The last state a provider explicitly reported for a child agent. A parent tool call ending
/// or a turn settling never advances this state; it is an observation, not a live subscription.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub enum RunSubagentStatus {
    PendingInit,
    Running,
    Interrupted,
    Completed,
    Errored,
    Shutdown,
    NotFound,
}

impl RunSubagentStatus {
    fn is_terminal(self) -> bool {
        !matches!(self, Self::PendingInit | Self::Running)
    }
}

/// A child agent, by its opaque provider identity. An absent status was not recognized or
/// reported and must not be inferred from a tool call's completion.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct RunSubagent {
    pub thread_id: String,
    pub status: Option<RunSubagentStatus>,
    /// Its own work under the rules of the run's: messages, reasoning summaries and tool
    /// metadata, never its prompt, raw reasoning, tool output or file contents. Only a
    /// [`RunWorkStepKind::Subagent`] step's child has any.
    #[serde(default)]
    pub steps: Vec<RunWorkStep>,
    /// Older steps dropped to keep the newest.
    #[serde(default)]
    pub omitted_steps: u32,
}

impl RunSubagent {
    /// The child `thread_id` with its reported status, without any work of its own.
    pub(super) fn reported(thread_id: &str, status: Option<RunSubagentStatus>) -> Self {
        Self {
            thread_id: thread_id.to_owned(),
            status,
            steps: Vec::new(),
            omitted_steps: 0,
        }
    }

    fn work_size(&self) -> usize {
        self.steps.iter().map(step_size).sum()
    }
}

fn step_size(step: &RunWorkStep) -> usize {
    STEP_WEIGHT + step.label.len() + step.detail.as_ref().map_or(0, String::len)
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
    /// Stable provider-item identity, joined from its retained record when read. Older captures
    /// have the identity in their record too; absent only in standalone or synthetic evidence.
    #[serde(default)]
    pub id: Option<String>,
    pub kind: RunWorkStepKind,
    pub label: String,
    pub detail: Option<String>,
    /// UTC observation time of a reported start; absent for completion-only evidence.
    pub started_at: Option<String>,
    /// UTC observation time of a reported completion; Stop never infers completion.
    pub ended_at: Option<String>,
    /// A thought's or commentary's text (its detail, else its label) rendered as Markdown the way
    /// a proposed file is ([`crate::reader::render_message`]: raw HTML stays text, citations are
    /// inert and an options block stays a plain code block), filled when the steps are read.
    /// Never stored: the record keeps `None` (records written before it have no field) and every
    /// other kind reads `None`.
    #[serde(default)]
    pub html: Option<String>,
    /// The picture a [`RunWorkStepKind::ViewedImage`] step's look returned, joined from the
    /// run's evidence when the steps are read (`observations::attach_pictures`); never stored,
    /// and `None` for a look that failed and for every other kind.
    #[serde(default)]
    pub picture: Option<crate::design::look::LookedPicture>,
    /// Bounded child identities and their last reported states for a collaboration tool call.
    /// `None` for other work and older records; `Some([])` before a collaboration call names a child.
    #[serde(default)]
    pub subagents: Option<Vec<RunSubagent>>,
}

impl RunWorkStep {
    /// The step as a reader gets it: a thought or commentary with its [`Self::html`].
    fn presented(mut self) -> Self {
        if matches!(
            self.kind,
            RunWorkStepKind::ReasoningSummary | RunWorkStepKind::Commentary
        ) {
            self.html = Some(crate::reader::render_work_text(
                self.detail.as_deref().unwrap_or(&self.label),
            ));
        }
        self
    }
}

/// One local run's committed work evidence for a conversation transcript. Missing capture is
/// explicit for older runs and turns that never started; status comes from the same row.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct ConversationRunWorkSteps {
    pub run_id: String,
    /// The run is the discussion's second agent's, not the main agent's.
    #[serde(default)]
    pub by_second_agent: bool,
    pub status: super::AgentRunStatus,
    pub steps: Option<Vec<RunWorkStep>>,
    /// The reasoning level the run used: the provider's effective one, else the requested one
    /// before the provider reported it (REQ-113.3, "Opus 5.5 · High").
    pub reasoning_effort: String,
    /// Submitted question forms with their posted message identities, including older runs.
    /// Local evidence only; shared messages without this device's receipts keep their text.
    #[serde(default)]
    pub question_answers: Vec<super::PostedQuestionAnswers>,
    /// Local message identities with confirmed steering delivery to this run.
    #[serde(default)]
    pub steered_messages: Vec<String>,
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
    pub subagents: Option<Vec<RunSubagent>>,
    /// The subagent whose work this is, by its thread identity; `None` for the turn's own agent.
    /// Work of a subagent the turn's agent never announced is not recorded.
    pub parent: Option<String>,
    /// The files the item writes, for the attribution of an in-place turn's change
    /// ([`super::in_place`]), which keeps them apart from the step.
    pub edits: FileEdits,
}

/// What an item says about the files it writes, with their whole paths: a step's label is cut,
/// steps past the bounds are dropped, and a turn's change is attributed by exact paths.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) enum FileEdits {
    /// The update says nothing about written files.
    None,
    /// The item writes these files: absolute, or relative to the turn's working folder.
    Paths(Vec<String>),
    /// The item ended without writing what it reported.
    NotWritten,
}

impl FileEdits {
    pub(super) fn paths<'a>(paths: impl IntoIterator<Item = &'a str>) -> Self {
        let paths: Vec<String> = paths
            .into_iter()
            .filter(|path| !path.is_empty())
            .map(str::to_owned)
            .collect();
        if paths.is_empty() {
            Self::None
        } else {
            Self::Paths(paths)
        }
    }

    /// The end of an item that failed or was refused; one that succeeded adds nothing.
    pub(super) fn ended(failed: bool) -> Self {
        if failed { Self::NotWritten } else { Self::None }
    }
}

impl StepUpdate {
    /// What a provider reported of the subagent `thread_id` itself. From the turn's agent it
    /// announces the subagent; [`Self::of`] the subagent it only updates a known one. `started`
    /// begins its work, also again after it ended.
    pub(super) fn subagent(
        thread_id: &str,
        name: &str,
        status: Option<RunSubagentStatus>,
        started: bool,
    ) -> Self {
        Self {
            id: thread_id.to_owned(),
            kind: RunWorkStepKind::Subagent,
            label: name.to_owned(),
            detail: None,
            started,
            ended: status.is_some_and(RunSubagentStatus::is_terminal),
            append_detail: false,
            subagents: Some(vec![RunSubagent::reported(thread_id, status)]),
            parent: None,
            edits: FileEdits::None,
        }
    }

    /// The update as work of the subagent `thread_id`. An agent the subagent started itself is
    /// one of its tool calls.
    pub(super) fn of(mut self, thread_id: &str) -> Self {
        if self.kind == RunWorkStepKind::Subagent && self.id != thread_id {
            self.kind = RunWorkStepKind::ToolCall;
            self.label = format!("subagent {}", self.label).trim_end().to_owned();
            self.subagents = None;
        }
        self.parent = Some(thread_id.to_owned());
        self
    }
}

/// Commentary recorded after a later message arrives, with its original place and start time.
#[derive(Debug, PartialEq, Eq)]
pub(super) struct PositionedStep {
    pub position: usize,
    pub started_at: SystemTime,
    pub update: StepUpdate,
}

pub(super) fn observed_at(time: SystemTime) -> Result<String, WorkbenchError> {
    let observed = time
        .duration_since(UNIX_EPOCH)
        .map_err(|_| unavailable("System clock precedes Unix epoch."))?;
    let (year, month, day, hour, minute, second) =
        crate::storage::data_directory::utc_fields(observed.as_secs());
    Ok(format!(
        "{year:04}-{month:02}-{day:02}T{hour:02}:{minute:02}:{second:02}.{:03}Z",
        observed.subsec_millis()
    ))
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
        let mut query = reads.prepare(&format!("SELECT id,json_extract(snapshot,'$.status'),json_extract(snapshot,'$.work_steps'),COALESCE(json_extract(snapshot,'$.effective_reasoning_effort'),json_extract(snapshot,'$.requested_reasoning_effort')),{} FROM agent_runs r WHERE conversation_id=?1 AND NOT {} ORDER BY ordinal", super::companion::COMPANION_RUN, super::companion::UNSEEN_RUN))?;
        let rows = query.query_map([conversation_id], |row| {
            Ok((
                row.get::<_, String>(0)?,
                row.get::<_, String>(1)?,
                row.get::<_, Option<String>>(2)?,
                row.get::<_, String>(3)?,
                row.get::<_, bool>(4)?,
            ))
        })?;
        let rows = rows.collect::<Result<Vec<_>, _>>()?;
        let run_ids: Vec<&str> = rows.iter().map(|(run_id, ..)| run_id.as_str()).collect();
        let mut pictures = super::observations::run_pictures(&reads, &run_ids)?;
        rows.into_iter()
            .map(
                |(run_id, status, steps, reasoning_effort, by_second_agent)| {
                    let status = serde_json::from_value(serde_json::Value::String(status))?;
                    let steps = steps
                        .map(|value| serde_json::from_str::<Vec<RecordedStep>>(&value))
                        .transpose()?
                        .map(|steps| presented(steps, pictures.remove(&run_id)));
                    Ok(ConversationRunWorkSteps {
                        question_answers: super::questions::posted_answers(&reads, &run_id)?,
                        steered_messages: super::steering::delivered_messages(&reads, &run_id)?,
                        run_id,
                        by_second_agent,
                        status,
                        steps,
                        reasoning_effort,
                    })
                },
            )
            .collect()
    }

    /// Reads retained work evidence without starting a provider. None means no work capture was
    /// recorded (including older runs); an empty captured list reports no steps yet.
    pub fn run_work_steps(&self, run_id: &str) -> Result<Option<Vec<RunWorkStep>>, WorkbenchError> {
        crate::conversations::valid_id(run_id)?;
        let reads = self.core.reads()?;
        let Some(steps) = load(&reads, run_id)? else {
            return Ok(None);
        };
        let mut pictures = super::observations::run_pictures(&reads, &[run_id])?;
        Ok(Some(presented(steps, pictures.remove(run_id))))
    }
}

/// A run's recorded steps as a reader gets them ([`RunWorkStep::presented`]), with the pictures
/// its agent looked at joined to its look steps.
fn presented(
    steps: Vec<RecordedStep>,
    pictures: Option<Vec<super::observations::Observation>>,
) -> Vec<RunWorkStep> {
    let mut steps: Vec<RunWorkStep> = steps
        .into_iter()
        .map(|record| {
            let mut step = record.step;
            step.id = (!record.id.is_empty()).then_some(record.id);
            for child in step.subagents.iter_mut().flatten() {
                let steps = std::mem::take(&mut child.steps);
                child.steps = steps.into_iter().map(RunWorkStep::presented).collect();
            }
            step.presented()
        })
        .collect();
    if let Some(pictures) = pictures {
        super::observations::attach_pictures(&mut steps, pictures);
    }
    for step in &mut steps {
        for child in step.subagents.iter_mut().flatten() {
            child.steps.iter_mut().for_each(hide_unmatched_receipt);
        }
        hide_unmatched_receipt(step);
    }
    steps
}

/// A look whose picture was not found says only what was looked at.
fn hide_unmatched_receipt(step: &mut RunWorkStep) {
    if step.kind == RunWorkStepKind::ViewedImage
        && step
            .detail
            .as_deref()
            .is_some_and(super::observations::is_private_detail)
    {
        step.detail = None;
    }
}

/// Starts evidence capture once the adapter starts a provider turn, without inventing a step.
pub(super) fn begin(core: &CoreState, run_id: &str) -> Result<TurnWorkSteps, WorkbenchError> {
    let state = core.writer()?;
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
        self.record_placed(
            core,
            run_id,
            updates.into_iter().map(|update| (None, update)).collect(),
        )
    }

    /// The number of steps retained so far: a position for [`Self::insert`].
    pub(super) fn len(&self) -> usize {
        self.steps.len()
    }

    /// Records `placed` updates like [`Self::record`], except that a new step goes in at its
    /// position (at most the end) instead of after the last step: an agent message settles as
    /// commentary only after the work that followed it was recorded (SPEC-034 D5). A known step
    /// is updated where it is.
    pub(super) fn insert(
        &mut self,
        core: &CoreState,
        run_id: &str,
        placed: Vec<PositionedStep>,
    ) -> Result<(), WorkbenchError> {
        self.record_placed(
            core,
            run_id,
            placed
                .into_iter()
                .map(|step| (Some((step.position, step.started_at)), step.update))
                .collect(),
        )
    }

    /// Applies `updates`, each new step after the last or at its position.
    fn record_placed(
        &mut self,
        core: &CoreState,
        run_id: &str,
        updates: Vec<(Option<(usize, SystemTime)>, StepUpdate)>,
    ) -> Result<(), WorkbenchError> {
        if updates.is_empty() {
            return Ok(());
        }
        let now = observed_at(SystemTime::now())?;
        // A subagent's own steps wait for the interval: many can work at once.
        let completed = updates.iter().any(|(_, update)| {
            update.ended && (update.parent.is_none() || update.kind == RunWorkStepKind::Subagent)
        });
        let steps = &mut self.steps;
        for (position, update) in updates {
            if update.id.is_empty() || update.id.len() > 2048 {
                continue;
            }
            if update.edits != FileEdits::None {
                let parent = update.parent.as_deref().unwrap_or_default();
                let item = format!("{parent}/{}", update.id);
                super::in_place::report(core, run_id, &item, &update.edits)?;
            }
            if let Some(parent) = &update.parent
                && *parent != update.id
            {
                self.dirty |= record_child_step(steps, update, &now);
            } else if let Some(record) = steps.iter_mut().find(|record| record.id == update.id) {
                let before = record.step.clone();
                apply(&mut record.step, update, &now);
                self.dirty |= record.step != before;
            } else if update.kind == RunWorkStepKind::Subagent {
                let known = steps
                    .iter()
                    .filter(|record| record.step.kind == RunWorkStepKind::Subagent)
                    .count();
                if update.parent.is_none()
                    && valid_subagent_id(&update.id)
                    && known < SUBAGENT_LIMIT
                {
                    let mut step = empty_step(RunWorkStepKind::Subagent);
                    step.label = "Subagent".into();
                    step.started_at = Some(now.clone());
                    let id = update.id.clone();
                    apply(&mut step, update, &now);
                    steps.push(RecordedStep { id, step });
                    self.dirty = true;
                }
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
                        RunWorkStepKind::Truncated
                            | RunWorkStepKind::Notice
                            | RunWorkStepKind::Subagent
                    ) && record.step.kind.is_web() == update.kind.is_web()
                })
                .count()
                < if update.kind.is_web() {
                    WEB_STEP_LIMIT
                } else {
                    STEP_LIMIT - 1
                }
            {
                let mut step = empty_step(update.kind);
                // The update moves into the step: a commentary detail is the whole message.
                let id = update.id.clone();
                if let Some((_, started_at)) = position {
                    step.started_at = Some(observed_at(started_at)?);
                }
                apply(&mut step, update, &now);
                let record = RecordedStep { id, step };
                match position {
                    Some((position, _)) => steps.insert(position.min(steps.len()), record),
                    None => steps.push(record),
                }
                self.dirty = true;
            } else if !steps
                .iter()
                .any(|record| record.step.kind == RunWorkStepKind::Truncated)
            {
                steps.push(RecordedStep {
                    id: String::new(),
                    step: RunWorkStep {
                        id: None,
                        kind: RunWorkStepKind::Truncated,
                        label: "Further work steps were not retained".into(),
                        detail: None,
                        started_at: None,
                        ended_at: None,
                        html: None,
                        picture: None,
                        subagents: None,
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
                    id: None,
                    kind: RunWorkStepKind::Notice,
                    label,
                    detail: None,
                    started_at: None,
                    ended_at: None,
                    html: None,
                    picture: None,
                    subagents: None,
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
            let state = core.writer()?;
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

fn empty_step(kind: RunWorkStepKind) -> RunWorkStep {
    RunWorkStep {
        id: None,
        kind,
        label: String::new(),
        detail: None,
        started_at: None,
        ended_at: None,
        html: None,
        picture: None,
        subagents: None,
    }
}

/// Records one step of a known subagent's work; whether anything changed.
fn record_child_step(steps: &mut [RecordedStep], update: StepUpdate, now: &str) -> bool {
    let Some(child) = steps
        .iter_mut()
        .filter(|record| Some(&record.id) == update.parent.as_ref())
        .find_map(|record| record.step.subagents.as_mut()?.first_mut())
    else {
        return false;
    };
    let id = Some(update.id.clone());
    if let Some(step) = child.steps.iter_mut().find(|step| step.id == id) {
        let before = step.clone();
        apply(step, update, now);
        if *step == before {
            return false;
        }
    } else {
        let silent = update.kind == RunWorkStepKind::ReasoningSummary
            && update
                .detail
                .as_deref()
                .is_none_or(|detail| detail.trim().is_empty());
        if update.label.is_empty() || silent {
            return false;
        }
        let mut step = empty_step(update.kind);
        step.id = id;
        apply(&mut step, update, now);
        child.steps.push(step);
    }
    trim_child_steps(steps);
    true
}

/// Drops the oldest step of the subagent that holds the most until their work fits its limit.
fn trim_child_steps(steps: &mut [RecordedStep]) {
    let mut children: Vec<&mut RunSubagent> = steps
        .iter_mut()
        .flat_map(|record| record.step.subagents.iter_mut().flatten())
        .collect();
    let mut sizes: Vec<usize> = children.iter().map(|child| child.work_size()).collect();
    while sizes.iter().sum::<usize>() > SUBAGENT_WORK_LIMIT {
        let largest = (0..sizes.len())
            .max_by_key(|index| sizes[*index])
            .expect("a size above the limit belongs to a subagent");
        sizes[largest] -= step_size(&children[largest].steps.remove(0));
        children[largest].omitted_steps += 1;
    }
}

/// A subagent's reported state joins what is known of it. Once it ended, only a new start of its
/// work reopens it; a repeated or late report changes nothing.
fn apply_subagent(step: &mut RunWorkStep, update: StepUpdate, now: &str) {
    if !update.label.is_empty() {
        step.label = bounded(&update.label, LABEL_LIMIT);
    }
    let Some(reported) = update
        .subagents
        .and_then(|agents| agents.into_iter().next())
    else {
        return;
    };
    let children = step.subagents.get_or_insert_default();
    let Some(child) = children.first_mut() else {
        children.push(reported);
        if update.ended {
            step.ended_at = Some(now.to_owned());
        }
        return;
    };
    if step.ended_at.is_some() {
        if !update.started {
            return;
        }
        step.ended_at = None;
    }
    child.status = reported.status.or(child.status);
    if update.ended {
        step.ended_at = Some(now.to_owned());
    }
}

fn apply(step: &mut RunWorkStep, update: StepUpdate, now: &str) {
    if step.kind == RunWorkStepKind::Subagent {
        return apply_subagent(step, update, now);
    }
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
        let limit = if step.kind == RunWorkStepKind::Commentary {
            COMMENTARY_LIMIT
        } else {
            DETAIL_LIMIT
        };
        step.detail = Some(bounded(&detail, limit));
    }
    if update.started && step.started_at.is_none() {
        step.started_at = Some(now.to_owned());
    }
    if let Some(subagents) = update.subagents {
        step.subagents = Some(
            subagents
                .into_iter()
                .filter(|agent| valid_subagent_id(&agent.thread_id))
                .take(SUBAGENT_LIMIT)
                .collect(),
        );
    }
    if update.ended && step.ended_at.is_none() {
        step.ended_at = Some(now.to_owned());
    }
}

pub(super) fn valid_subagent_id(id: &str) -> bool {
    !id.is_empty()
        && id.len() <= SUBAGENT_ID_LIMIT
        && !id
            .chars()
            .any(|character| character.is_whitespace() || character.is_control())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::agent::AgentRunStatus;
    use crate::review::test_support::ProposalFixture;

    #[test]
    fn subagent_evidence_is_additive_to_older_work_snapshots() {
        let fixture = ProposalFixture::new();
        let app = fixture.app();
        let old = serde_json::json!([{"id":"old","step":{
            "kind":"ToolCall", "label":"existing tool", "detail":null,
            "started_at":null, "ended_at":null, "html":null, "picture":null
        }}]);
        fixture.database().execute(
            "UPDATE agent_runs SET snapshot=json_set(snapshot,'$.work_steps',json(?2)) WHERE id=?1",
            params![fixture.run_id, old.to_string()],
        ).unwrap();
        let steps = app.run_work_steps(&fixture.run_id).unwrap().unwrap();
        assert_eq!(steps[0].subagents, None);
        assert_eq!(steps[0].id.as_deref(), Some("old"));
        assert!(serde_json::to_value(&steps[0]).unwrap()["subagents"].is_null());
        let mut capture = begin(&app.core, &fixture.run_id).unwrap();
        let mut update = update(1, "tool metadata");
        update.kind = RunWorkStepKind::ToolCall;
        update.ended = true;
        update.subagents = Some(vec![RunSubagent::reported(
            "child",
            Some(RunSubagentStatus::Running),
        )]);
        capture
            .record(&app.core, &fixture.run_id, vec![update])
            .unwrap();
        let steps = app.run_work_steps(&fixture.run_id).unwrap().unwrap();
        assert_eq!(
            steps[1].subagents.as_ref().unwrap()[0].status,
            Some(RunSubagentStatus::Running)
        );
        let record: serde_json::Value = serde_json::from_str(
            &fixture
                .database()
                .query_row(
                    "SELECT json_extract(snapshot,'$.work_steps') FROM agent_runs WHERE id=?1",
                    [&fixture.run_id],
                    |row| row.get::<_, String>(0),
                )
                .unwrap(),
        )
        .unwrap();
        assert_eq!(record[1]["step"]["kind"], "ToolCall");
        assert_eq!(record[1]["step"]["subagents"][0]["status"], "Running");
    }

    #[test]
    fn a_subagent_keeps_its_own_work_and_reopens_when_it_works_again() {
        let fixture = ProposalFixture::new();
        let app = fixture.app();
        let mut capture = begin(&app.core, &fixture.run_id).unwrap();
        let mut record = |steps| {
            capture.record(&app.core, &fixture.run_id, steps).unwrap();
            capture.flush(&app.core, &fixture.run_id).unwrap();
            app.run_work_steps(&fixture.run_id).unwrap().unwrap()
        };
        let running = Some(RunSubagentStatus::Running);
        assert!(
            record(vec![update(1, "unannounced").of("child")]).is_empty(),
            "only the turn's agent announces a subagent"
        );
        let mut message = update(2, "Found **one** word.");
        message.kind = RunWorkStepKind::Commentary;
        let steps = record(vec![
            StepUpdate::subagent("child", "listing", running, true),
            update(1, "ls").of("child"),
            message.of("child"),
            StepUpdate::subagent("grandchild", "", running, true).of("child"),
        ]);
        assert_eq!(steps.len(), 1);
        assert_eq!(steps[0].label, "listing");
        let child = &steps[0].subagents.as_ref().unwrap()[0];
        assert_eq!(
            child.steps.iter().map(|step| step.kind).collect::<Vec<_>>(),
            [
                RunWorkStepKind::Command,
                RunWorkStepKind::Commentary,
                RunWorkStepKind::ToolCall
            ]
        );
        let html = child.steps[1].html.as_deref().unwrap();
        assert!(html.contains("<strong>one</strong>"), "{html}");

        let completed = Some(RunSubagentStatus::Completed);
        let steps = record(vec![
            StepUpdate::subagent("child", "", completed, false).of("child"),
            StepUpdate::subagent("child", "", running, false),
        ]);
        assert!(steps[0].ended_at.is_some());
        assert_eq!(steps[0].subagents.as_ref().unwrap()[0].status, completed);
        let steps = record(vec![
            StepUpdate::subagent("child", "", running, true).of("child"),
        ]);
        assert!(steps[0].ended_at.is_none());
        assert_eq!(steps[0].label, "listing");
        assert_eq!(steps[0].subagents.as_ref().unwrap()[0].steps.len(), 3);
    }

    #[test]
    fn subagent_work_is_bounded_by_dropping_the_oldest_and_does_not_displace_the_runs_own() {
        let fixture = ProposalFixture::new();
        let app = fixture.app();
        let mut capture = begin(&app.core, &fixture.run_id).unwrap();
        let running = Some(RunSubagentStatus::Running);
        let mut updates = vec![
            StepUpdate::subagent("busy", "", running, true),
            StepUpdate::subagent("quiet", "", running, true),
            update(0, "one").of("quiet"),
        ];
        let detail = "x".repeat(DETAIL_LIMIT);
        updates.extend((0..STEP_LIMIT).map(|index| update(index, &detail).of("busy")));
        updates.push(update(STEP_LIMIT, "the run's own step"));
        updates.extend(
            (0..SUBAGENT_LIMIT)
                .map(|index| StepUpdate::subagent(&format!("more-{index}"), "", running, true)),
        );
        capture.record(&app.core, &fixture.run_id, updates).unwrap();
        capture.flush(&app.core, &fixture.run_id).unwrap();
        let steps = app.run_work_steps(&fixture.run_id).unwrap().unwrap();
        assert_eq!(steps.len(), SUBAGENT_LIMIT + 1);
        let busy = &steps[0].subagents.as_ref().unwrap()[0];
        assert!(busy.work_size() <= SUBAGENT_WORK_LIMIT);
        assert_eq!(busy.steps.len() + busy.omitted_steps as usize, STEP_LIMIT);
        assert_eq!(
            busy.steps.last().unwrap().id,
            Some((STEP_LIMIT - 1).to_string())
        );
        let quiet = &steps[1].subagents.as_ref().unwrap()[0];
        assert_eq!((quiet.steps.len(), quiet.omitted_steps), (1, 0));
        assert_eq!(steps[2].kind, RunWorkStepKind::Command);
    }

    fn update(id: usize, detail: &str) -> StepUpdate {
        StepUpdate {
            id: id.to_string(),
            kind: RunWorkStepKind::Command,
            label: "cargo test".into(),
            detail: Some(detail.into()),
            started: true,
            ended: false,
            append_detail: false,
            subagents: None,
            parent: None,
            edits: FileEdits::None,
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

    /// SPEC-034 D5: an agent message settles as commentary after the work that followed it, so
    /// it goes in at its position; its text keeps its own, larger bound.
    #[test]
    fn commentary_goes_in_at_its_position_with_its_own_bound() {
        let fixture = ProposalFixture::new();
        let app = fixture.app();
        let mut capture = begin(&app.core, &fixture.run_id).unwrap();
        let text = "a".repeat(DETAIL_LIMIT * 2);
        capture
            .record(&app.core, &fixture.run_id, vec![update(1, &text)])
            .unwrap();
        let commentary = StepUpdate {
            id: "text-1".into(),
            kind: RunWorkStepKind::Commentary,
            label: "Agent message".into(),
            detail: Some(text.clone()),
            started: true,
            ended: true,
            append_detail: false,
            subagents: None,
            parent: None,
            edits: FileEdits::None,
        };
        assert_eq!(capture.len(), 1);
        capture
            .insert(
                &app.core,
                &fixture.run_id,
                vec![PositionedStep {
                    position: 0,
                    started_at: UNIX_EPOCH + Duration::from_millis(1234),
                    update: commentary,
                }],
            )
            .unwrap();
        let steps = app.run_work_steps(&fixture.run_id).unwrap().unwrap();
        assert_eq!(steps[0].kind, RunWorkStepKind::Commentary);
        assert_eq!(
            steps[0].started_at.as_deref(),
            Some("1970-01-01T00:00:01.234Z")
        );
        assert_eq!(steps[0].detail.as_deref(), Some(text.as_str()));
        assert_eq!(steps[1].kind, RunWorkStepKind::Command);
        assert!(steps[1].detail.as_ref().unwrap().len() <= DETAIL_LIMIT);
    }

    /// A thought or commentary reads as rendered Markdown, sanitized like a proposed file and
    /// with an options block left plain; the record itself keeps only the text.
    #[test]
    fn thoughts_and_commentary_read_as_rendered_markdown() {
        let fixture = ProposalFixture::new();
        let app = fixture.app();
        let mut capture = begin(&app.core, &fixture.run_id).unwrap();
        let text = "**Bold** and `code`\n\n- one\n- two\n- [ ] task\n\n<script>alert(1)</script>\n\n```peer-spec-options\n{}\n```\n";
        let step = |id: &str, kind| StepUpdate {
            id: id.into(),
            kind,
            label: "Agent message".into(),
            detail: Some(text.into()),
            started: true,
            ended: true,
            append_detail: false,
            subagents: None,
            parent: None,
            edits: FileEdits::None,
        };
        capture
            .record(
                &app.core,
                &fixture.run_id,
                vec![
                    step("thought", RunWorkStepKind::ReasoningSummary),
                    step("message", RunWorkStepKind::Commentary),
                    update(2, "**not rendered**"),
                ],
            )
            .unwrap();
        capture.flush(&app.core, &fixture.run_id).unwrap();
        let steps = app.run_work_steps(&fixture.run_id).unwrap().unwrap();
        for step in &steps[..2] {
            let html = step.html.as_deref().unwrap();
            assert!(html.contains("<strong>Bold</strong>"), "{html}");
            assert!(html.contains("<code>code</code>"), "{html}");
            assert!(html.contains("<ul>\n<li>one</li>"), "{html}");
            assert!(!html.contains("<script"), "{html}");
            assert!(html.contains("&lt;script&gt;"), "{html}");
            assert!(
                html.contains("<pre><code class=\"language-peer-spec-options\">"),
                "{html}"
            );
            assert!(!html.contains("peer-option"), "{html}");
            assert!(!html.contains("<input"), "{html}");
        }
        assert_eq!(steps[2].html, None);
        let conversation = app
            .conversation_work_steps(&app.agent_run(&fixture.run_id).unwrap().conversation_id)
            .unwrap();
        assert_eq!(
            conversation[0].steps.as_ref().unwrap()[1].html,
            steps[1].html
        );
        let stored: String = app
            .core
            .reads()
            .unwrap()
            .query_row(
                "SELECT json_extract(snapshot,'$.work_steps') FROM agent_runs WHERE id=?1",
                [&fixture.run_id],
                |row| row.get(0),
            )
            .unwrap();
        assert!(!stored.contains("<strong>"), "{stored}");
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
