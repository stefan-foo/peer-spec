//! The look-again pass (SPEC-024 design §10, REQ-185, ADR-004): after an agent turn changed a
//! design of a request, Peer Spec renders the agent's copy, posts what it saw and starts exactly
//! one follow-up turn of the same agent context.
//!
//! The core owns eligibility, state, timeouts and recovery; the host owns rendering and pixels.
//! State lives in `design_checks` (schema in [`super::requests`]): a `Check` row per checked run
//! (`Pending`, then `Posted` or `Skipped` with its reason and the Peer Spec message), and a `Turn`
//! row per look-again turn (`Started`), which is never checked, so no pass chains, also after a
//! restart.
//!
//! Lifecycle:
//! 1. A run's worker calls [`Workbench::look_again_after_run`] after the run's outcome is
//!    committed and before it settles the discussion's follow-ups. A completed run is checked
//!    when it acted on a design request message whose switch was on, is not itself a look-again
//!    turn and its own derived proposal changes a screen of the request or a file such a screen
//!    loaded at send. A check row is recorded `Pending` and [`ChangeKind::LookAgainRequested`]
//!    is published; with [`MAXIMUM_PENDING_CHECKS`] already pending it is `Skipped` "Busy".
//! 2. While a check is pending it holds the discussion's agent context like a running turn: the
//!    follow-ups wait in their list (`agent::follow_ups`), a new turn of the context is refused
//!    as behind a running turn ([`looking`]), and an ask runs beside it (`agent::asks`).
//! 3. The host (the seam of SPEC-024 T5.4) reads the pending check
//!    ([`Workbench::pending_look_again_checks`]), renders each [`LookAgainScreen`] of the agent's
//!    copy at the request's size and answers once: [`Workbench::attach_look_again_pictures`]
//!    posts a Peer Spec message "How it looks at ‹w› × ‹h›" with the pictures as its attachments
//!    and starts the look-again turn acting on it in the same transaction; or
//!    [`Workbench::skip_look_again`] posts "Couldn't look at the result: ‹reason›" without a turn.
//! 4. The core skips a check that is still pending after [`LOOK_AGAIN_TIMEOUT`] ("No window could
//!    render it", [`LookAgainDeadlines`]), when the checked run is stopped ("Stopped") and, at the
//!    next start, a check pending when the app closed ([`skip_after_restart`]). After a skip the
//!    follow-ups are settled as at the run's end; after a posted check the look-again turn's end
//!    settles them.
//!
//! Depends on `requests` (stored requests, pictures), `conversations` (the Peer Spec message),
//! `review` (the run's proposal) and `agent` (the run, the app turn and the follow-ups); `agent`
//! calls the hooks above and reads [`pending_in_conversation`].
use super::request_context::PictureRole;
use super::requests::{
    CaptureResult, CapturedPicture, DesignAction, DesignViewport, PreparedPicture,
};
use crate::agent::{AgentChoice, AgentRunStatus, WorkbenchHandle, WorkerPhase};
use crate::execution::recover_lock;
use crate::spec_path::SpecPath;
use crate::{ChangeKind, Workbench, WorkbenchError, files};
use rusqlite::{Connection, OptionalExtension, params};
use std::collections::HashMap;
use std::path::Path;
use std::sync::{Arc, Condvar, Mutex, PoisonError};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

/// How long the host has to answer a check, for all its screens (design §16).
pub const LOOK_AGAIN_TIMEOUT: Duration = Duration::from_secs(30);
/// Most checks pending at once: the host's capture queue. A check beyond it is skipped "Busy".
pub const MAXIMUM_PENDING_CHECKS: i64 = 4;
/// Most screens one check renders (REQ-185.1).
pub const MAXIMUM_LOOK_AGAIN_SCREENS: usize = 4;
/// Most screens of a variation result, each shown in its three alternatives, so that the
/// pictures fit a message's attachment limit.
pub const MAXIMUM_VARIATION_SCREENS: usize = 3;
/// The reason of a check the host did not answer in time.
pub const NO_WINDOW: &str = "No window could render it";
/// The reason of a check beyond [`MAXIMUM_PENDING_CHECKS`].
pub const BUSY: &str = "Busy";
/// The reason of a check whose run was stopped.
pub const STOPPED: &str = "Stopped";
/// The reason of a check pending when the app closed.
pub const CLOSED: &str = "Peer Spec closed before it could look";
/// The Peer Spec message of a skipped check, before its reason (REQ-185.3).
const SKIPPED: &str = "Couldn't look at the result: ";
/// Most characters of a reason the host gives.
const MAXIMUM_REASON_CHARS: usize = 256;
/// The reason a failed capture records when the host gave none.
const CAPTURE_FAILED: &str = "The capture failed";

