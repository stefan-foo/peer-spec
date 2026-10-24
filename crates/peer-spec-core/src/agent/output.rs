//! A completed turn's final message is decoded once, then committed atomically with its answer
//! and the immutable proposal the core derives from the turn's folders (SPEC-016 DD-03): a
//! specification discussion's private copy, or a project discussion's `new-specification`
//! folder (SPEC-026 D2). Ordinary and project turns reply in plain Markdown ([`Reply`], D1);
//! only reconciliation keeps its schema-constrained JSON. Streamed previews grant no publication
//! or proposal authority. Human messages never enter this parser.
pub(crate) mod preview;
mod reply;
use super::workspace::{DerivedProposal, PlannedPublication, WorkspaceNote};
use super::{AgentRun, AgentRunStatus, continuity, persistence, unavailable};
use crate::{CoreState, WorkbenchError, files, wire::required_option};
pub(crate) use reply::{Reply, ReplyError};
use rusqlite::{OptionalExtension, params};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

pub(super) const ANSWER_LIMIT: usize = 256 * 1024;
pub(super) const FINAL_LIMIT: usize = 6 * 1024 * 1024;

/// The rationale of a change derived from a turn whose reply had no text (REQ-149.3).
const EMPTY_REPLY_RATIONALE: &str = "The agent changed files but its reply had no text.";

/// A completed turn's decoded final message: the Markdown reply of an ordinary or project turn,
/// a reply with no text, or a reconciliation turn's structured result.
#[derive(Debug)]
pub(crate) enum FinalOutput {
    Reply(Reply),
    /// An ordinary or project turn's reply had no text once its trailer was removed
    /// ([`ReplyError::Empty`]). Its commit still derives the change the turn's folders hold as a
    /// reviewable proposal with [`EMPTY_REPLY_RATIONALE`], posts no answer and fails the run with
    /// the empty-reply error (REQ-149.3): the changes are kept and the next turn starts from them.
    EmptyReply,
    Reconciliation(ReconciliationOutput),
}

impl FinalOutput {
    /// Decodes `text`: a reconciliation turn's JSON (`reconciliation`), else the Markdown reply.
    pub(crate) fn parse(text: &str, reconciliation: bool) -> Result<Self, WorkbenchError> {
        if text.len() > FINAL_LIMIT {
            return Err(unavailable(
                "The final result exceeded its 6 MiB encoded limit.",
            ));
        }
        if reconciliation {
            return ReconciliationOutput::parse(text).map(Self::Reconciliation);
        }
        let reply = match Reply::parse(text) {
            Ok(reply) => reply,
            Err(ReplyError::Empty) => return Ok(Self::EmptyReply),
        };
        if reply.answer.len() > ANSWER_LIMIT {
            return Err(unavailable(
                "The final answer must contain text within 256 KiB.",
            ));
        }
        Ok(Self::Reply(reply))
    }

    /// Commits the result: a project discussion's Request edit turn publishes the creation its
    /// `new-specification` folder holds; every other turn the change its copy holds, if any.
    pub(crate) fn commit(&self, core: &CoreState, run: &AgentRun) -> Result<(), WorkbenchError> {
        match self {
            Self::Reply(_) | Self::EmptyReply
                if run.project_id.is_some()
                    && output_context(core, run)?.action.intent
                        == super::AgentActionIntent::RequestEdit =>
            {
                commit_creation(core, run, self)
            }
            _ => commit(core, run, self),
        }
    }

    fn answer(&self) -> &str {
        match self {
            Self::Reply(reply) => &reply.answer,
            Self::EmptyReply => "",
            Self::Reconciliation(output) => &output.answer,
        }
    }

    /// The run error of a reply with no text; `None` for every other result.
    fn failure(&self) -> Option<String> {
        matches!(self, Self::EmptyReply)
            .then(|| WorkbenchError::from(ReplyError::Empty).to_string())
    }

    /// The suggested replies posted with the answer.
    fn suggested_replies(&self) -> &[String] {
        self.reply()
            .map_or(&[][..], |reply| &reply.suggested_replies[..])
    }

    /// The published proposal's rationale (D1); a reconciliation result's own when it gave one.
    fn rationale(&self) -> String {
        match self {
            Self::Reply(reply) => reply.rationale(),
            Self::EmptyReply => EMPTY_REPLY_RATIONALE.into(),
            Self::Reconciliation(output) => match &output.proposal {
                Some(proposal) => proposal.rationale.clone(),
                None => Reply::parse(&output.answer)
                    .map(|reply| reply.rationale())
                    .unwrap_or_default(),
            },
        }
    }

    fn reply(&self) -> Option<&Reply> {
        match self {
            Self::Reply(reply) => Some(reply),
            Self::EmptyReply | Self::Reconciliation(_) => None,
        }
    }

    fn receipt_digest(&self) -> String {
        match self {
            Self::Reply(reply) => reply_digest(reply),
            Self::EmptyReply => crate::digest::DigestEncoder::new("agent-empty-reply").finish(),
            Self::Reconciliation(output) => output.receipt_digest(),
        }
    }
}

/// `digest-v2` of a decoded reply in the `agent-reply` domain, stored as the run's result
/// receipt: the answer, the title and the suggested replies.
fn reply_digest(reply: &Reply) -> String {
    let mut encoder = crate::digest::DigestEncoder::new("agent-reply");
    encoder
        .text(&reply.answer)
        .optional_text(reply.title.as_deref())
        .list(&reply.suggested_replies, |encoder, text| {
            encoder.text(text);
        });
    encoder.finish()
}

/// Adopts the reply's title for the discussion while its title is provisional (D16), in the
/// result's transaction; only the discussion's own agent context names it. Whether it changed.
fn adopt_title(
    connection: &rusqlite::Connection,
    run: &AgentRun,
    reply: Option<&Reply>,
) -> Result<bool, WorkbenchError> {
    let Some(title) = reply.and_then(|reply| reply.title.as_deref()) else {
        return Ok(false);
    };
    if !continuity::owns_discussion(connection, run)? {
        return Ok(false);
    }
    Ok(
        crate::conversations::adopt_provider_title(connection, &run.conversation_id, title)?
            .is_some(),
    )
}

/// Creation publication is atomic with the answer and receipt. The creation is read from the
/// context's `new-specification` folder (D2) without the writer: one `<root>/<folder>`, ignored
/// files named in the run's details, nothing published when it equals the Pending creation.
/// Exact replays reconcile before preparation errors are observed; this path never invokes
/// canonical creation or auto-approval.
/// A reply with no text still publishes the creation the folder holds, posts no answer and fails
/// the run (REQ-149.3).
fn commit_creation(
    core: &CoreState,
    run: &AgentRun,
    output: &FinalOutput,
) -> Result<(), WorkbenchError> {
    let digest = output.receipt_digest();
    if settled(&*core.reads()?, &run.run_id, &digest)? {
        return Ok(());
    }
    let found = crate::review::creation::capture(core, run).and_then(|(capture, _)| {
        let project = capture.project.ok_or_else(|| {
            WorkbenchError::InvalidInput(
                "Creation check 1 (run): a project capture is required.".into(),
            )
        })?;
        let found = super::new_specification::read(
            &super::new_specification::path(core.directory(), &run.context_id)?,
            &project.roots,
            project.pending_creation.as_ref(),
            &crate::Cancellation::new(),
        )?;
        let pending_id = project
            .pending_creation
            .as_ref()
            .map(|pending| pending.summary.proposal_id.clone());
        let prepared = found
            .creation
            .as_ref()
            .map(|creation| {
                crate::review::creation::prepare_publication(
                    core,
                    run,
                    pending_id,
                    &output.rationale(),
                    &creation.title(),
                    &creation.root,
                    &creation.folder,
                    creation.files.clone(),
                )
            })
            .transpose()?;
        Ok((prepared, found.excluded))
    });
    let state = core.writer()?;
    let tx = state.store.connection.unchecked_transaction()?;
    if settled(&tx, &run.run_id, &digest)? {
        return Ok(());
    }
    let saved = persistence::load(&tx, &run.run_id)?
        .ok_or_else(|| unavailable("The creation result has no admitted provider run."))?;
    if !saved.status.is_active()
        || saved.status == AgentRunStatus::WaitingForAnswers
        || saved.question_request.is_some()
        || saved.conversation_id != run.conversation_id
        || saved.specification_id != run.specification_id
        || saved.project_id != run.project_id
        || saved.capture != run.capture
    {
        return Err(WorkbenchError::Conflict(
            "The creation result differs from its admitted live origin.".into(),
        ));
    }
    let identity = super::capture::identity(&state, &saved)?;
    if saved.project_id.is_none()
        || identity.action.intent != super::AgentActionIntent::RequestEdit
        || identity.automatically_apply_edits
    {
        return Err(WorkbenchError::Conflict("Only a project RequestEdit capture without automatic approval can publish creation evidence.".into()));
    }
    crate::conversations::deletion::require_live(&tx, &run.conversation_id)?;
    let (prepared, excluded) = found?;
    let mut completed = saved;
    completed.status = AgentRunStatus::Completed;
    completed.provisional_text = output.answer().to_owned();
    completed.error = None;
    completed.excluded_files = excluded;
    completed.trailer_issue = output.reply().and_then(|reply| reply.trailer_issue.clone());
    persistence::save(&tx, &completed)?;
    let id = prepared
        .map(|prepared| crate::review::creation::publish_prepared(&tx, prepared))
        .transpose()?;
    if let Some(reply) = output.reply() {
        crate::conversations::append_agent_message(
            &tx,
            &run.conversation_id,
            &run.run_id,
            &reply.answer,
            &run.requested_model.author(),
            &identity.action.trigger_message_id,
            &reply.suggested_replies,
        )?;
    }
    let retitled = adopt_title(&tx, run, output.reply())?;
    // The turn completed, so its creation was published; without a reply it then fails.
    if let Some(failure) = output.failure() {
        completed.status = AgentRunStatus::Failed;
        completed.error = Some(failure);
        persistence::save(&tx, &completed)?;
    }
    tx.execute(
        "INSERT INTO agent_result_receipts(run_id,digest,creation_proposal_id) VALUES(?1,?2,?3)",
        params![run.run_id, digest, id],
    )?;
    tx.commit()?;
    if let Some(id) = id {
        crate::review::creation::publish(
            &state,
            &crate::review::creation::load(&state.store.connection, &id)?,
        )?;
    }
    if retitled {
        crate::conversations::publish_changed(&state, &run.conversation_id)?;
    }
    persistence::publish_run(&state, &run.run_id)
}

