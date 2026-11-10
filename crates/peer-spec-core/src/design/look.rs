//! The agent's look at a design (SPEC-035 D7): the `look_at_design` tool of Peer Spec's own MCP
//! server (`agent::tools`) renders a design screen of the turn's specification, as the turn's
//! working folder has it now, and gives the agent the picture.
//!
//! The core owns the look's authority, state, deadline and evidence; the host owns rendering and
//! pixels. Lifecycle of one look:
//! 1. A tool call of a live turn ([`look_at_design`]) checks the screen (a design file of the
//!    turn's specification, present in its working folder) and the size (bounded; the default is
//!    the design request's viewport, otherwise 16:10), registers a pending look in memory
//!    ([`Looks`]) and publishes [`ChangeKind::LookRequested`].
//! 2. The host's capture loop reads the pending looks ([`Workbench::pending_looks`]), renders
//!    each screen from the working folder (`DesignViewSource::AgentCopy`, authorized while a look
//!    of the run is pending, [`Looks::folder`]) and answers once
//!    ([`Workbench::answer_look`]).
//! 3. A picture is checked as a design picture, installed in the object store and recorded as
//!    run evidence (`agent_looks`, which the transcript joins to the provider's own tool-call
//!    step, [`attach_pictures`]); the tool returns it. A failed capture, [`LOOK_TIMEOUT`]
//!    without an answer, the turn's cancellation or the workbench closing return a tool error,
//!    and nothing is recorded.
//!
//! Pending looks are memory only: a look never outlives its tool call, so nothing is recovered
//! after a restart. Depends on `views` (the design file kind), `requests` (picture checks) and
//! `agent::tools` (the live turn); `agent::work_steps` reads [`attach_pictures`].

use super::requests::CaptureResult;
use crate::agent::tools::LiveTurn;
use crate::execution::recover_lock;
use crate::spec_path::SpecPath;
use crate::{ChangeKind, CoreState, Workbench, WorkbenchError, files};
use rusqlite::{Connection, params};
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::{Condvar, Mutex};
use std::time::{Duration, Instant};

/// How long the host has to answer a look, from its notice.
pub const LOOK_TIMEOUT: Duration = Duration::from_secs(30);
/// The shortest side a look renders, in CSS pixels.
pub const MINIMUM_LOOK_EDGE: u32 = 200;
/// The longest side a look renders: the longest side of a design picture.
pub const MAXIMUM_LOOK_EDGE: u32 = super::requests::MAXIMUM_PICTURE_EDGE;
/// The width of a look outside a design request that names none.
const DEFAULT_WIDTH: u32 = 1280;
/// How often a waiting tool call checks its turn's cancellation.
const POLL: Duration = Duration::from_millis(100);
/// How long a picture being stored may still take after the deadline passed.
const STORE_GRACE: Duration = Duration::from_secs(10);
/// Most characters of a reason the host gives for a failed capture.
const MAXIMUM_REASON_CHARS: usize = 256;

/// Schema 47 → 48 (SPEC-035 D7): the pictures agents looked at, as run evidence. `number` orders a
/// run's looks; the object `digest` stays referenced while the row exists (`attachments`'
/// references). Rows go with their run.
pub(crate) const SCHEMA: &str = "
CREATE TABLE agent_looks (
    run_id TEXT NOT NULL REFERENCES agent_runs(id),
    number INTEGER NOT NULL CHECK(number >= 1),
    screen_path TEXT NOT NULL,
    width INTEGER NOT NULL CHECK(width BETWEEN 1 AND 16384),
    height INTEGER NOT NULL CHECK(height BETWEEN 1 AND 16384),
    digest TEXT NOT NULL CHECK(length(digest)=64),
    media_type TEXT NOT NULL CHECK(media_type IN ('image/png','image/jpeg')),
    bytes INTEGER NOT NULL CHECK(bytes >= 1),
    PRIMARY KEY(run_id,number)
);
CREATE INDEX agent_looks_digest ON agent_looks(digest);
CREATE TRIGGER agent_looks_deleted BEFORE DELETE ON agent_runs BEGIN
    DELETE FROM agent_looks WHERE run_id=OLD.id;
END;";

/// A look the host renders: `screen_path` (relative to the specification's folder) of the working
/// folder of `run_id`, at `width` × `height` CSS pixels with a device scale of 1. Answered once
/// with [`Workbench::answer_look`] within [`LOOK_TIMEOUT`] of its notice.
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct PendingLook {
    pub look_id: String,
    pub run_id: String,
    pub specification_id: String,
    pub screen_path: String,
    pub width: u32,
    pub height: u32,
}