/// One rendering a check asks for: a screen of the request (relative to its specification's
/// folder) in the agent's copy, and for a variation result one of its alternatives.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LookAgainScreen {
    pub screen_path: String,
    /// 1–3 for a variation result; `None` otherwise.
    pub variant: Option<u8>,
}

/// A pending look-again check as the host renders it (SPEC-024 T5.4): the agent's copy of the
/// context of `run_id` (its workspace stays as the run left it while the check holds the
/// context), each screen at `viewport`. Answered once with
/// [`Workbench::attach_look_again_pictures`] or [`Workbench::skip_look_again`] within
/// [`LOOK_AGAIN_TIMEOUT`] of the notice.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LookAgainCheck {
    /// The checked run.
    pub run_id: String,
    pub conversation_id: String,
    pub specification_id: String,
    /// The request's size, which each screen is rendered at.
    pub viewport: DesignViewport,
    /// In the request's place order, at most [`MAXIMUM_LOOK_AGAIN_SCREENS`] screens (for a
    /// variation result [`MAXIMUM_VARIATION_SCREENS`], each with variants 1–3).
    pub screens: Vec<LookAgainScreen>,
}

/// The refusal of a new turn of a discussion whose look-again check is pending, as behind a
/// running turn: its follow-ups wait in their list instead.
pub(crate) fn looking() -> WorkbenchError {
    WorkbenchError::Conflict(
        "Peer Spec is looking at your agent's result. The next turn starts after that.".into(),
    )
}

/// Whether a look-again check of a run of `conversation_id` is pending.
pub(crate) fn pending_in_conversation(
    connection: &Connection,
    conversation_id: &str,
) -> Result<bool, WorkbenchError> {
    Ok(connection.query_row(
        "SELECT EXISTS(SELECT 1 FROM design_checks d JOIN messages m ON m.id=d.message_id
             WHERE d.kind='Check' AND d.state='Pending' AND m.conversation_id=?1)",
        [conversation_id],
        |row| row.get(0),
    )?)
}

/// The design request message whose posted check's Peer Spec message is `message_id`: the
/// request a look-again turn acts on again; `None` for any other message.
pub(crate) fn checked_request(
    connection: &Connection,
    message_id: &str,
) -> Result<Option<String>, WorkbenchError> {
    Ok(connection
        .query_row(
            "SELECT message_id FROM design_checks
             WHERE kind='Check' AND state='Posted' AND posted_message_id=?1",
            [message_id],
            |row| row.get(0),
        )
        .optional()?)
}

/// Skips every check still pending at start-up with [`CLOSED`] and posts that message, before any
/// interface or worker runs (REQ-185.4); the check never runs later and no turn starts. Its
/// discussion's follow-ups were held by the restart already.
pub(crate) fn skip_after_restart(connection: &Connection) -> Result<(), WorkbenchError> {
    let transaction =
        rusqlite::Transaction::new_unchecked(connection, rusqlite::TransactionBehavior::Immediate)?;
    let pending: Vec<(String, String)> = transaction
        .prepare(
            "SELECT d.run_id,m.conversation_id FROM design_checks d
             JOIN messages m ON m.id=d.message_id
             WHERE d.kind='Check' AND d.state='Pending' ORDER BY m.ordinal",
        )?
        .query_map([], |row| Ok((row.get(0)?, row.get(1)?)))?
        .collect::<Result<_, _>>()?;
    for (run_id, conversation_id) in pending {
        record_skip(&transaction, &run_id, &conversation_id, CLOSED)?;
    }
    transaction.commit()?;
    Ok(())
}

/// Posts the Peer Spec message of a skipped check and records the skip, inside the caller's
/// transaction. Returns `false` when the check is not pending (any more).
fn record_skip(
    transaction: &Connection,
    run_id: &str,
    conversation_id: &str,
    reason: &str,
) -> Result<bool, WorkbenchError> {
    if !is_pending(transaction, run_id)? {
        return Ok(false);
    }
    let message_id = uuid::Uuid::new_v4().to_string();
    crate::conversations::post_peer_spec_message(
        transaction,
        conversation_id,
        &message_id,
        &format!("{SKIPPED}{reason}"),
    )?;
    transaction.execute(
        "UPDATE design_checks SET state='Skipped',reason=?2,posted_message_id=?3
         WHERE run_id=?1 AND kind='Check' AND state='Pending'",
        params![run_id, reason, message_id],
    )?;
    Ok(true)
}

fn is_pending(connection: &Connection, run_id: &str) -> Result<bool, WorkbenchError> {
    Ok(connection.query_row(
        "SELECT EXISTS(SELECT 1 FROM design_checks
             WHERE run_id=?1 AND kind='Check' AND state='Pending')",
        [run_id],
        |row| row.get(0),
    )?)
}

/// The refusal of an answer for a check that is not pending: it was answered, skipped (timed out,
/// stopped) or its discussion was deleted.
fn not_pending() -> WorkbenchError {
    WorkbenchError::NotFound("This look-again check is no longer pending.".into())
}