/// A reconciliation turn's schema-constrained result: an answer, an explicitly nullable
/// suggestion and the compatibility decision. It carries no edits and no predecessor (SPEC-016
/// REQ-101.6): the core derives the changes from the turn's workspace and decides the
/// predecessor itself, so a result naming either is off-contract.
#[derive(Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct ReconciliationOutput {
    answer: String,
    #[serde(deserialize_with = "required_option")]
    proposal: Option<Suggestion>,
    reconciliation_decision: ReconciliationDecision,
}
/// Model assessment does not prove semantics; uncertain decisions never authorize automatic source application.
#[derive(Debug, Serialize, Deserialize, PartialEq, Eq)]
enum ReconciliationDecision {
    Compatible,
    NeedsClarification,
    InsufficientEvidence,
}
/// The agent's one-sentence account of the changes it made in its workspace; it grants nothing.
#[derive(Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Suggestion {
    rationale: String,
}

/// The output schema of a reconciliation turn, the only turn that sends one (D1). Installed
/// TurnStartParams.outputSchema accepts a JSON Schema constraining the final message; the wire
/// schema keeps to strict objects, arrays, strings and nullable unions; size checks are local.
pub(super) fn reconciliation_schema() -> Value {
    json!({"type":"object","additionalProperties":false,
        "required":["answer","proposal","reconciliation_decision"],"properties":{
        "answer":{"type":"string"},
        "proposal":{"anyOf":[{"type":"null"},{"type":"object","additionalProperties":false,
            "required":["rationale"],"properties":{"rationale":{"type":"string"}}}]},
        "reconciliation_decision":{"type":"string",
            "enum":["Compatible","NeedsClarification","InsufficientEvidence"]}
    }})
}

impl ReconciliationOutput {
    /// `digest-v2` of the decoded result in the `agent-result-v2` domain (SPEC-016 A2), stored as
    /// the run's result receipt: the answer, the optional rationale and the decision.
    fn receipt_digest(&self) -> String {
        let rationale = self
            .proposal
            .as_ref()
            .map(|proposal| proposal.rationale.as_str());
        let mut encoder = crate::digest::DigestEncoder::new("agent-result-v2");
        encoder
            .text(&self.answer)
            .optional_text(rationale)
            .optional_text(Some(match self.reconciliation_decision {
                ReconciliationDecision::Compatible => "Compatible",
                ReconciliationDecision::NeedsClarification => "NeedsClarification",
                ReconciliationDecision::InsufficientEvidence => "InsufficientEvidence",
            }));
        encoder.finish()
    }

    fn parse(text: &str) -> Result<Self, WorkbenchError> {
        let output: Self = serde_json::from_str(text).map_err(|_| unavailable("The completed reconciliation message did not match its required contract. No answer or proposal was committed."))?;
        if output.answer.trim().is_empty() || output.answer.len() > ANSWER_LIMIT {
            return Err(unavailable(
                "The final answer must contain text within 256 KiB.",
            ));
        }
        if let Some(proposal) = &output.proposal
            && (proposal.rationale.trim().is_empty()
                || proposal.rationale.len() > crate::review::RATIONALE_LIMIT)
        {
            return Err(unavailable(
                "The final proposal needs a rationale within 64 KiB.",
            ));
        }
        Ok(output)
    }
}

/// The application-generated output identity and the action frozen in the run's capture.
#[derive(Deserialize)]
struct OutputContext {
    proposal_id: String,
    action: super::AgentAction,
}

/// The verified output context of `run`'s capture.
fn output_context(core: &CoreState, run: &AgentRun) -> Result<OutputContext, WorkbenchError> {
    let (manifest, digest) = core.reads()?.query_row(
        "SELECT manifest,digest FROM agent_captures WHERE run_id=?1",
        [&run.run_id],
        |row| Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?)),
    )?;
    if files::digest(manifest.as_bytes()) != digest || digest != run.capture.digest()? {
        return Err(unavailable(
            "The result's captured context failed verification.",
        ));
    }
    Ok(serde_json::from_str(&manifest)?)
}

/// A Request edit turn's change, derived from its workspace before the commit transaction.
struct TurnDerivation {
    /// The output identity the published proposal takes.
    proposal_id: String,
    derivation: super::workspace::Derivation,
}

/// Derives a completed turn's change from its workspace without the writer (DD-03 steps 1–4):
/// verifies the captured context, then compares the workspace the turn holds with its base and
/// installs the after objects. Ask and handoff turns derive nothing (D16). A Request edit turn
/// whose workspace is not held by it (`RecoveryRequired`) has no edits that can be attributed to
/// it: admission reserves the workspace and only the run's terminal save releases it.
fn derive_turn(core: &CoreState, run: &AgentRun) -> Result<Option<TurnDerivation>, WorkbenchError> {
    let context = output_context(core, run)?;
    let record = super::workspace::load(&*core.reads()?, &run.context_id)?;
    if context.action.intent != super::AgentActionIntent::RequestEdit {
        return Ok(None);
    }
    let record = record
        .filter(|record| record.running_run_id.as_deref() == Some(run.run_id.as_str()))
        .ok_or_else(|| {
            WorkbenchError::RecoveryRequired(
                "This Request edit turn holds no agent workspace, so its edits cannot be collected. Ask the agent again.".into(),
            )
        })?;
    let derivation = super::workspace::derive(
        core.directory(),
        &record,
        &run.run_id,
        core.objects(),
        &crate::Cancellation::new(),
    )?;
    Ok(Some(TurnDerivation {
        proposal_id: context.proposal_id,
        derivation,
    }))
}

/// How a result commit ends before anything new is committed: `Ok(true)` for an exact replay of
/// the run's retained result; a conflict for a different retained result or a stopped run;
/// `Ok(false)` when the result is still to be committed.
fn settled(
    connection: &rusqlite::Connection,
    run_id: &str,
    digest: &str,
) -> Result<bool, WorkbenchError> {
    let prior: Option<String> = connection
        .query_row(
            "SELECT digest FROM agent_result_receipts WHERE run_id=?1",
            [run_id],
            |r| r.get(0),
        )
        .optional()?;
    if let Some(prior) = prior {
        if prior != digest {
            return Err(WorkbenchError::Conflict(
                "This run already retains a different completed result.".into(),
            ));
        }
        return Ok(true);
    }
    if persistence::cancellation_requested(connection, run_id)? {
        return Err(WorkbenchError::Conflict(
            "The run was stopped before its terminal result committed.".into(),
        ));
    }
    Ok(false)
}