/// A picture an agent looked at, joined to its tool-call step when the transcript reads a run's
/// steps ([`attach_pictures`]). Served by its digest like an attachment.
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct LookedPicture {
    pub digest: String,
    /// `image/png` or `image/jpeg`.
    pub media_type: String,
    pub bytes: u64,
    pub screen_path: String,
    pub width: u32,
    pub height: u32,
}

/// What the agent sees of a look: the picture and its size.
pub(crate) struct Seen {
    pub bytes: Vec<u8>,
    pub media_type: &'static str,
    pub screen_path: String,
    pub width: u32,
    pub height: u32,
}

/// The pending looks of one workbench.
///
/// Ownership: part of [`CoreState`]. A tool call's thread registers a look and waits for it; the
/// host's answer moves it to `Answering` (so the deadline no longer takes it) and then to `Done`;
/// the waiting thread removes it. [`Self::close`] ends every wait.
#[derive(Default)]
pub(crate) struct Looks {
    state: Mutex<LooksState>,
    changed: Condvar,
}

#[derive(Default)]
struct LooksState {
    /// By look id; `order` keeps their notice order.
    pending: HashMap<String, Entry>,
    order: Vec<String>,
    /// Set when the workbench closes: no look waits or starts any more.
    closed: bool,
}

struct Entry {
    look: PendingLook,
    /// The turn's working folder the screen is rendered from.
    folder: PathBuf,
    progress: Progress,
}

enum Progress {
    Waiting,
    /// The host answered with a picture that is being stored.
    Answering,
    Done(Result<Seen, String>),
}

impl Looks {
    /// Ends every waiting look with a tool error and refuses new ones: the workbench closes.
    pub(crate) fn close(&self) {
        recover_lock(&self.state).closed = true;
        self.changed.notify_all();
    }

    /// The working folder of a pending look of `run_id`, which an `AgentCopy` view of
    /// `specification_id` shows. Errors: `Unavailable` (`not_looking`) when no look of the run is
    /// pending, `InvalidInput` when the run belongs to another specification.
    pub(crate) fn folder(
        &self,
        run_id: &str,
        specification_id: &str,
        not_looking: &str,
    ) -> Result<PathBuf, WorkbenchError> {
        let state = recover_lock(&self.state);
        let entry = state
            .pending
            .values()
            .find(|entry| {
                entry.look.run_id == run_id && !matches!(entry.progress, Progress::Done(_))
            })
            .ok_or_else(|| WorkbenchError::Unavailable(not_looking.into()))?;
        if entry.look.specification_id != specification_id {
            return Err(WorkbenchError::InvalidInput(
                "The run belongs to another specification.".into(),
            ));
        }
        Ok(entry.folder.clone())
    }

    /// Registers `look`, unless the workbench is closing.
    fn register(&self, look: PendingLook, folder: PathBuf) -> Result<(), String> {
        let mut state = recover_lock(&self.state);
        if state.closed {
            return Err(CLOSED.into());
        }
        state.order.push(look.look_id.clone());
        state.pending.insert(
            look.look_id.clone(),
            Entry {
                look,
                folder,
                progress: Progress::Waiting,
            },
        );
        Ok(())
    }

    /// Waits for the answer of `look_id` until `deadline`, the turn's cancellation or the close,
    /// then forgets the look.
    fn wait(&self, look_id: &str, turn: &LiveTurn, deadline: Instant) -> Result<Seen, String> {
        let mut state = recover_lock(&self.state);
        let outcome = loop {
            let progress = &state
                .pending
                .get(look_id)
                .expect("a waiting look stays registered until its wait ends")
                .progress;
            let now = Instant::now();
            match progress {
                Progress::Done(_) => {
                    let entry = remove(&mut state, look_id);
                    break match entry.progress {
                        Progress::Done(outcome) => outcome,
                        _ => unreachable!("the look was done"),
                    };
                }
                Progress::Waiting if state.closed => break Err(CLOSED.into()),
                Progress::Waiting if turn.cancellation.is_cancelled() => {
                    break Err("The turn was stopped before the screen could be shown.".into());
                }
                Progress::Waiting if now >= deadline => {
                    break Err(format!(
                        "No window could show the screen within {} seconds.",
                        LOOK_TIMEOUT.as_secs()
                    ));
                }
                Progress::Answering if now >= deadline + STORE_GRACE => {
                    break Err("The picture of the screen could not be kept in time.".into());
                }
                Progress::Waiting | Progress::Answering => {}
            }
            state = self
                .changed
                .wait_timeout(state, POLL)
                .unwrap_or_else(std::sync::PoisonError::into_inner)
                .0;
        };
        if state.pending.contains_key(look_id) {
            remove(&mut state, look_id);
        }
        outcome
    }