/// The facts of a design request a check is decided and rendered from.
struct CheckedRequest {
    message_id: String,
    conversation_id: String,
    action: DesignAction,
    viewport: DesignViewport,
    look_again: bool,
    /// Project-relative (or, for a standalone specification and a replica,
    /// specification-relative) paths the request's views loaded at send.
    loaded_paths: Vec<String>,
    /// The places' screens in place order, each once.
    screens: Vec<String>,
}

impl CheckedRequest {
    /// The design request of `message_id`; `None` for a message without one.
    fn load(connection: &Connection, message_id: &str) -> Result<Option<Self>, WorkbenchError> {
        let Some((action, width, height, name, loaded, look_again, conversation_id)) = connection
            .query_row(
                "SELECT r.action,r.viewport_width,r.viewport_height,r.size_name,r.loaded_paths,
                        r.look_again,m.conversation_id
                 FROM design_requests r JOIN messages m ON m.id=r.message_id
                 WHERE r.message_id=?1",
                [message_id],
                |row| {
                    Ok((
                        row.get::<_, String>(0)?,
                        row.get(1)?,
                        row.get(2)?,
                        row.get(3)?,
                        row.get::<_, String>(4)?,
                        row.get(5)?,
                        row.get(6)?,
                    ))
                },
            )
            .optional()?
        else {
            return Ok(None);
        };
        let mut screens: Vec<String> = Vec::new();
        for screen in connection
            .prepare(
                "SELECT screen_path FROM design_places WHERE owner_kind='Message' AND owner_id=?1
                 ORDER BY number",
            )?
            .query_map([message_id], |row| row.get::<_, String>(0))?
        {
            let screen = screen?;
            if !screens.contains(&screen) {
                screens.push(screen);
            }
        }
        Ok(Some(Self {
            message_id: message_id.to_owned(),
            conversation_id,
            action: DesignAction::from_stored(&action)?,
            viewport: DesignViewport {
                width,
                height,
                name,
            },
            look_again,
            loaded_paths: serde_json::from_str(&loaded)?,
            screens,
        }))
    }

    /// The screens a check of a proposal changing `affected` (specification-relative paths)
    /// renders: the request's screens the proposal changes, or all of them when it changes a
    /// file the request's views loaded (a stylesheet, a script, an image); none when it changes
    /// neither. `folder` is the specification's folder below the root the loaded paths are
    /// relative to. Limited to [`MAXIMUM_LOOK_AGAIN_SCREENS`]. A Variations request whose changed
    /// screens include some of `variation_screens` (specification-relative, holding valid
    /// variation markup, design §19) renders those, at most [`MAXIMUM_VARIATION_SCREENS`], each in
    /// its three alternatives; without any it is checked as an ordinary result.
    fn screens_to_check(
        &self,
        affected: &[String],
        folder: Option<&SpecPath>,
        variation_screens: &[String],
    ) -> Result<Vec<LookAgainScreen>, WorkbenchError> {
        let affected = affected
            .iter()
            .map(|path| SpecPath::parse(path))
            .collect::<Result<Vec<_>, _>>()?;
        let loaded = self
            .loaded_paths
            .iter()
            .map(|path| SpecPath::parse(path))
            .collect::<Result<Vec<_>, _>>()?;
        let loaded_changed = affected.iter().any(|path| {
            let in_root = match folder {
                Some(folder) => folder.join_path(path),
                None => path.clone(),
            };
            loaded.contains(&in_root)
        });
        let mut changed = Vec::new();
        for screen in &self.screens {
            if loaded_changed || affected.contains(&SpecPath::parse(screen)?) {
                changed.push(screen.clone());
            }
        }
        let varied: Vec<String> = changed
            .iter()
            .filter(|screen| variation_screens.contains(screen))
            .cloned()
            .collect();
        Ok(if self.action == DesignAction::Variations && !varied.is_empty() {
            varied
                .into_iter()
                .take(MAXIMUM_VARIATION_SCREENS)
                .flat_map(|screen_path| {
                    (1..=3).map(move |variant| LookAgainScreen {
                        screen_path: screen_path.clone(),
                        variant: Some(variant),
                    })
                })
                .collect()
        } else {
            changed
                .into_iter()
                .take(MAXIMUM_LOOK_AGAIN_SCREENS)
                .map(|screen_path| LookAgainScreen {
                    screen_path,
                    variant: None,
                })
                .collect()
        })
    }
}

/// What a check's answer does once the pictures were checked.
enum Answer {
    /// Post the pictures and start the look-again turn.
    Pictures(Vec<PreparedPicture>),
    /// No picture could be taken: skip with the first reason.
    Skip(String),
}

/// What the transaction of a posted check ended with.
enum Posted {
    /// Committed: the look-again turn to launch.
    Started(crate::agent::submission::AdmittedAppTurn),
    /// Refused (the message's attachment limits, or the turn's admission): nothing was written;
    /// the check is skipped with the refusal.
    Refused(String),
}