/// Commits a completed result. An exact replay or a stopped run ends before the workspace is
/// walked; otherwise the turn's change is derived from its workspace without the writer, and a
/// derivation error surfaces only where publication needs it. Answer, run, derived proposal and
/// the workspace's settled state then share one short transaction, which checks the replay and
/// stop again and in which the core decides what to publish and its predecessor (DD-03).
/// Captured automatic approval then uses the checked source journal without the writer; exact
/// replays never reapply source.
pub(super) fn commit(
    core: &CoreState,
    run: &AgentRun,
    output: &FinalOutput,
) -> Result<(), WorkbenchError> {
    let digest = output.receipt_digest();
    if settled(&*core.reads()?, &run.run_id, &digest)? {
        return Ok(());
    }
    let derived = derive_turn(core, run);
    let (mut completed, identity, proposal_id) = {
        let state = core.writer()?;
        let transaction = rusqlite::Transaction::new_unchecked(
            &state.store.connection,
            rusqlite::TransactionBehavior::Immediate,
        )?;
        if settled(&transaction, &run.run_id, &digest)? {
            return Ok(());
        }
        let saved = persistence::load(&transaction, &run.run_id)?
            .ok_or_else(|| unavailable("The result has no admitted provider run."))?;
        if !saved.status.is_active()
            || saved.status == AgentRunStatus::WaitingForAnswers
            || saved.question_request.is_some()
        {
            return Err(WorkbenchError::Conflict(
                "Only the admitted live run can commit a new terminal result.".into(),
            ));
        }
        if saved.conversation_id != run.conversation_id
            || saved.specification_id != run.specification_id
            || saved.project_id != run.project_id
            || saved.capture != run.capture
        {
            return Err(WorkbenchError::Conflict(
                "The completed result differs from its admitted origin.".into(),
            ));
        }
        let derived = derived?;
        let derived_entries = derived
            .as_ref()
            .and_then(|turn| match &turn.derivation.proposal {
                DerivedProposal::Entries(entries) => Some(entries.as_slice()),
                DerivedProposal::TooLarge { .. } => None,
            });
        let mut identity = super::capture::identity(&state, &saved)?;
        if let Some(evidence) = &identity.reconciliation {
            let FinalOutput::Reconciliation(reconciliation) = output else {
                return Err(unavailable(
                    "Reconciliation requires an explicit compatibility decision.",
                ));
            };
            let decision = &reconciliation.reconciliation_decision;
            if derived_entries.is_some_and(|entries| {
                entries
                    .iter()
                    .any(|entry| !evidence.eligible_paths.contains(&entry.relative_path))
            }) {
                return Err(WorkbenchError::Conflict(
                    "Reconciliation cannot expand the original affected-file scope.".into(),
                ));
            }
            if *decision != ReconciliationDecision::Compatible {
                identity.automatically_apply_edits = false;
            }
            transaction.execute(
                "UPDATE agent_reconciliation_requests SET outcome=?2 WHERE run_id=?1",
                params![run.run_id, serde_json::to_string(decision)?],
            )?;
        }
        if matches!(
            output,
            FinalOutput::Reconciliation(ReconciliationOutput {
                proposal: Some(_),
                ..
            })
        ) && identity.action.intent != super::AgentActionIntent::RequestEdit
        {
            return Err(WorkbenchError::Conflict(
                "Only a Request edit action can publish proposed source changes.".into(),
            ));
        }
        let mut completed = run.clone();
        completed.status = AgentRunStatus::Completed;
        completed.provisional_text = output.answer().to_owned();
        completed.error = None;
        completed.question_request = None;
        completed.trailer_issue = output.reply().and_then(|reply| reply.trailer_issue.clone());
        if output.failure().is_some() {
            // The change of a reply with no text waits for review; it is never applied at once.
            identity.automatically_apply_edits = false;
        }
        // Keep cancellation and provider capacity through automatic source admission.
        if identity.automatically_apply_edits {
            completed.status = AgentRunStatus::Applying;
        }
        let plan = match derived {
            Some(TurnDerivation {
                proposal_id,
                derivation,
            }) => {
                if let DerivedProposal::TooLarge {
                    entry_count,
                    after_text_bytes,
                } = derivation.proposal
                {
                    completed.error = Some(format!(
                        "No suggestion was published: the {entry_count} changed files with {after_text_bytes} bytes of text exceed the limit of 2,000 files and 4 MiB."
                    ));
                }
                completed.excluded_files = derivation.excluded;
                super::workspace::plan(
                    &transaction,
                    run,
                    derivation.proposal,
                    identity.selected_refinement_proposal_id.as_deref(),
                )?
                .map(|plan| (proposal_id, plan))
            }
            None => None,
        };
        if let Some((_, plan)) = &plan
            && let PlannedPublication::Publish {
                may_contain_rejected: Some(rejected),
                ..
            } = &plan.publication
        {
            completed
                .workspace_notes
                .push(WorkspaceNote::MayContainRejected {
                    proposal_id: rejected.clone(),
                });
        }
        persistence::save(&transaction, &completed)?;
        let mut proposal_id = None;
        if let Some((output_id, plan)) = plan {
            if let PlannedPublication::Publish {
                entries,
                inventory,
                root_identity,
                predecessor_id,
                ..
            } = &plan.publication
            {
                proposal_id = Some(crate::review::publish_derived(
                    &transaction,
                    crate::review::DerivedPublication {
                        run_id: run.run_id.clone(),
                        proposal_id: output_id,
                        predecessor_id: predecessor_id.clone(),
                        rationale: output.rationale(),
                        root_identity: root_identity.clone(),
                        inventory: inventory.clone(),
                        entries: entries.clone(),
                    },
                )?);
                // A revision job's proposal replaces the one its revised job waits on.
                super::scheduling::settle_superseded(&transaction, &run.run_id)?;
            }
            super::workspace::record_derivation(&transaction, &plan, proposal_id.as_deref())?;
        }
        if output.failure().is_none() {
            crate::conversations::append_agent_message(
                &transaction,
                &run.conversation_id,
                &run.run_id,
                output.answer(),
                &run.requested_model.author(),
                &identity.action.trigger_message_id,
                output.suggested_replies(),
            )?;
        }
        let retitled = adopt_title(&transaction, run, output.reply())?;
        // The turn completed, so its change was published; without a reply it then fails.
        if let Some(failure) = output.failure() {
            completed.status = AgentRunStatus::Failed;
            completed.error = Some(failure);
            persistence::save(&transaction, &completed)?;
        }
        transaction.execute(
            "INSERT INTO agent_result_receipts(run_id,digest,proposal_id) VALUES(?1,?2,?3)",
            params![run.run_id, digest, &proposal_id],
        )?;
        transaction.commit()?;
        if retitled {
            crate::conversations::publish_changed(&state, &run.conversation_id)?;
        }
        persistence::publish_run(&state, &run.run_id)?;
        (completed, identity, proposal_id)
    };
    if identity.automatically_apply_edits {
        completed.status = AgentRunStatus::Completed;
        let mut receipt = None;
        if let Some(proposal_id) = proposal_id {
            match crate::review::auto_accept_agent_proposal(
                core,
                &proposal_id,
                &run.run_id,
                identity.conflict_policy,
            ) {
                Ok(crate::review::AutoAcceptOutcome::Decided(
                    crate::review::AutomaticApplication::Applied,
                )) => receipt = Some((proposal_id, false)),
                Ok(crate::review::AutoAcceptOutcome::Decided(
                    crate::review::AutomaticApplication::AlreadySatisfied,
                )) => receipt = Some((proposal_id, true)),
                // A large or deleting change: the run completed and
                // its proposal stays pending, with no integration receipt.
                Ok(crate::review::AutoAcceptOutcome::Held(_)) => {}
                // An expected user edit: the run completed and its proposal waits for review
                // (Conflicted) with its diagnostic; no integration receipt is written.
                Ok(crate::review::AutoAcceptOutcome::Decided(
                    crate::review::AutomaticApplication::LeftForReview(_),
                )) => {}
                // The answer stands, so the run completed; the fault stays visible on it.
                Ok(crate::review::AutoAcceptOutcome::Decided(
                    crate::review::AutomaticApplication::StoppedOnError(error),
                )) => {
                    completed.error = Some(format!(
                        "Agent edits could not be applied automatically: {error} The suggestion is waiting for review."
                    ));
                }
                Err(error) => {
                    completed.status = AgentRunStatus::Failed;
                    completed.error = Some(format!(
                        "Agent edits could not be applied automatically: {error}. The answer and change evidence are retained."
                    ));
                }
            }
        }
        let state = core.writer()?;
        if let Some((proposal_id, satisfied)) = receipt {
            state.store.connection.execute("INSERT INTO agent_integration_receipts(run_id,proposal_id,satisfied) VALUES(?1,?2,?3)", params![run.run_id,proposal_id,satisfied])?;
        }
        persistence::save_published(&state, &completed)?;
    }

    Ok(())
}