    /// The looks waiting for the host, oldest first.
    fn waiting(&self) -> Vec<PendingLook> {
        let state = recover_lock(&self.state);
        state
            .order
            .iter()
            .filter_map(|id| state.pending.get(id))
            .filter(|entry| matches!(entry.progress, Progress::Waiting))
            .map(|entry| entry.look.clone())
            .collect()
    }

    /// Takes the answer of `look_id`: a waiting look becomes `Answering`. Errors: `NotFound` when
    /// it is not waiting (answered, timed out, stopped, closed).
    fn take(&self, look_id: &str) -> Result<PendingLook, WorkbenchError> {
        let mut state = recover_lock(&self.state);
        let entry = state
            .pending
            .get_mut(look_id)
            .filter(|entry| matches!(entry.progress, Progress::Waiting))
            .ok_or_else(|| {
                WorkbenchError::NotFound("The agent no longer waits for this look.".into())
            })?;
        entry.progress = Progress::Answering;
        Ok(entry.look.clone())
    }

    /// Runs `commit` for the look `look_id` while it is `Answering`, holding the registry so the
    /// waiting call cannot give up in between, and ends the look with its result. Errors:
    /// `NotFound` (nothing committed) when the look no longer waits for the picture, and
    /// `commit`'s.
    fn complete(
        &self,
        look_id: &str,
        commit: impl FnOnce() -> Result<Seen, WorkbenchError>,
    ) -> Result<(), WorkbenchError> {
        let mut state = recover_lock(&self.state);
        let entry = state
            .pending
            .get_mut(look_id)
            .filter(|entry| matches!(entry.progress, Progress::Answering))
            .ok_or_else(|| {
                WorkbenchError::NotFound("The agent no longer waits for this look.".into())
            })?;
        let seen = commit()?;
        entry.progress = Progress::Done(Ok(seen));
        drop(state);
        self.changed.notify_all();
        Ok(())
    }

    /// Ends the answer of `look_id` with `outcome`.
    fn finish(&self, look_id: &str, outcome: Result<Seen, String>) {
        if let Some(entry) = recover_lock(&self.state).pending.get_mut(look_id) {
            entry.progress = Progress::Done(outcome);
        }
        self.changed.notify_all();
    }
}

/// The tool error of a look while the workbench closes.
const CLOSED: &str = "Peer Spec is closing, so the screen could not be shown.";

fn remove(state: &mut LooksState, look_id: &str) -> Entry {
    state.order.retain(|id| id != look_id);
    state
        .pending
        .remove(look_id)
        .expect("the look is registered")
}

/// Runs one `look_at_design` call of `turn` with the tool's `arguments`
/// (`{"screen": string, "width"?: integer, "height"?: integer}`): see the module documentation.
/// Blocks until the host answered or the look ended. Errors: the tool error's text for the agent.
pub(crate) fn look_at_design(
    core: &CoreState,
    turn: &LiveTurn,
    arguments: &serde_json::Value,
) -> Result<Seen, String> {
    let (screen_path, width, height) = look_arguments(turn, arguments)?;
    let look_id = uuid::Uuid::new_v4().to_string();
    let look = PendingLook {
        look_id: look_id.clone(),
        run_id: turn.run_id.clone(),
        specification_id: turn
            .specification_id
            .clone()
            .ok_or_else(|| "Design inspection requires a specification discussion.".to_owned())?,
        screen_path,
        width,
        height,
    };
    let deadline = Instant::now() + LOOK_TIMEOUT;
    core.design_looks().register(look, turn.folder.clone())?;
    core.changes().publish(ChangeKind::LookRequested {
        look_id: look_id.clone(),
    });
    core.design_looks().wait(&look_id, turn, deadline)
}