impl Workbench {
    /// Records the look-again check of the run `run_id` whose outcome its worker just committed
    /// (module documentation, step 1). Called by that worker before it settles the discussion's
    /// follow-ups; a run that was stopped is not passed. A failure is logged with its code and
    /// leaves the run unchecked: the follow-ups then settle as without a pass.
    pub(crate) fn look_again_after_run(&self, run_id: &str) {
        if let Err(error) = self.begin_look_again(run_id) {
            crate::diagnostics_log::warning(
                "design.look_again",
                format_args!("run {run_id} was not checked ({})", error.code()),
            );
        }
    }

    fn begin_look_again(&self, run_id: &str) -> Result<(), WorkbenchError> {
        if self.agents.is_closing() {
            return Ok(());
        }
        let run = self.agent_run(run_id)?;
        if run.status != AgentRunStatus::Completed {
            return Ok(());
        }
        let checked: bool = self.core.reads()?.query_row(
            "SELECT EXISTS(SELECT 1 FROM design_checks WHERE run_id=?1)",
            [run_id],
            |row| row.get(0),
        )?;
        // A look-again turn has a `Turn` row and is never checked; nor is a run twice.
        if checked {
            return Ok(());
        }
        let trigger = self.agent_action(run_id)?.trigger_message_id;
        let Some(request) = CheckedRequest::load(&*self.core.reads()?, &trigger)? else {
            return Ok(());
        };
        // A new screen has no screen of its request to look at again (design §10).
        if !request.look_again
            || request.action == DesignAction::NewScreen
            || request.screens.is_empty()
        {
            return Ok(());
        }
        let Some(proposal) = self.agent_run_proposal(run_id)? else {
            return Ok(());
        };
        let folder = self.specification_folder(run.require_specification()?)?;
        let variation_screens = self.variation_screens(&request, Some(&proposal))?;
        if request
            .screens_to_check(&proposal.affected_paths, folder.as_ref(), &variation_screens)?
            .is_empty()
        {
            return Ok(());
        }
        let state = self.writer()?;
        let transaction = rusqlite::Transaction::new_unchecked(
            &state.store.connection,
            rusqlite::TransactionBehavior::Immediate,
        )?;
        let checked: bool = transaction.query_row(
            "SELECT EXISTS(SELECT 1 FROM design_checks WHERE run_id=?1)",
            [run_id],
            |row| row.get(0),
        )?;
        if checked {
            return Ok(());
        }
        let pending: i64 = transaction.query_row(
            "SELECT COUNT(*) FROM design_checks d JOIN messages m ON m.id=d.message_id
             WHERE d.kind='Check' AND d.state='Pending'",
            [],
            |row| row.get(0),
        )?;
        transaction.execute(
            "INSERT INTO design_checks(run_id,message_id,kind,state) VALUES(?1,?2,'Check','Pending')",
            params![run_id, request.message_id],
        )?;
        if pending >= MAXIMUM_PENDING_CHECKS {
            record_skip(&transaction, run_id, &request.conversation_id, BUSY)?;
            transaction.commit()?;
            return crate::conversations::publish_changed(&state, &request.conversation_id);
        }
        transaction.commit()?;
        state.publish(ChangeKind::LookAgainRequested {
            run_id: run_id.to_owned(),
        })?;
        drop(state);
        self.agents.look_again.watch(run_id, self.handle());
        Ok(())
    }

    /// The screens (specification-relative) of a Variations `request`'s `proposal` whose after
    /// side holds valid variation markup (design §19); none for any other request.
    fn variation_screens(
        &self,
        request: &CheckedRequest,
        proposal: Option<&crate::review::ProposalSummary>,
    ) -> Result<Vec<String>, WorkbenchError> {
        let (DesignAction::Variations, Some(proposal)) = (request.action, proposal) else {
            return Ok(Vec::new());
        };
        let (_, entries) = crate::review::proposal_record(&*self.core.reads()?, &proposal.proposal_id)?;
        let mut screens = Vec::new();
        for entry in entries {
            if super::variations::variation_text(&self.core, &entry)?.is_some() {
                screens.push(entry.relative_path);
            }
        }
        Ok(screens)
    }

    /// The pending look-again checks, oldest first, for the host to render (SPEC-024 T5.4): on
    /// [`ChangeKind::LookAgainRequested`], and after a `Resync` or its own start to find checks it
    /// has not answered. Reads only.
    pub fn pending_look_again_checks(&self) -> Result<Vec<LookAgainCheck>, WorkbenchError> {
        let pending: Vec<String> = self
            .core
            .reads()?
            .prepare(
                "SELECT d.run_id FROM design_checks d JOIN messages m ON m.id=d.message_id
                 WHERE d.kind='Check' AND d.state='Pending' ORDER BY m.ordinal",
            )?
            .query_map([], |row| row.get(0))?
            .collect::<Result<_, _>>()?;
        let mut checks = Vec::with_capacity(pending.len());
        for run_id in pending {
            if let Some(check) = self.look_again_check(&run_id)? {
                checks.push(check);
            }
        }
        Ok(checks)
    }