/// The rationale of the change a stopped turn left in its workspace.
const STOPPED_RATIONALE: &str =
    "The agent was stopped before it finished; these are the changes it had made.";

/// Saves `run`, a turn the person stopped (`Stopped`), and keeps what its workspace holds as a
/// reviewable suggestion, like a completed turn's change: the copy is compared with its base
/// (without the writer, after the provider's turn returned), and the stopped snapshot, the derived
/// proposal and the workspace's settled state share one transaction. The suggestion waits for
/// review even when automatic approval is on, and no answer is posted.
///
/// Returns `false`, saving nothing, when there is nothing to keep: a project discussion's turn,
/// a turn that never published its capture, an Ask or reconciliation turn, or a workspace this
/// turn does not hold. The caller then saves the stopped run itself.
///
/// Errors: derivation (`Limit`, `NotFound`, `Io`), storage, and `Conflict` when the saved run is
/// no longer the live turn.
pub(super) fn commit_stopped(core: &CoreState, run: &AgentRun) -> Result<bool, WorkbenchError> {
    debug_assert_eq!(run.status, AgentRunStatus::Stopped);
    if run.project_id.is_some() || run.capture == super::AgentCaptureState::Pending {
        return Ok(false);
    }
    let held = super::workspace::load(&*core.reads()?, &run.context_id)?
        .is_some_and(|record| record.running_run_id.as_deref() == Some(run.run_id.as_str()));
    if !held {
        return Ok(false);
    }
    let Some(TurnDerivation {
        proposal_id: output_id,
        derivation,
    }) = derive_turn(core, run)?
    else {
        return Ok(false);
    };
    let state = core.writer()?;
    let transaction = rusqlite::Transaction::new_unchecked(
        &state.store.connection,
        rusqlite::TransactionBehavior::Immediate,
    )?;
    let saved = persistence::load(&transaction, &run.run_id)?
        .ok_or_else(|| unavailable("The stopped turn has no admitted provider run."))?;
    if !saved.status.is_active() || saved.capture != run.capture {
        return Err(WorkbenchError::Conflict(
            "Only the admitted live run can keep the edits of its stopped turn.".into(),
        ));
    }
    let identity = super::capture::identity(&state, &saved)?;
    if identity.reconciliation.is_some() {
        return Ok(false);
    }
    let mut stopped = run.clone();
    stopped.excluded_files = derivation.excluded;
    let Some(plan) = super::workspace::plan(
        &transaction,
        run,
        derivation.proposal,
        identity.selected_refinement_proposal_id.as_deref(),
    )?
    else {
        return Ok(false);
    };
    if let PlannedPublication::Publish {
        may_contain_rejected: Some(rejected),
        ..
    } = &plan.publication
    {
        stopped
            .workspace_notes
            .push(WorkspaceNote::MayContainRejected {
                proposal_id: rejected.clone(),
            });
    }
    // The terminal save releases the workspace and the reservation; the plan above read the
    // record while this turn still held it, and publication requires the settled status.
    persistence::save(&transaction, &stopped)?;
    let mut proposal_id = None;
    if let PlannedPublication::Publish {
        entries,
        inventory,
        root_identity,
        predecessor_id,
        ..
    } = &plan.publication
    {
        proposal_id = Some(crate::review::publish_derived(
            &transaction,
            crate::review::DerivedPublication {
                run_id: run.run_id.clone(),
                proposal_id: output_id,
                predecessor_id: predecessor_id.clone(),
                rationale: STOPPED_RATIONALE.into(),
                root_identity: root_identity.clone(),
                inventory: inventory.clone(),
                entries: entries.clone(),
            },
        )?);
        // As for a completed revision: its suggestion replaces the one its revised job waits on.
        super::scheduling::settle_superseded(&transaction, &run.run_id)?;
    }
    super::workspace::record_derivation(&transaction, &plan, proposal_id.as_deref())?;
    // The run's result receipt names its suggestion, as a completed turn's does; its digest says
    // it is a stop, so a late completed result for the run is refused as a different one.
    if let Some(proposal_id) = &proposal_id {
        transaction.execute(
            "INSERT INTO agent_result_receipts(run_id,digest,proposal_id) VALUES(?1,?2,?3)",
            params![
                run.run_id,
                crate::digest::DigestEncoder::new("agent-stopped").finish(),
                proposal_id
            ],
        )?;
    }
    transaction.commit()?;
    persistence::publish_run(&state, &run.run_id)?;
    Ok(true)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::agent::providers::codex::output_items::OutputStream;
    use crate::{Workbench, review::test_support::ProposalFixture};

    fn active(fixture: &ProposalFixture, app: &Workbench) -> AgentRun {
        let mut run = app.agent_run(&fixture.run_id).unwrap();
        run.status = AgentRunStatus::Running;
        persistence::save(&app.writer().unwrap().store.connection, &run).unwrap();
        run
    }
    fn begin_action(
        app: &Workbench,
        conversation_id: &str,
        run_id: &str,
        expected_message_version: i64,
        intent: super::super::AgentActionIntent,
        refinement_proposal_id: Option<&str>,
    ) -> Result<AgentRun, WorkbenchError> {
        let trigger = app
            .list_messages(conversation_id, 0)?
            .into_iter()
            .rev()
            .find(|message| message.actor == "local-human")
            .ok_or_else(|| {
                WorkbenchError::InvalidInput("Test discussion has no human message.".into())
            })?;
        app.begin_agent_action(
            conversation_id,
            run_id,
            expected_message_version,
            &trigger.id,
            intent,
            refinement_proposal_id,
        )
    }
    /// A Request edit result whose changes the run made in its workspace.
    fn proposed() -> FinalOutput {
        FinalOutput::parse("The exact changes are ready for your review.", false).unwrap()
    }

    fn automatic_run(fixture: &ProposalFixture, app: &Workbench, enabled: bool) -> AgentRun {
        run_with_manifest(fixture, app, |manifest| {
            manifest["automatically_apply_edits"] = json!(enabled);
        })
    }

    /// The fixture's run, running, with its frozen capture changed by `change`.
    fn run_with_manifest(
        fixture: &ProposalFixture,
        app: &Workbench,
        change: impl FnOnce(&mut Value),
    ) -> AgentRun {
        let mut run = active(fixture, app);
        let state = app.writer().unwrap();
        let manifest: String = state
            .store
            .connection
            .query_row(
                "SELECT manifest FROM agent_captures WHERE run_id=?1",
                [&run.run_id],
                |row| row.get(0),
            )
            .unwrap();
        let mut manifest: Value = serde_json::from_str(&manifest).unwrap();
        change(&mut manifest);
        let manifest = serde_json::to_string(&manifest).unwrap();
        let digest = files::digest(manifest.as_bytes());
        state
            .store
            .connection
            .execute(
                "UPDATE agent_captures SET manifest=?2,digest=?3 WHERE run_id=?1",
                params![run.run_id, manifest, digest],
            )
            .unwrap();
        run.capture = super::super::AgentCaptureState::Ready { digest };
        persistence::save(&state.store.connection, &run).unwrap();
        run
    }

    #[test]
    fn automatic_edits_apply_all_files_and_replays_never_rewrite_source() {
        let fixture = ProposalFixture::new();
        let app = fixture.app();
        let run = automatic_run(&fixture, &app, true);
        fixture.edit_workspace(&app, &run);
        // Later preference changes cannot revoke or grant this run's captured approval.
        app.save_agent_edit_preferences(crate::preferences::AgentEditPreferences::default())
            .unwrap();
        let output = proposed();
        commit(&app.core, &run, &output).unwrap();
        let summary = app.agent_run_proposal(&run.run_id).unwrap().unwrap();
        assert_eq!(summary.status, crate::review::ProposalStatus::Accepted);
        assert_eq!(
            app.agent_run(&run.run_id).unwrap().status,
            AgentRunStatus::Completed
        );
        for edit in fixture.edits() {
            assert_eq!(
                std::fs::read_to_string(fixture.root.join("spec").join(&edit.relative_path))
                    .unwrap(),
                edit.after_source
            );
        }
        std::fs::write(
            fixture.root.join("spec/README.md"),
            "# Later human change\n",
        )
        .unwrap();
        drop(app);
        let app = fixture.app();
        commit(&app.core, &run, &output).unwrap();
        assert_eq!(
            std::fs::read_to_string(fixture.root.join("spec/README.md")).unwrap(),
            "# Later human change\n"
        );
        assert_eq!(
            app.list_messages(&fixture.conversation_id, 0)
                .unwrap()
                .len(),
            2
        );
        assert_eq!(
            app.list_proposals(&fixture.conversation_id, 0)
                .unwrap()
                .len(),
            1
        );
        let operations: i64 = fixture
            .database()
            .query_row("SELECT count(*) FROM source_operations", [], |row| {
                row.get(0)
            })
            .unwrap();
        assert_eq!(operations, 1);
    }

    #[test]
    fn automatic_edits_leave_changed_targets_pending_review_without_failing_the_run() {
        let fixture = ProposalFixture::new();
        let app = fixture.app();
        let run = automatic_run(&fixture, &app, true);
        fixture.edit_workspace(&app, &run);
        let human_source = "# Human edit\r\nCafé 🚀\r\n";
        std::fs::write(fixture.root.join("spec/README.md"), human_source).unwrap();
        let output = proposed();
        commit(&app.core, &run, &output).unwrap();
        // An expected user edit leaves the proposal for review; the run itself completed.
        let completed = app.agent_run(&run.run_id).unwrap();
        assert_eq!(completed.status, AgentRunStatus::Completed);
        assert!(completed.error.is_none());
        assert_eq!(completed.provisional_text, output.answer());
        assert_eq!(
            app.agent_run_proposal(&run.run_id).unwrap().unwrap().status,
            crate::review::ProposalStatus::Conflicted
        );
        assert_eq!(
            std::fs::read_to_string(fixture.root.join("spec/README.md")).unwrap(),
            human_source
        );
        assert_eq!(
            std::fs::read_to_string(fixture.root.join("spec/rules.yaml")).unwrap(),
            "enabled: false\n"
        );
        // An exact replay returns the retained receipt and never reapplies source.
        commit(&app.core, &run, &output).unwrap();
        assert_eq!(
            app.agent_run(&run.run_id).unwrap().status,
            AgentRunStatus::Completed
        );
        assert_eq!(
            std::fs::read_to_string(fixture.root.join("spec/README.md")).unwrap(),
            human_source
        );
    }

    /// The fixture's edits with `rules.yaml` deleted in the workspace: a change that auto-accept
    /// holds for review (SPEC-020 D9).
    fn delete_in_workspace(fixture: &ProposalFixture, app: &Workbench, run: &AgentRun) {
        let workspace = fixture.edit_workspace(app, run);
        std::fs::remove_file(workspace.join("rules.yaml")).unwrap();
    }

    /// What the change card of `run`'s pending proposal says about being held.
    fn held(app: &Workbench, run: &AgentRun) -> Option<crate::review::HeldReason> {
        let summary = app.agent_run_proposal(&run.run_id).unwrap().unwrap();
        assert_eq!(summary.status, crate::review::ProposalStatus::Pending);
        app.proposal_presentation(&summary.proposal_id)
            .unwrap()
            .held
    }

    #[test]
    fn auto_accept_holds_a_deleting_change_for_review_and_says_why() {
        let fixture = ProposalFixture::new();
        let app = fixture.app();
        let run = automatic_run(&fixture, &app, true);
        delete_in_workspace(&fixture, &app, &run);
        commit(&app.core, &run, &proposed()).unwrap();
        let completed = app.agent_run(&run.run_id).unwrap();
        assert_eq!(completed.status, AgentRunStatus::Completed);
        assert!(completed.error.is_none());
        assert_eq!(
            held(&app, &run),
            Some(crate::review::HeldReason::DeletesFile)
        );
        assert_eq!(
            std::fs::read_to_string(fixture.root.join("spec/rules.yaml")).unwrap(),
            "enabled: false
"
        );
    }

    const ORIGINAL_DESIGN: &str = "# Design\nUse the current behavior.\n";
    const REVISED_DESIGN: &str = "# Design\nUse the agreed behavior.\n";

    fn design_run(
        fixture: &ProposalFixture,
        app: &Workbench,
        enabled: bool,
    ) -> (AgentRun, std::path::PathBuf) {
        std::fs::write(fixture.root.join("spec/design.md"), ORIGINAL_DESIGN).unwrap();
        let run = automatic_run(fixture, app, enabled);
        let workspace = crate::agent::workspace::prepare_held_for_test(&app.core, &run);
        std::fs::write(workspace.join("design.md"), REVISED_DESIGN).unwrap();
        (run, workspace)
    }

    #[test]
    fn auto_accept_applies_modified_and_added_design_documents() {
        let fixture = ProposalFixture::new();
        let app = fixture.app();
        let (run, workspace) = design_run(&fixture, &app, true);
        std::fs::create_dir(workspace.join("design")).unwrap();
        std::fs::write(workspace.join("design/overview.md"), "# Overview\n").unwrap();

        commit(&app.core, &run, &proposed()).unwrap();

        let proposal = app.agent_run_proposal(&run.run_id).unwrap().unwrap();
        assert_eq!(proposal.status, crate::review::ProposalStatus::Accepted);
        assert_eq!(
            app.proposal_presentation(&proposal.proposal_id)
                .unwrap()
                .held,
            None
        );
        assert_eq!(
            std::fs::read_to_string(fixture.root.join("spec/design.md")).unwrap(),
            REVISED_DESIGN
        );
        assert_eq!(
            std::fs::read_to_string(fixture.root.join("spec/design/overview.md")).unwrap(),
            "# Overview\n"
        );
        assert_eq!(
            app.agent_run(&run.run_id).unwrap().status,
            AgentRunStatus::Completed
        );
    }

    #[test]
    fn auto_accept_still_holds_deleted_design_documents() {
        let fixture = ProposalFixture::new();
        let app = fixture.app();
        let (run, workspace) = design_run(&fixture, &app, true);
        std::fs::remove_file(workspace.join("design.md")).unwrap();

        commit(&app.core, &run, &proposed()).unwrap();

        assert_eq!(
            held(&app, &run),
            Some(crate::review::HeldReason::DeletesFile)
        );
        assert_eq!(
            std::fs::read_to_string(fixture.root.join("spec/design.md")).unwrap(),
            ORIGINAL_DESIGN
        );
    }

    #[test]
    fn auto_accept_preserves_concurrent_design_edits_for_review() {
        let fixture = ProposalFixture::new();
        let app = fixture.app();
        let (run, _) = design_run(&fixture, &app, true);
        let human_source = "# Design\nKeep the human's newer decision.\n";
        std::fs::write(fixture.root.join("spec/design.md"), human_source).unwrap();

        commit(&app.core, &run, &proposed()).unwrap();

        assert_eq!(
            app.agent_run_proposal(&run.run_id).unwrap().unwrap().status,
            crate::review::ProposalStatus::Conflicted
        );
        assert_eq!(
            std::fs::read_to_string(fixture.root.join("spec/design.md")).unwrap(),
            human_source
        );
        let completed = app.agent_run(&run.run_id).unwrap();
        assert_eq!(completed.status, AgentRunStatus::Completed);
        assert!(completed.error.is_none());
    }

    #[test]
    fn retained_design_holds_stay_readable_and_pending_after_restart() {
        let fixture = ProposalFixture::new();
        let app = fixture.app();
        let (run, _) = design_run(&fixture, &app, false);
        commit(&app.core, &run, &proposed()).unwrap();
        let proposal = app.agent_run_proposal(&run.run_id).unwrap().unwrap();
        // Reproduce the held record written by an earlier build without rerunning its policy.
        fixture
            .database()
            .execute(
                "INSERT INTO held_proposals(proposal_id,reason) VALUES(?1,'DesignDocument')",
                [&proposal.proposal_id],
            )
            .unwrap();
        app.save_agent_edit_preferences(crate::preferences::AgentEditPreferences {
            automatically_apply: true,
        })
        .unwrap();
        drop(app);

        let app = fixture.app();

        assert_eq!(
            held(&app, &run),
            Some(crate::review::HeldReason::DesignDocument)
        );
        assert_eq!(
            std::fs::read_to_string(fixture.root.join("spec/design.md")).unwrap(),
            ORIGINAL_DESIGN
        );
    }

    /// SPEC-020 D9: "Held" is what auto-accept did, not what the rule would say. A run that did
    /// not choose auto-accept, or whose reconciliation withdrew it, leaves the same change
    /// pending without calling it held.
    #[test]
    fn a_change_auto_accept_did_not_hold_is_never_shown_as_held() {
        let fixture = ProposalFixture::new();
        let app = fixture.app();
        let run = automatic_run(&fixture, &app, false);
        delete_in_workspace(&fixture, &app, &run);
        commit(&app.core, &run, &proposed()).unwrap();
        assert_eq!(held(&app, &run), None, "auto-accept off");

        let fixture = ProposalFixture::new();
        let app = fixture.app();
        let run = run_with_manifest(&fixture, &app, |manifest| {
            manifest["automatically_apply_edits"] = json!(true);
            manifest["reconciliation"] = json!({
                "origin_run_id": "earlier-run",
                "proposal_id": "earlier-proposal",
                "eligible_paths": ["README.md", "rules.yaml"],
            });
        });
        delete_in_workspace(&fixture, &app, &run);
        let unsure = FinalOutput::parse(&serde_json::json!({"answer": "Which title must remain?", "proposal": {"rationale": "Align the documents"}, "reconciliation_decision": "NeedsClarification"}).to_string(), true)
        .unwrap();
        commit(&app.core, &run, &unsure).unwrap();
        assert_eq!(
            held(&app, &run),
            None,
            "reconciliation withdrew auto-accept"
        );
    }

    #[test]
    fn automatic_approval_never_applies_unapproved_or_cancelled_runs() {
        let fixture = ProposalFixture::new();
        let app = fixture.app();
        let run = automatic_run(&fixture, &app, false);
        fixture.edit_workspace(&app, &run);
        app.save_agent_edit_preferences(crate::preferences::AgentEditPreferences {
            automatically_apply: true,
        })
        .unwrap();
        commit(&app.core, &run, &proposed()).unwrap();
        assert_eq!(
            app.agent_run_proposal(&run.run_id).unwrap().unwrap().status,
            crate::review::ProposalStatus::Pending
        );
        assert_eq!(
            std::fs::read_to_string(fixture.root.join("spec/rules.yaml")).unwrap(),
            "enabled: false\n"
        );

        let stopped_fixture = ProposalFixture::new();
        let stopped_app = stopped_fixture.app();
        let stopped = automatic_run(&stopped_fixture, &stopped_app, true);
        stopped_fixture.edit_workspace(&stopped_app, &stopped);
        stopped_fixture.database().execute(
            "INSERT INTO agent_reservations(run_id,conversation_id,specification_id,owner_id,cancel_requested) VALUES(?1,?2,?3,'test',1)",
            params![stopped.run_id, stopped.conversation_id, stopped.specification_id]
        ).unwrap();
        assert!(commit(&stopped_app.core, &stopped, &proposed()).is_err());
        assert!(
            stopped_app
                .list_proposals(&stopped.conversation_id, 0)
                .unwrap()
                .is_empty()
        );
        assert_eq!(
            std::fs::read_to_string(stopped_fixture.root.join("spec/rules.yaml")).unwrap(),
            "enabled: false\n"
        );
    }

    #[test]
    fn automatic_approval_does_not_allow_answer_or_handoff_to_publish_or_apply_changes() {
        for intent in ["Answer", "PrepareWorkerRequest"] {
            let fixture = ProposalFixture::new();
            let app = fixture.app();
            let mut run = automatic_run(&fixture, &app, true);
            {
                let state = app.writer().unwrap();
                let manifest: String = state
                    .store
                    .connection
                    .query_row(
                        "SELECT manifest FROM agent_captures WHERE run_id=?1",
                        [&run.run_id],
                        |row| row.get(0),
                    )
                    .unwrap();
                let mut manifest: Value = serde_json::from_str(&manifest).unwrap();
                manifest["action"]["intent"] = json!(intent);
                let manifest = serde_json::to_string(&manifest).unwrap();
                let digest = files::digest(manifest.as_bytes());
                state
                    .store
                    .connection
                    .execute(
                        "UPDATE agent_captures SET manifest=?2,digest=?3 WHERE run_id=?1",
                        params![run.run_id, manifest, digest],
                    )
                    .unwrap();
                run.capture = super::super::AgentCaptureState::Ready { digest };
                persistence::save(&state.store.connection, &run).unwrap();
            }
            let answer = FinalOutput::parse("Answer only", false).unwrap();
            commit(&app.core, &run, &answer).unwrap();
            assert_eq!(
                app.agent_run(&run.run_id).unwrap().status,
                AgentRunStatus::Completed
            );
            assert!(
                app.list_proposals(&run.conversation_id, 0)
                    .unwrap()
                    .is_empty()
            );
        }
    }

    #[test]
    #[ignore = "creates a disposable native automatic-edit fixture"]
    fn seed_native_automatic_edit_fixture() {
        let fixture = ProposalFixture::new();
        let app = fixture.app();
        let run = automatic_run(&fixture, &app, true);
        fixture.edit_workspace(&app, &run);
        commit(&app.core, &run, &proposed()).unwrap();
        println!("NATIVE_PROPOSAL_FIXTURE={}", fixture.root.display());
        drop(app);
        std::mem::forget(fixture);
    }

    #[test]
    #[ignore = "creates a disposable native Activity preview fixture with a real editing admission"]
    fn seed_native_activity_preview_fixture() {
        let fixture = ProposalFixture::new();
        let app = fixture.app();
        super::action_tests::configure(&fixture);
        app.save_agent_edit_preferences(crate::preferences::AgentEditPreferences {
            automatically_apply: false,
        })
        .unwrap();
        let run_id = uuid::Uuid::new_v4().to_string();
        let admitted = begin_action(
            &app,
            &fixture.conversation_id,
            &run_id,
            1,
            super::super::AgentActionIntent::RequestEdit,
            None,
        )
        .unwrap();
        let mut run = super::action_tests::await_terminal(&app, &admitted.run_id);
        app.stop_all_agents().unwrap();
        assert!(matches!(
            run.capture,
            super::super::AgentCaptureState::Ready { .. }
        ));
        assert!(
            persistence::admission(&app.writer().unwrap().store.connection, &run.run_id).is_ok()
        );
        // Only final output is synthetic; admission, capture and publication are real.
        run.status = AgentRunStatus::Running;
        persistence::save(&app.writer().unwrap().store.connection, &run).unwrap();
        fixture.edit_workspace(&app, &run);
        commit(&app.core, &run, &proposed()).unwrap();
        let proposal = app.agent_run_proposal(&run.run_id).unwrap().unwrap();
        assert_eq!(proposal.status, crate::review::ProposalStatus::Pending);
        let activity = app.editing_activity(&fixture.specification_id).unwrap();
        assert!(activity.jobs.iter().any(|job| {
            job.job_id == run.run_id
                && job.proposal_id.as_deref() == Some(proposal.proposal_id.as_str())
        }));
        println!("NATIVE_PROPOSAL_FIXTURE={}", fixture.root.display());
        drop(app);
        std::mem::forget(fixture);
    }

    #[test]
    fn commentary_shows_as_written_and_never_commits_a_result() {
        let mut output = OutputStream::default();
        output
            .started(&json!({"id":"progress","phase":"commentary","text":""}))
            .unwrap();
        output.delta("progress", "Reading **source**.").unwrap();
        assert_eq!(output.provisional(), "Reading **source**.");
        assert!(output.finish().is_err());
    }

    #[test]
    fn final_answer_streams_without_its_trailer() {
        let mut output = OutputStream::default();
        output
            .started(&json!({"id":"commentary","phase":"commentary","text":""}))
            .unwrap();
        output
            .delta("commentary", "Reading the captured source.")
            .unwrap();
        output.completed(&json!({"id":"commentary","phase":"commentary","text":"Reading the captured source."})).unwrap();
        assert!(output.finish().is_err());
        output
            .started(&json!({"id":"final","phase":"final_answer","text":""}))
            .unwrap();
        output.delta("final", "Rea").unwrap();
        assert_eq!(output.provisional(), "Rea");
        assert!(output.finish().is_err());
        output.delta("final", "dy\n\n<!-- peer-spec\ntit").unwrap();
        assert_eq!(output.provisional(), "Ready");
        let text = "Ready\n\n<!-- peer-spec\ntitle: Ready state\n-->";
        output
            .completed(&json!({"id":"final","phase":"final_answer","text":text}))
            .unwrap();
        let FinalOutput::Reply(reply) = output.finish().unwrap() else {
            panic!("a reply");
        };
        assert_eq!(reply.answer, "Ready");
        assert_eq!(reply.title.as_deref(), Some("Ready state"));
        assert!(
            output
                .completed(&json!({"id":"other-final","phase":"final_answer","text":"Other"}))
                .is_err()
        );
        let mut unknown = OutputStream::default();
        unknown
            .completed(&json!({"id":"unknown","phase":null,"text":"Ready"}))
            .unwrap();
        assert!(unknown.finish().is_err());
        assert_eq!(
            unknown.provisional(),
            "Preparing response and suggested changes…"
        );
    }

    #[test]
    fn empty_oversized_and_off_contract_results_cannot_become_answers() {
        for text in ["", "  \n", "<!-- peer-spec\ntitle: Only a title\n-->"] {
            assert!(
                matches!(FinalOutput::parse(text, false), Ok(FinalOutput::EmptyReply)),
                "{text:?}"
            );
        }
        assert!(FinalOutput::parse(&"x".repeat(ANSWER_LIMIT + 1), false).is_err());
        assert!(FinalOutput::parse(&" ".repeat(FINAL_LIMIT + 1), false).is_err());
        for text in [
            r#"Just ordinary text"#,
            r#"{"answer":"Ready","proposal":null}"#,
            r#"{"answer":" ","proposal":null,"reconciliation_decision":"Compatible"}"#,
            r#"{"answer":"Ready","proposal":{"rationale":""},"reconciliation_decision":"Compatible"}"#,
            r#"{"answer":"Ready","proposal":{"rationale":"x","edits":[]},"reconciliation_decision":"Compatible"}"#,
        ] {
            assert!(FinalOutput::parse(text, true).is_err(), "{text}");
        }
        assert!(
            FinalOutput::parse(
                r#"{"answer":"Ready","proposal":{"rationale":"x"},"reconciliation_decision":"Compatible"}"#,
                true
            )
            .is_ok()
        );
    }

    #[test]
    fn final_answer_proposal_and_run_commit_atomically_and_replay_exactly_once() {
        let fixture = ProposalFixture::new();
        let app = fixture.app();
        let run = active(&fixture, &app);
        fixture.edit_workspace(&app, &run);
        let output = proposed();
        commit(&app.core, &run, &output).unwrap();
        assert_eq!(
            app.agent_run(&run.run_id).unwrap().status,
            AgentRunStatus::Completed
        );
        assert_eq!(
            app.list_messages(&fixture.conversation_id, 0)
                .unwrap()
                .len(),
            2
        );
        let proposals = app.list_proposals(&fixture.conversation_id, 0).unwrap();
        assert_eq!(proposals.len(), 1);
        assert_eq!(proposals[0].status, crate::review::ProposalStatus::Pending);
        assert_eq!(proposals[0].origin.run_id(), Some(run.run_id.as_str()));
        let proposal = app.read_proposal(&proposals[0].proposal_id).unwrap();
        assert!(
            proposal.files[0]
                .after_html
                .as_ref()
                .unwrap()
                .contains("Revised")
        );
        assert!(proposal.files[1].after_html.is_none());
        assert_eq!(
            std::fs::read_to_string(fixture.root.join("spec/rules.yaml")).unwrap(),
            "enabled: false\n"
        );
        commit(&app.core, &run, &output).unwrap();
        assert_eq!(
            app.list_messages(&fixture.conversation_id, 0)
                .unwrap()
                .len(),
            2
        );
        assert_eq!(
            app.list_proposals(&fixture.conversation_id, 0)
                .unwrap()
                .len(),
            1
        );
        let changed = FinalOutput::parse("A different answer.", false).unwrap();
        assert!(matches!(
            commit(&app.core, &run, &changed),
            Err(WorkbenchError::Conflict(_))
        ));
    }

    /// REQ-149.3: a reply with no text fails the run with a typed error, posts no answer and
    /// still offers the copy's changes as a change card; an exact replay changes nothing.
    #[test]
    fn an_empty_reply_fails_the_run_and_keeps_the_changes_as_a_proposal() {
        let fixture = ProposalFixture::new();
        let app = fixture.app();
        let run = active(&fixture, &app);
        fixture.edit_workspace(&app, &run);
        let output = FinalOutput::parse("<!-- peer-spec\nreply: Yes\n-->", false).unwrap();
        commit(&app.core, &run, &output).unwrap();
        let ended = app.agent_run(&run.run_id).unwrap();
        assert_eq!(ended.status, AgentRunStatus::Failed);
        assert_eq!(
            ended.error.as_deref(),
            Some(WorkbenchError::from(ReplyError::Empty).to_string().as_str())
        );
        let messages = app.list_messages(&fixture.conversation_id, 0).unwrap();
        assert_eq!(messages.len(), 1, "no answer is posted");
        let proposals = app.list_proposals(&fixture.conversation_id, 0).unwrap();
        assert_eq!(proposals.len(), 1);
        assert_eq!(proposals[0].status, crate::review::ProposalStatus::Pending);
        assert_eq!(proposals[0].rationale, EMPTY_REPLY_RATIONALE);
        assert_eq!(proposals[0].origin.run_id(), Some(run.run_id.as_str()));
        commit(&app.core, &run, &output).unwrap();
        assert_eq!(
            app.list_proposals(&fixture.conversation_id, 0)
                .unwrap()
                .len(),
            1
        );
    }

    #[test]
    fn invalid_proposal_and_failed_receipt_commit_rollback_answer_and_completed_run() {
        let fixture = ProposalFixture::new();
        let app = fixture.app();
        let run = active(&fixture, &app);
        let workspace = fixture.edit_workspace(&app, &run);
        std::fs::remove_dir_all(&workspace).unwrap();
        let output = proposed();
        assert!(commit(&app.core, &run, &output).is_err());
        assert_eq!(
            app.agent_run(&run.run_id).unwrap().status,
            AgentRunStatus::Running
        );
        assert_eq!(
            app.list_messages(&fixture.conversation_id, 0)
                .unwrap()
                .len(),
            1
        );
        assert!(
            app.list_proposals(&fixture.conversation_id, 0)
                .unwrap()
                .is_empty()
        );
        fixture.edit_workspace(&app, &run);
        let database = fixture.database();
        database.execute_batch("CREATE TRIGGER fail_result_receipt BEFORE INSERT ON agent_result_receipts BEGIN SELECT RAISE(ABORT,'injected result failure'); END;").unwrap();
        assert!(matches!(
            commit(&app.core, &run, &output),
            Err(WorkbenchError::Storage(_))
        ));
        assert_eq!(
            app.agent_run(&run.run_id).unwrap().status,
            AgentRunStatus::Running
        );
        assert_eq!(
            app.list_messages(&fixture.conversation_id, 0)
                .unwrap()
                .len(),
            1
        );
        assert!(
            app.list_proposals(&fixture.conversation_id, 0)
                .unwrap()
                .is_empty()
        );
        database
            .execute_batch("DROP TRIGGER fail_result_receipt;")
            .unwrap();
        commit(&app.core, &run, &output).unwrap();
        assert_eq!(
            app.agent_run(&run.run_id).unwrap().status,
            AgentRunStatus::Completed
        );
    }

    #[test]
    fn capture_takes_a_new_output_identity_and_names_prior_versions() {
        let fixture = ProposalFixture::new();
        let app = fixture.app();
        let prior = fixture.propose(&app);
        let run_id = uuid::Uuid::new_v4().to_string();
        let configuration = super::super::AgentConfiguration {
            executable_path: "/unused/provider".into(),
            model: crate::agent::ModelRef::codex("fixture"),
            reasoning_effort: "high".into(),
            mcp_servers_enabled: true,
            plugins_enabled: true,
            skills_enabled: true,
            debug_diagnostics: false,
        };
        let state = app.writer().unwrap();
        let capture = super::super::capture::prepare(
            &state,
            &fixture.conversation_id,
            1,
            &run_id,
            &configuration,
        )
        .unwrap();
        let manifest: Value = serde_json::from_str(
            &std::fs::read_to_string(capture.directory.join("context.json")).unwrap(),
        )
        .unwrap();
        assert!(uuid::Uuid::parse_str(manifest["proposal_id"].as_str().unwrap()).is_ok());
        assert_eq!(
            manifest["prior_proposals"][0]["proposal_id"],
            prior.summary.proposal_id
        );
        assert_eq!(manifest["prior_proposals_omitted"], 0);
    }

    #[test]
    fn selected_refinement_captures_all_exact_edits_beyond_recent_history_and_retains_retry_identity()
     {
        let fixture = ProposalFixture::new();
        let app = fixture.app();
        assert!(
            app.latest_proposal(&fixture.conversation_id)
                .unwrap()
                .is_none()
        );
        let selected = fixture.propose(&app);
        let mut newest = selected.summary.clone();
        for _ in 0..50 {
            newest = fixture.propose(&app).summary;
        }
        let first_page = app.list_proposals(&fixture.conversation_id, 0).unwrap();
        assert_eq!(first_page.len(), 50);
        assert_eq!(first_page[0].proposal_id, selected.summary.proposal_id);
        assert!(
            first_page
                .windows(2)
                .all(|rows| rows[0].ordinal < rows[1].ordinal)
        );
        assert_eq!(
            app.latest_proposal(&fixture.conversation_id)
                .unwrap()
                .unwrap()
                .proposal_id,
            newest.proposal_id
        );
        assert_eq!(
            app.list_proposals(&fixture.conversation_id, first_page.last().unwrap().ordinal)
                .unwrap()[0]
                .proposal_id,
            newest.proposal_id
        );
        super::action_tests::configure(&fixture);
        let run_id = uuid::Uuid::new_v4().to_string();
        let run = begin_action(
            &app,
            &fixture.conversation_id,
            &run_id,
            1,
            super::super::AgentActionIntent::RequestEdit,
            Some(&selected.summary.proposal_id),
        )
        .unwrap();
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(5);
        while app.agent_run(&run.run_id).unwrap().status.is_active() {
            assert!(std::time::Instant::now() < deadline);
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        app.stop_all_agents().unwrap();
        let run = app.agent_run(&run.run_id).unwrap();
        let directory = fixture
            .root
            .join("state/agent-runs")
            .join(&run_id)
            .join("capture");
        let captured = std::fs::read(directory.join("context.json")).unwrap();
        assert_eq!(files::digest(&captured), run.capture.digest().unwrap());
        let manifest: Value = serde_json::from_slice(&captured).unwrap();
        assert_eq!(
            manifest["selected_refinement_proposal_id"],
            selected.summary.proposal_id
        );
        assert_eq!(
            manifest["selected_refinement"]["summary"]["group_digest"],
            selected.summary.group_digest
        );
        assert_eq!(manifest["prior_proposals_omitted"], 31);
        assert!(
            manifest["prior_proposals"]
                .as_array()
                .unwrap()
                .iter()
                .all(|prior| prior["proposal_id"] != selected.summary.proposal_id)
        );
        let evidence = manifest["selected_refinement"]["files"].as_array().unwrap();
        assert_eq!(evidence.len(), selected.files.len());
        for (reference, file) in evidence.iter().zip(&selected.files) {
            assert_eq!(reference["relative_path"], file.relative_path);
            for (path_key, revision_key, source) in [
                ("before_path", "before_revision", &file.before_source),
                ("after_path", "after_revision", &file.after_source),
            ] {
                let bytes =
                    std::fs::read(directory.join(reference[path_key].as_str().unwrap())).unwrap();
                assert_eq!(bytes, source.as_deref().unwrap().as_bytes());
                assert_eq!(reference[revision_key], files::digest(&bytes));
            }
        }
        assert_eq!(
            begin_action(
                &app,
                &fixture.conversation_id,
                &run_id,
                1,
                super::super::AgentActionIntent::RequestEdit,
                Some(&selected.summary.proposal_id),
            )
            .unwrap()
            .capture,
            run.capture
        );
        assert!(
            begin_action(
                &app,
                &fixture.conversation_id,
                &run_id,
                1,
                super::super::AgentActionIntent::RequestEdit,
                Some(&newest.proposal_id),
            )
            .is_err()
        );
        assert!(
            begin_action(
                &app,
                &fixture.conversation_id,
                &run_id,
                1,
                super::super::AgentActionIntent::Answer,
                None,
            )
            .is_err()
        );
        assert_eq!(
            Some(std::fs::read_to_string(fixture.root.join("spec/README.md")).unwrap()),
            selected.files[0].before_source
        );
        let draft = app
            .start_chat_draft(
                &crate::conversations::DiscussionOwner::specification(&fixture.specification_id),
                &uuid::Uuid::new_v4().to_string(),
            )
            .unwrap();
        let draft = app
            .save_draft(&draft.id, draft.revision, "Other", "Other discussion")
            .unwrap();
        let other = app
            .submit_message(&draft.id, draft.revision, &uuid::Uuid::new_v4().to_string())
            .unwrap();
        assert!(
            app.latest_proposal(&other.conversation_id)
                .unwrap()
                .is_none()
        );
        let refused_id = uuid::Uuid::new_v4().to_string();
        assert!(matches!(
            begin_action(
                &app,
                &other.conversation_id,
                &refused_id,
                1,
                super::super::AgentActionIntent::RequestEdit,
                Some(&selected.summary.proposal_id),
            ),
            Err(WorkbenchError::Conflict(_))
        ));
        assert!(app.agent_run(&refused_id).is_err());
        assert!(
            !fixture
                .root
                .join("state/agent-runs")
                .join(refused_id)
                .exists()
        );
    }

    /// REQ-102.1: a turn that ends without derivation (here, failed) releases its workspace in
    /// its terminal save and leaves the settled state; its edits are never published.
    #[test]
    fn a_failed_turn_releases_its_workspace_and_keeps_its_settled_state() {
        let fixture = ProposalFixture::new();
        let app = fixture.app();
        let mut run = active(&fixture, &app);
        fixture.edit_workspace(&app, &run);
        run.status = AgentRunStatus::Failed;
        persistence::save(&app.writer().unwrap().store.connection, &run).unwrap();
        let record = super::super::workspace::load(&fixture.database(), &run.context_id)
            .unwrap()
            .unwrap();
        assert_eq!(record.running_run_id, None);
        assert_eq!(
            record.settled,
            super::super::workspace::SettledState::Synced
        );
        assert!(app.agent_run_proposal(&run.run_id).unwrap().is_none());
    }

    /// REQ-101.6: the result carries no edits and no predecessor; naming either is off-contract,
    /// and the provider schema has no place for them.
    /// SPEC-026 D15, D16: the trailer's title names the discussion only while its title is
    /// provisional, and its suggested replies are kept on the answer; neither shows in the text.
    #[test]
    fn a_reply_trailer_titles_a_provisional_discussion_and_keeps_its_replies() {
        let text = "Answered.\n\n<!-- peer-spec\ntitle: Retry rules\nreply: Shorten it\n-->";
        for (origin, expected) in [("fallback", "Retry rules"), ("user", "Chosen title")] {
            let fixture = ProposalFixture::new();
            let app = fixture.app();
            let run = active(&fixture, &app);
            fixture.edit_workspace(&app, &run);
            app.writer()
                .unwrap()
                .store
                .connection
                .execute(
                    "UPDATE conversations SET title='Chosen title',title_origin=?2 WHERE id=?1",
                    params![fixture.conversation_id, origin],
                )
                .unwrap();
            FinalOutput::parse(text, false)
                .unwrap()
                .commit(&app.core, &run)
                .unwrap();
            assert_eq!(
                app.read_conversation(&fixture.conversation_id)
                    .unwrap()
                    .title,
                expected,
                "{origin}"
            );
            let answer = app
                .list_messages(&fixture.conversation_id, 0)
                .unwrap()
                .pop()
                .unwrap();
            assert_eq!(answer.body, "Answered.");
            assert_eq!(answer.suggested_replies, ["Shorten it"]);
        }
    }

    #[test]
    fn only_reconciliation_has_an_output_schema() {
        let schema = reconciliation_schema();
        assert_eq!(
            schema["required"],
            json!(["answer", "proposal", "reconciliation_decision"])
        );
        assert_eq!(
            schema["properties"]["proposal"]["anyOf"][1]["additionalProperties"],
            json!(false)
        );
    }
}

#[cfg(test)]
#[path = "action_tests.rs"]
pub(crate) mod action_tests;

#[cfg(test)]
#[path = "preparation_tests.rs"]
mod preparation_tests;