/// The checked screen and size of a call: a design file of the turn's specification present in
/// its working folder, and each side within [`MINIMUM_LOOK_EDGE`] and [`MAXIMUM_LOOK_EDGE`].
fn look_arguments(
    turn: &LiveTurn,
    arguments: &serde_json::Value,
) -> Result<(String, u32, u32), String> {
    let screen = arguments["screen"]
        .as_str()
        .ok_or("`screen` names the design to look at, relative to the specification folder.")?;
    let path = SpecPath::parse(screen.trim_start_matches("./"))
        .map_err(|_| format!("{screen} is not a path inside the specification folder."))?;
    if !matches!(files::kind(path.as_str()), crate::DocumentKind::Design) {
        return Err(format!(
            "{screen} is not a design; only an HTML file can be shown."
        ));
    }
    // Opened by names below the held folder, never by a joined path: a name such as `C:x.html` would
    // replace the folder in a joined path on Windows.
    let present = files::open_root(&turn.folder, None)
        .and_then(|folder| files::open_relative(&folder, &path, false))
        .is_ok_and(|file| file.metadata().is_ok_and(|metadata| metadata.is_file()));
    if !present {
        return Err(format!(
            "There is no design {screen} in the specification folder you are working in."
        ));
    }
    let side = |name: &str| -> Result<Option<u32>, String> {
        match &arguments[name] {
            serde_json::Value::Null => Ok(None),
            value => value
                .as_u64()
                .and_then(|value| u32::try_from(value).ok())
                .filter(|value| (MINIMUM_LOOK_EDGE..=MAXIMUM_LOOK_EDGE).contains(value))
                .map(Some)
                .ok_or_else(|| {
                    format!(
                        "`{name}` is a whole number of CSS pixels from {MINIMUM_LOOK_EDGE} to {MAXIMUM_LOOK_EDGE}."
                    )
                }),
        }
    };
    let (width, height) = (side("width")?, side("height")?);
    let (width, height) = match (width, height, turn.viewport) {
        (Some(width), Some(height), _) => (width, height),
        (None, height, Some((requested_width, requested_height))) => {
            (requested_width, height.unwrap_or(requested_height))
        }
        (Some(width), None, Some((_, requested_height))) => (width, requested_height),
        (width, height, None) => {
            let width = width.unwrap_or(DEFAULT_WIDTH);
            (width, height.unwrap_or(width * 10 / 16))
        }
    };
    let bounded = |side: u32| side.clamp(MINIMUM_LOOK_EDGE, MAXIMUM_LOOK_EDGE);
    Ok((path.as_str().to_owned(), bounded(width), bounded(height)))
}

impl Workbench {
    /// The looks waiting for the host, oldest first: read on [`ChangeKind::LookRequested`], after
    /// a `Resync` and when the host's capture loop starts. Reads memory only.
    pub fn pending_looks(&self) -> Vec<PendingLook> {
        self.core.design_looks().waiting()
    }

    /// Answers the pending look `look_id` with the host's capture of its screen: a picture is
    /// checked as a design picture (a PNG or JPEG of at most [`MAXIMUM_LOOK_EDGE`] pixels a
    /// side), installed in the object store and recorded as evidence of the look's run, and the
    /// agent gets it; a failure gives the agent the reason as a tool error.
    ///
    /// Errors: `NotFound` when the look is not waiting (answered, timed out, its turn stopped);
    /// `InvalidInput` or `Limit` for a picture that is refused, and storage errors; the agent then
    /// gets a tool error too.
    pub fn answer_look(&self, look_id: &str, result: CaptureResult) -> Result<(), WorkbenchError> {
        let looks = self.core.design_looks();
        let look = looks.take(look_id)?;
        let bytes = match result {
            CaptureResult::Failed(reason) => {
                let reason: String = reason.trim().chars().take(MAXIMUM_REASON_CHARS).collect();
                let reason = if reason.is_empty() {
                    "the capture failed".to_owned()
                } else {
                    reason
                };
                looks.finish(
                    look_id,
                    Err(format!("Couldn't show {}: {reason}", look.screen_path)),
                );
                return Ok(());
            }
            CaptureResult::Captured(bytes) => bytes,
        };
        let candidate = match super::requests::inspect_picture(1, &look.screen_path, &bytes)
            .and_then(|candidate| {
                self.core.objects().install(&candidate.digest, &bytes)?;
                Ok(candidate)
            }) {
            Ok(candidate) => candidate,
            Err(error) => {
                looks.finish(
                    look_id,
                    Err(format!(
                        "The picture of {} could not be kept: {error}",
                        look.screen_path
                    )),
                );
                return Err(error);
            }
        };
        // The row is written only while the call still waits for it, so the transcript never
        // shows a picture for a call that already failed.
        let recorded = looks.complete(look_id, || {
            self.record_look(&look, &candidate, bytes.len())?;
            Ok(Seen {
                bytes,
                media_type: candidate.media_type,
                screen_path: look.screen_path.clone(),
                width: look.width,
                height: look.height,
            })
        });
        if let Err(error) = recorded {
            // `NotFound`: the call gave up and nothing was committed.
            if !matches!(error, WorkbenchError::NotFound(_)) {
                looks.finish(
                    look_id,
                    Err(format!(
                        "The picture of {} could not be kept: {error}",
                        look.screen_path
                    )),
                );
            }
            return Err(error);
        }
        crate::agent::publish_run(&self.writer()?, &look.run_id)
    }