    /// The pending check of `run_id`, or `None` when it has none pending (answered, skipped or
    /// never checked). Reads only.
    pub fn look_again_check(&self, run_id: &str) -> Result<Option<LookAgainCheck>, WorkbenchError> {
        crate::conversations::valid_id(run_id)?;
        let request = {
            let reads = self.core.reads()?;
            let message_id: Option<String> = reads
                .query_row(
                    "SELECT message_id FROM design_checks
                     WHERE run_id=?1 AND kind='Check' AND state='Pending'",
                    [run_id],
                    |row| row.get(0),
                )
                .optional()?;
            match message_id {
                Some(message_id) => CheckedRequest::load(&reads, &message_id)?,
                None => None,
            }
        };
        let Some(request) = request else {
            return Ok(None);
        };
        let run = self.agent_run(run_id)?;
        let specification_id = run.require_specification()?.to_owned();
        let proposal = self.agent_run_proposal(run_id)?;
        let variation_screens = self.variation_screens(&request, proposal.as_ref())?;
        let affected = proposal
            .map(|proposal| proposal.affected_paths)
            .unwrap_or_default();
        let folder = self.specification_folder(&specification_id)?;
        let screens = request.screens_to_check(&affected, folder.as_ref(), &variation_screens)?;
        Ok(Some(LookAgainCheck {
            run_id: run_id.to_owned(),
            conversation_id: request.conversation_id,
            specification_id,
            viewport: request.viewport,
            screens,
        }))
    }

    /// Answers the pending check of `run_id` with the host's `pictures` of the agent's copy, one
    /// per screen of [`Self::look_again_check`] in any order (a screen that could not be captured
    /// as [`CaptureResult::Failed`] with its reason). In one transaction it posts a Peer Spec
    /// message "How it looks at ‹w› × ‹h›" with the pictures as its attachments (`design_pictures`
    /// role `LookAgain`), marks the check `Posted` and starts one turn of the same agent context,
    /// with the checked run's model, acting on that message; the turn revises the pending
    /// proposal as any follow-up does, or forms a new one when it was decided meanwhile. When no
    /// screen could be captured, the check is skipped with the first reason instead; when the
    /// pictures exceed the message's attachment limits or the turn's admission is refused, it is
    /// skipped with that refusal.
    ///
    /// Errors: `NotFound` when the check is not pending (answered, timed out, stopped or its
    /// discussion deleted); `InvalidInput` (or `Limit`) for pictures that do not name each screen
    /// once or are not PNG or JPEG images within the picture limits, which leaves the check
    /// pending.
    pub fn attach_look_again_pictures(
        &self,
        run_id: &str,
        pictures: Vec<CapturedPicture>,
    ) -> Result<(), WorkbenchError> {
        let check = self.look_again_check(run_id)?.ok_or_else(not_pending)?;
        let answer = prepare_answer(&check, pictures)?;
        let pictures = match answer {
            Answer::Skip(reason) => return self.skip_check(run_id, &reason, false),
            Answer::Pictures(pictures) => pictures,
        };
        for picture in &pictures {
            picture.install(self.core.objects())?;
        }
        let run = self.agent_run(run_id)?;
        let owner = crate::conversations::DiscussionOwner::specification(&check.specification_id);
        let turn = self.prepare_app_turn(
            &owner,
            AgentChoice {
                model: run.requested_model.clone(),
                reasoning_effort: run.requested_reasoning_effort.clone(),
                integrations: None,
            },
        );
        let state = self.app_turn_writer()?;
        let transaction = rusqlite::Transaction::new_unchecked(
            &state.store.connection,
            rusqlite::TransactionBehavior::Immediate,
        )?;
        let posted = self.post_check(&state, &transaction, &check, &pictures, turn)?;
        match posted {
            Posted::Started(admitted) => {
                transaction.commit()?;
                crate::conversations::publish_changed(&state, &check.conversation_id)?;
                self.agents.look_again.forget(run_id);
                self.launch_app_turn(state, admitted)
            }
            Posted::Refused(reason) => {
                drop(transaction);
                drop(state);
                self.skip_check(run_id, &reason, false)
            }
        }
    }

    /// The transaction of a posted check: the message with its pictures, the check's state and
    /// the look-again turn with its `Turn` row. Commits nothing.
    fn post_check(
        &self,
        state: &crate::WriterSection<'_>,
        transaction: &Connection,
        check: &LookAgainCheck,
        pictures: &[PreparedPicture],
        turn: crate::agent::submission::AppTurn,
    ) -> Result<Posted, WorkbenchError> {
        if !is_pending(transaction, &check.run_id)? {
            return Err(not_pending());
        }
        let request_message: String = transaction.query_row(
            "SELECT message_id FROM design_checks WHERE run_id=?1 AND kind='Check'",
            [&check.run_id],
            |row| row.get(0),
        )?;
        let message_id = uuid::Uuid::new_v4().to_string();
        crate::conversations::post_peer_spec_message(
            transaction,
            &check.conversation_id,
            &message_id,
            &format!(
                "How it looks at {} × {}",
                check.viewport.width, check.viewport.height
            ),
        )?;
        match super::requests::attach_pictures(
            transaction,
            &message_id,
            PictureRole::LookAgain,
            pictures,
        ) {
            Ok(()) => {}
            Err(WorkbenchError::Limit(reason)) => return Ok(Posted::Refused(reason)),
            Err(error) => return Err(error),
        }
        transaction.execute(
            "UPDATE design_checks SET state='Posted',posted_message_id=?2
             WHERE run_id=?1 AND kind='Check'",
            params![check.run_id, message_id],
        )?;
        let message_version =
            crate::conversations::required_conversation(transaction, &check.conversation_id)?
                .message_version;
        let turn_id = uuid::Uuid::new_v4().to_string();
        let admitted = match self.admit_app_turn(
            state,
            transaction,
            &turn_id,
            (&check.conversation_id, &message_id, message_version),
            turn,
        ) {
            Ok(admitted) => admitted,
            Err(
                refusal @ (WorkbenchError::Conflict(_)
                | WorkbenchError::Unavailable(_)
                | WorkbenchError::Limit(_)
                | WorkbenchError::ModeChangePending(_)
                | WorkbenchError::AgentCapacity(_)
                | WorkbenchError::ProjectNotTrusted(_)
                | WorkbenchError::ProviderSetupRequired(_)),
            ) => return Ok(Posted::Refused(refusal.to_string())),
            Err(error) => return Err(error),
        };
        transaction.execute(
            "INSERT INTO design_checks(run_id,message_id,kind,state,posted_message_id)
             VALUES(?1,?2,'Turn','Started',?3)",
            params![admitted.run_id, request_message, message_id],
        )?;
        Ok(Posted::Started(admitted))
    }

    /// Answers the pending check of `run_id` without pictures: the host could not render or
    /// capture the agent's copy (no window, the platform cannot capture, the frame did not become
    /// ready). Posts "Couldn't look at the result: ‹reason›", marks the check `Skipped` and starts
    /// no turn; the discussion's waiting follow-ups are then settled as at the run's end.
    ///
    /// Errors: `NotFound` when the check is not pending; `InvalidInput` (or `Limit`) for a blank
    /// reason or one longer than 256 characters.
    pub fn skip_look_again(&self, run_id: &str, reason: &str) -> Result<(), WorkbenchError> {
        crate::conversations::valid_id(run_id)?;
        let reason = valid_reason(reason)?;
        self.skip_check(run_id, reason, false)
    }

    /// Cancels the pending check of `run_id` when its run is stopped (REQ-185.3): skipped
    /// "Stopped", and the waiting follow-ups are held as after a stopped turn. A run without a
    /// pending check is left alone.
    pub(crate) fn stop_look_again(&self, run_id: &str) -> Result<(), WorkbenchError> {
        if !is_pending(&*self.core.reads()?, run_id)? {
            return Ok(());
        }
        match self.skip_check(run_id, STOPPED, true) {
            Err(WorkbenchError::NotFound(_)) => Ok(()),
            outcome => outcome,
        }
    }

    /// Skips a check whose deadline passed ([`LookAgainDeadlines`]); one answered meanwhile is
    /// left alone, and a failure is logged with its code.
    fn expire_look_again(&self, run_id: &str) {
        match self.skip_check(run_id, NO_WINDOW, false) {
            Ok(()) | Err(WorkbenchError::NotFound(_)) => {}
            Err(error) => crate::diagnostics_log::warning(
                "design.look_again",
                format_args!(
                    "the check of run {run_id} did not expire ({})",
                    error.code()
                ),
            ),
        }
    }

    /// Skips the pending check of `run_id` with `reason`, then settles the discussion's
    /// follow-ups as at the run's end (`stopped` holds them). Errors: `NotFound` when the check
    /// is not pending.
    fn skip_check(&self, run_id: &str, reason: &str, stopped: bool) -> Result<(), WorkbenchError> {
        {
            let state = self.writer()?;
            let transaction = rusqlite::Transaction::new_unchecked(
                &state.store.connection,
                rusqlite::TransactionBehavior::Immediate,
            )?;
            let conversation_id: Option<String> = transaction
                .query_row(
                    "SELECT m.conversation_id FROM design_checks d JOIN messages m ON m.id=d.message_id
                     WHERE d.run_id=?1 AND d.kind='Check' AND d.state='Pending'",
                    [run_id],
                    |row| row.get(0),
                )
                .optional()?;
            let Some(conversation_id) = conversation_id else {
                return Err(not_pending());
            };
            record_skip(&transaction, run_id, &conversation_id, reason)?;
            transaction.commit()?;
            crate::conversations::publish_changed(&state, &conversation_id)?;
        }
        self.agents.look_again.forget(run_id);
        self.settle_follow_ups(run_id, stopped, &WorkerPhase::default());
        Ok(())
    }