    /// Stores the checked picture `candidate` of `look` as evidence of its run.
    fn record_look(
        &self,
        look: &PendingLook,
        candidate: &crate::attachments::Candidate,
        size: usize,
    ) -> Result<(), WorkbenchError> {
        let state = self.writer()?;
        let transaction = rusqlite::Transaction::new_unchecked(
            &state.store.connection,
            rusqlite::TransactionBehavior::Immediate,
        )?;
        transaction.execute(
            "INSERT INTO agent_looks(run_id,number,screen_path,width,height,digest,media_type,bytes)
             VALUES(?1,(SELECT COALESCE(MAX(number),0)+1 FROM agent_looks WHERE run_id=?1),
                    ?2,?3,?4,?5,?6,?7)",
            params![
                look.run_id,
                look.screen_path,
                look.width,
                look.height,
                candidate.digest,
                candidate.media_type,
                size as i64
            ],
        )?;
        transaction.commit()?;
        Ok(())
    }
}

/// Internal observation identity used to join provider activity to its retained image. The
/// request snapshot identity is not part of the presentation DTO.
pub(crate) struct RunPicture {
    picture: LookedPicture,
    snapshot_id: Option<String>,
}

/// The pictures the agent of each run looked at, by run, in their order.
pub(crate) fn run_pictures(
    connection: &Connection,
    run_ids: &[&str],
) -> Result<HashMap<String, Vec<RunPicture>>, WorkbenchError> {
    let mut pictures: HashMap<String, Vec<RunPicture>> = HashMap::new();
    let mut query = connection.prepare_cached(
        "SELECT screen_path,width,height,digest,media_type,bytes,snapshot_id FROM agent_looks
         WHERE run_id=?1 ORDER BY number",
    )?;
    for run_id in run_ids {
        let rows = query.query_map([run_id], |row| {
            Ok(RunPicture {
                picture: LookedPicture {
                    screen_path: row.get(0)?,
                    width: row.get(1)?,
                    height: row.get(2)?,
                    digest: row.get(3)?,
                    media_type: row.get(4)?,
                    bytes: row.get::<_, i64>(5)? as u64,
                },
                snapshot_id: row.get(6)?,
            })
        })?;
        let rows = rows.collect::<Result<Vec<_>, _>>()?;
        if !rows.is_empty() {
            pictures.insert((*run_id).to_owned(), rows);
        }
    }
    Ok(pictures)
}

/// Joins `pictures` (one run's, in order) to the run's look steps (`RunWorkStepKind::ViewedImage`,
/// labelled with the screen the provider reported): each step takes the first picture not taken
/// yet of its screen. A failed look stored no picture, so its step keeps none; a step whose label
/// names no stored screen (a provider that did not report the argument) keeps none either, rather
/// than another look's picture.
pub(crate) fn attach_pictures(
    steps: &mut [crate::agent::RunWorkStep],
    mut pictures: Vec<RunPicture>,
) {
    for step in steps
        .iter_mut()
        .filter(|step| step.kind == crate::agent::RunWorkStepKind::ViewedImage)
    {
        if pictures.is_empty() {
            return;
        }
        let label = step.label.trim().replace('\\', "/");
        let label = label.strip_prefix("./").unwrap_or(&label);
        if let Some(index) = pictures.iter().position(|picture| {
            picture
                .snapshot_id
                .as_deref()
                .unwrap_or(&picture.picture.screen_path)
                == label
        }) {
            let picture = pictures.remove(index);
            if picture.snapshot_id.is_some() {
                step.label = "Viewed request snapshot".into();
            }
            step.picture = Some(picture.picture);
        }
    }
}

#[cfg(test)]
#[path = "look_tests.rs"]
mod tests;