    /// The folder of `specification_id` below the root its views' loaded paths are relative to
    /// (`design::views`, D18, D29): its project for a specification of a project, none for a
    /// standalone specification and a replica, whose views are rooted at the specification.
    fn specification_folder(
        &self,
        specification_id: &str,
    ) -> Result<Option<SpecPath>, WorkbenchError> {
        if matches!(
            crate::collaboration::replica::authority(&*self.core.reads()?, specification_id)?,
            crate::collaboration::replica::Authority::Replica { .. }
        ) {
            return Ok(None);
        }
        let catalog = self.core.catalog();
        let row = crate::specification(&catalog, specification_id)?;
        match &row.project_id {
            Some(project_id) => {
                let project = crate::project(&catalog, project_id)?;
                Ok(Some(files::spec_path_below(
                    Path::new(&project.path),
                    Path::new(&row.path),
                )?))
            }
            None => Ok(None),
        }
    }
}

/// A reason the host gives, trimmed: not blank and at most [`MAXIMUM_REASON_CHARS`] characters.
fn valid_reason(reason: &str) -> Result<&str, WorkbenchError> {
    let reason = reason.trim();
    if reason.is_empty() {
        return Err(WorkbenchError::InvalidInput(
            "A skipped look-again says why.".into(),
        ));
    }
    if reason.chars().count() > MAXIMUM_REASON_CHARS {
        return Err(WorkbenchError::Limit(format!(
            "Why Peer Spec could not look is at most {MAXIMUM_REASON_CHARS} characters."
        )));
    }
    Ok(reason)
}

/// What a failed capture of a check records: the host's reason trimmed and cut to
/// [`MAXIMUM_REASON_CHARS`] characters, or [`CAPTURE_FAILED`] for a blank one. A failure's wording
/// never refuses the answer, so a check whose captures failed is answered at once instead of
/// staying pending until its timeout.
fn failure_reason(reason: &str) -> String {
    let reason = reason.trim();
    if reason.is_empty() {
        return CAPTURE_FAILED.to_owned();
    }
    let cut: String = reason.chars().take(MAXIMUM_REASON_CHARS).collect();
    cut.trim_end().to_owned()
}

/// Checks the host's `pictures` against the screens of `check`: exactly one per screen, each a
/// valid image or a failure ([`failure_reason`]), ordered as the screens. All failed is a skip
/// with the first reason.
fn prepare_answer(
    check: &LookAgainCheck,
    pictures: Vec<CapturedPicture>,
) -> Result<Answer, WorkbenchError> {
    if pictures.len() != check.screens.len() {
        return Err(WorkbenchError::InvalidInput(format!(
            "A look-again answer has one picture for each of its {} screens.",
            check.screens.len()
        )));
    }
    let mut ordered: Vec<Option<CapturedPicture>> = vec![None; check.screens.len()];
    for picture in pictures {
        let requested = SpecPath::parse(&picture.screen_path)?;
        let index = check
            .screens
            .iter()
            .position(|screen| {
                screen.variant == picture.variant
                    && SpecPath::parse(&screen.screen_path).is_ok_and(|path| path == requested)
            })
            .ok_or_else(|| {
                WorkbenchError::InvalidInput(
                    "A look-again picture is of a screen the check does not render.".into(),
                )
            })?;
        if ordered[index].replace(picture).is_some() {
            return Err(WorkbenchError::InvalidInput(
                "A look-again screen has more than one picture.".into(),
            ));
        }
    }
    let mut prepared = Vec::with_capacity(ordered.len());
    let mut first_failure = None;
    let mut captured = false;
    for (index, (picture, screen)) in ordered.into_iter().zip(&check.screens).enumerate() {
        let picture = picture.ok_or_else(|| {
            WorkbenchError::InvalidInput("A look-again screen has no picture.".into())
        })?;
        let result = match picture.result {
            CaptureResult::Captured(bytes) => {
                captured = true;
                CaptureResult::Captured(bytes)
            }
            CaptureResult::Failed(reason) => {
                let reason = failure_reason(&reason);
                first_failure.get_or_insert_with(|| reason.clone());
                CaptureResult::Failed(reason)
            }
        };
        prepared.push(PreparedPicture::check(
            index + 1,
            screen.screen_path.clone(),
            screen.variant,
            result,
        )?);
    }
    Ok(match (captured, first_failure) {
        (false, Some(reason)) => Answer::Skip(reason),
        _ => Answer::Pictures(prepared),
    })
}

/// The deadlines of the pending checks and the one timer thread that skips a check whose
/// deadline passed ([`LOOK_AGAIN_TIMEOUT`] after its notice).
///
/// Ownership: part of the agent runtime. The timer starts with the first check and holds a
/// [`WorkbenchHandle`] (never the runtime itself); [`Self::close`] stops and joins it when the
/// workbench closes or is dropped, after which no check expires (a check still pending is skipped
/// at the next start). Deadlines are memory only: a check is pending in the store, and the
/// timer's skip re-checks that under the writer.
#[derive(Default)]
pub(crate) struct LookAgainDeadlines {
    shared: Arc<DeadlineShared>,
    timer: Mutex<Option<JoinHandle<()>>>,
}

#[derive(Default)]
struct DeadlineShared {
    state: Mutex<DeadlineState>,
    changed: Condvar,
}

#[derive(Default)]
struct DeadlineState {
    /// When each pending check (by its run) expires.
    due: HashMap<String, Instant>,
    closed: bool,
    /// A shorter timeout for tests of the expiry.
    #[cfg(test)]
    timeout: Option<Duration>,
}

impl LookAgainDeadlines {
    /// Starts the deadline of the check of `run_id`, and the timer when it is not running. Does
    /// nothing once closed.
    fn watch(&self, run_id: &str, workbench: WorkbenchHandle) {
        {
            let mut state = recover_lock(&self.shared.state);
            if state.closed {
                return;
            }
            #[cfg(test)]
            let timeout = state.timeout.unwrap_or(LOOK_AGAIN_TIMEOUT);
            #[cfg(not(test))]
            let timeout = LOOK_AGAIN_TIMEOUT;
            state
                .due
                .insert(run_id.to_owned(), Instant::now() + timeout);
        }
        self.shared.changed.notify_all();
        let mut timer = recover_lock(&self.timer);
        if timer.is_some() {
            return;
        }
        let shared = Arc::clone(&self.shared);
        match std::thread::Builder::new()
            .name("peer-look-again".into())
            .spawn(move || expire(&shared, &workbench))
        {
            Ok(handle) => *timer = Some(handle),
            // Without a timer an unanswered check stays pending until it is answered, stopped or
            // skipped at the next start.
            Err(error) => crate::diagnostics_log::warning(
                "design.look_again",
                format_args!("the look-again timer did not start: {error}"),
            ),
        }
    }

    /// Drops the deadline of a check that ended.
    fn forget(&self, run_id: &str) {
        recover_lock(&self.shared.state).due.remove(run_id);
        self.shared.changed.notify_all();
    }

    /// Stops the timer and joins it, unless called on the timer thread itself (its skip can drop
    /// the last handle on the runtime). Idempotent.
    pub(crate) fn close(&self) {
        recover_lock(&self.shared.state).closed = true;
        self.shared.changed.notify_all();
        let Some(timer) = recover_lock(&self.timer).take() else {
            return;
        };
        if timer.thread().id() != std::thread::current().id() && timer.join().is_err() {
            crate::diagnostics_log::warning(
                "design.look_again",
                "the look-again timer stopped unexpectedly.",
            );
        }
    }

    /// Makes checks expire `timeout` after their notice (tests of the expiry).
    #[cfg(test)]
    pub(crate) fn set_timeout(&self, timeout: Duration) {
        recover_lock(&self.shared.state).timeout = Some(timeout);
    }
}

/// The timer: skips each check whose deadline passed, until closed or the workbench is gone.
fn expire(shared: &DeadlineShared, workbench: &WorkbenchHandle) {
    let mut state = recover_lock(&shared.state);
    loop {
        if state.closed {
            return;
        }
        let now = Instant::now();
        let expired: Vec<String> = state
            .due
            .iter()
            .filter(|(_, due)| **due <= now)
            .map(|(run_id, _)| run_id.clone())
            .collect();
        if !expired.is_empty() {
            for run_id in &expired {
                state.due.remove(run_id);
            }
            drop(state);
            let Some(workbench) = workbench.workbench() else {
                return;
            };
            for run_id in expired {
                workbench.expire_look_again(&run_id);
            }
            drop(workbench);
            state = recover_lock(&shared.state);
            continue;
        }
        state = match state.due.values().min().copied() {
            Some(due) => {
                shared
                    .changed
                    .wait_timeout(state, due.saturating_duration_since(now))
                    .unwrap_or_else(PoisonError::into_inner)
                    .0
            }
            None => shared
                .changed
                .wait(state)
                .unwrap_or_else(PoisonError::into_inner),
        };
    }
}

#[cfg(test)]
#[path = "look_again_tests.rs"]
mod tests;
