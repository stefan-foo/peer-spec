//! The pinned provider's constrained final message is decoded once, then committed atomically with
//! its answer and optional immutable proposal. Streamed answer previews grant no publication or
//! proposal authority. Human messages never enter this parser.
pub(super) mod preview;
use super::{AgentRun, AgentRunStatus, persistence, unavailable};
use crate::{CoreState, WorkbenchError, files, review::ProposedEdit, wire::required_option};
use rusqlite::{OptionalExtension, params};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

pub(super) const ANSWER_LIMIT: usize = 256 * 1024;
const PROPOSAL_LIMIT: usize = 4 * 1024 * 1024;
pub(super) const FINAL_LIMIT: usize = 6 * 1024 * 1024;

/// The admitted owner and action select the terminal contract; transports carry either form.
#[derive(Debug)]
pub(crate) enum FinalOutput {
    Edits(CompletedOutput),
    Creation(CreationOutput),
}

impl FinalOutput {
    pub(crate) fn parse(text: &str, creation: bool) -> Result<Self, WorkbenchError> {
        if creation {
            CreationOutput::parse(text).map(Self::Creation)
        } else {
            CompletedOutput::parse(text).map(Self::Edits)
        }
    }
    pub(crate) fn commit(&self, core: &CoreState, run: &AgentRun) -> Result<(), WorkbenchError> {
        match self {
            Self::Edits(output) => commit(core, run, output),
            Self::Creation(output) => commit_creation(core, run, output),
        }
    }
}

/// Project RequestEdit results have an explicitly nullable creation, never edit authority.
#[derive(Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct CreationOutput {
    answer: String,
    #[serde(deserialize_with = "required_option")]
    creation: Option<CreationSuggestion>,
}

/// Destination and relative files supplied by the provider; all authority is revalidated locally.
#[derive(Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct CreationSuggestion {
    rationale: String,
    #[serde(deserialize_with = "required_option")]
    predecessor_id: Option<String>,
    title: String,
    root: String,
    folder: String,
    files: Vec<CreationReplacement>,
}

/// Exactly one inline or staged source representation is required per new file.
#[derive(Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct CreationReplacement {
    relative_path: String,
    #[serde(
        default,
        deserialize_with = "present_value",
        skip_serializing_if = "Option::is_none"
    )]
    source: Option<String>,
    #[serde(
        default,
        deserialize_with = "present_value",
        skip_serializing_if = "Option::is_none"
    )]
    staged_file: Option<super::text_edits::StagedFile>,
}

/// Strict provider-neutral creation schema (SPEC-014 §6.1).
pub(super) fn creation_schema() -> Value {
    json!({"type":"object","additionalProperties":false,"required":["answer","creation"],"properties":{
    "answer":{"type":"string"},"creation":{"anyOf":[{"type":"null"},{"type":"object","additionalProperties":false,
    "required":["rationale","predecessor_id","title","root","folder","files"],"properties":{
    "rationale":{"type":"string"},"predecessor_id":{"type":["string","null"]},"title":{"type":"string"},"root":{"type":"string"},"folder":{"type":"string"},
    "files":{"type":"array","items":{"anyOf":[
      {"type":"object","additionalProperties":false,"required":["relative_path","staged_file"],"properties":{
        "relative_path":{"type":"string"},"staged_file":{"type":"object","additionalProperties":false,"required":["relative_path","digest"],"properties":{"relative_path":{"type":"string"},"digest":{"type":"string"}}}}},
      {"type":"object","additionalProperties":false,"required":["relative_path","source"],"properties":{"relative_path":{"type":"string"},"source":{"type":"string"}}}
    ]}}}}]}}})
}

pub(super) fn schema_for(
    owner: &crate::conversations::DiscussionOwner,
    intent: super::AgentActionIntent,
) -> Value {
    if matches!(owner, crate::conversations::DiscussionOwner::Project { .. })
        && intent == super::AgentActionIntent::RequestEdit
    {
        creation_schema()
    } else {
        schema()
    }
}

impl CreationOutput {
    pub(super) fn parse(text: &str) -> Result<Self, WorkbenchError> {
        if text.len() > FINAL_LIMIT {
            return Err(WorkbenchError::Limit(
                "Creation result exceeds its 6 MiB encoded limit.".into(),
            ));
        }
        let output: Self = serde_json::from_str(text).map_err(|error| {
            WorkbenchError::InvalidInput(format!(
                "Creation contract check: {error}. No answer or creation was published."
            ))
        })?;
        if output.answer.trim().is_empty() || output.answer.len() > ANSWER_LIMIT {
            return Err(WorkbenchError::InvalidInput(
                "Creation answer check: use text within 256 KiB.".into(),
            ));
        }
        if output.creation.as_ref().is_some_and(|p| {
            p.files
                .iter()
                .any(|f| f.source.is_some() == f.staged_file.is_some())
        }) {
            return Err(WorkbenchError::InvalidInput("Creation check 6 (representation): choose exactly one source or staged_file per file.".into()));
        }
        Ok(output)
    }

    fn receipt_digest(&self) -> String {
        let mut encoder = crate::digest::DigestEncoder::new("agent-creation-result");
        encoder.text(&self.answer);
        match &self.creation {
            None => {
                encoder.optional_text(None);
            }
            Some(p) => {
                encoder
                    .text(&p.rationale)
                    .optional_text(p.predecessor_id.as_deref())
                    .text(&p.title)
                    .text(&p.root)
                    .text(&p.folder)
                    .list(&p.files, |encoder, file| {
                        encoder
                            .text(&file.relative_path)
                            .optional_text(file.source.as_deref());
                        match &file.staged_file {
                            Some(staged) => staged.encode(encoder),
                            None => {
                                encoder.optional_text(None);
                            }
                        }
                    });
            }
        }
        encoder.finish()
    }
}

/// Creation publication is atomic with the answer and receipt. Exact replays reconcile before
/// preparation errors are observed; this path never invokes canonical creation or auto-approval.
fn commit_creation(
    core: &CoreState,
    run: &AgentRun,
    output: &CreationOutput,
) -> Result<(), WorkbenchError> {
    let digest = output.receipt_digest();
    let prepared = output.creation.as_ref().map(|p| {
        let sources = p.files.iter().map(|file| {
            let source = match (&file.source, &file.staged_file) {
                (Some(source), None) => source.clone(),
                (None, Some(staged)) => super::text_edits::read_staged(core.directory(), &run.run_id, staged)
                    .map_err(|error| error.with_diagnostic("Creation check 6 (staged file)."))?,
                _ => return Err(WorkbenchError::InvalidInput("Creation check 6 (representation): choose exactly one source or staged_file.".into())),
            };
            Ok((file.relative_path.clone(), source))
        }).collect::<Result<Vec<_>,WorkbenchError>>()?;
        crate::review::creation::prepare_publication(core, run, p.predecessor_id.clone(), &p.rationale, &p.title, &p.root, &p.folder, sources)
    }).transpose();
    let state = core.writer()?;
    let tx = state.store.connection.unchecked_transaction()?;
    let prior: Option<String> = tx
        .query_row(
            "SELECT digest FROM agent_result_receipts WHERE run_id=?1",
            [&run.run_id],
            |r| r.get(0),
        )
        .optional()?;
    if let Some(prior) = prior {
        return if prior == digest {
            Ok(())
        } else {
            Err(WorkbenchError::Conflict(
                "This run already retains a different completed result.".into(),
            ))
        };
    }
    if persistence::cancellation_requested(&tx, &run.run_id)? {
        return Err(WorkbenchError::Conflict(
            "The run was stopped before its terminal result committed.".into(),
        ));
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
    let mut completed = saved;
    completed.status = AgentRunStatus::Completed;
    completed.provisional_text = output.answer.clone();
    completed.error = None;
    persistence::save(&tx, &completed)?;
    let id = prepared?
        .map(|prepared| crate::review::creation::publish_prepared(&tx, prepared))
        .transpose()?;
    crate::conversations::append_agent_message(
        &tx,
        &run.conversation_id,
        &run.run_id,
        &output.answer,
        &run.requested_model.author(),
    )?;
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
    persistence::publish_run(&state, &run.run_id)
}

/// A final result has a required answer and an explicitly nullable suggestion.
#[derive(Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct CompletedOutput {
    answer: String,
    #[serde(deserialize_with = "required_option")]
    proposal: Option<Suggestion>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    reconciliation_decision: Option<ReconciliationDecision>,
}
/// Model assessment does not prove semantics; uncertain decisions never authorize automatic source application.
#[derive(Debug, Serialize, Deserialize, PartialEq, Eq)]
enum ReconciliationDecision {
    Compatible,
    NeedsClarification,
    InsufficientEvidence,
}
/// Provider suggestions contain relative captured references, not source-write authority or app IDs.
#[derive(Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Suggestion {
    rationale: String,
    #[serde(deserialize_with = "required_option")]
    predecessor_id: Option<String>,
    edits: Vec<Replacement>,
}
/// Unknown nested fields are rejected instead of silently changing a patch's meaning.
#[derive(Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Replacement {
    relative_path: String,
    expected_revision: String,
    #[serde(
        default,
        deserialize_with = "present_value",
        skip_serializing_if = "Option::is_none"
    )]
    after_source: Option<String>,
    #[serde(
        default,
        deserialize_with = "present_value",
        skip_serializing_if = "Option::is_none"
    )]
    replacements: Option<Vec<super::text_edits::TextReplacement>>,
    #[serde(
        default,
        deserialize_with = "present_value",
        skip_serializing_if = "Option::is_none"
    )]
    staged_file: Option<super::text_edits::StagedFile>,
}
fn present_value<'de, D, T>(deserializer: D) -> Result<Option<T>, D::Error>
where
    D: serde::Deserializer<'de>,
    T: Deserialize<'de>,
{
    T::deserialize(deserializer).map(Some)
}

/// Installed TurnStartParams.outputSchema accepts a JSON Schema constraining the final message.
/// Keep the wire schema to strict objects, arrays, strings and nullable unions; size checks are local.
pub(super) fn schema() -> Value {
    json!({"type":"object","additionalProperties":false,"required":["answer","proposal"],"properties":{
        "answer":{"type":"string"},
        "proposal":{"anyOf":[{"type":"null"},{"type":"object","additionalProperties":false,
            "required":["rationale","predecessor_id","edits"],"properties":{
                "rationale":{"type":"string"},"predecessor_id":{"type":["string","null"]},
                "edits":{"type":"array","items":{"anyOf":[
                    {"type":"object","additionalProperties":false,
                        "required":["relative_path","expected_revision","staged_file"],"properties":{
                            "relative_path":{"type":"string"},"expected_revision":{"type":"string"},
                            "staged_file":{"type":"object","additionalProperties":false,
                                "required":["relative_path","digest"],"properties":{
                                    "relative_path":{"type":"string"},"digest":{"type":"string"}}}
                        }},
                    {"type":"object","additionalProperties":false,
                        "required":["relative_path","expected_revision","replacements"],"properties":{
                            "relative_path":{"type":"string"},"expected_revision":{"type":"string"},
                            "replacements":{"type":"array","items":{"type":"object","additionalProperties":false,
                                "required":["before","after"],"properties":{"before":{"type":"string"},"after":{"type":"string"}}}}
                        }},
                    {"type":"object","additionalProperties":false,
                        "required":["relative_path","expected_revision","after_source"],"properties":{
                            "relative_path":{"type":"string"},"expected_revision":{"type":"string"},"after_source":{"type":"string"}
                        }}
                ]}}
            }}]}
    }})
}

impl CompletedOutput {
    /// `digest-v2` of the decoded result, stored as the run's result receipt: answer, then the
    /// optional proposal (rationale, predecessor, edits), then the optional reconciliation
    /// decision. Each edit encodes its path, expected revision and its optional full text,
    /// replacements and staged file, so an exact replay reproduces the same receipt.
    fn receipt_digest(&self) -> String {
        let mut encoder = crate::digest::DigestEncoder::new("agent-result");
        encoder.text(&self.answer);
        match &self.proposal {
            None => {
                encoder.optional_text(None);
            }
            Some(proposal) => {
                encoder
                    .text(&proposal.rationale)
                    .optional_text(proposal.predecessor_id.as_deref())
                    .list(&proposal.edits, |encoder, edit| {
                        encoder
                            .text(&edit.relative_path)
                            .text(&edit.expected_revision)
                            .optional_text(edit.after_source.as_deref())
                            .optional_list(edit.replacements.as_deref(), |encoder, replacement| {
                                replacement.encode(encoder)
                            });
                        match &edit.staged_file {
                            Some(staged) => staged.encode(encoder),
                            None => {
                                encoder.optional_text(None);
                            }
                        }
                    });
            }
        }
        encoder.optional_text(self.reconciliation_decision.as_ref().map(
            |decision| match decision {
                ReconciliationDecision::Compatible => "Compatible",
                ReconciliationDecision::NeedsClarification => "NeedsClarification",
                ReconciliationDecision::InsufficientEvidence => "InsufficientEvidence",
            },
        ));
        encoder.finish()
    }

    pub(super) fn parse(text: &str) -> Result<Self, WorkbenchError> {
        if text.len() > FINAL_LIMIT {
            return Err(unavailable(
                "The final result exceeded its 6 MiB encoded limit.",
            ));
        }
        let output: Self = serde_json::from_str(text).map_err(|_|unavailable("The completed provider message did not match the required answer/proposal contract. No answer or proposal was committed."))?;
        if output.answer.trim().is_empty() || output.answer.len() > ANSWER_LIMIT {
            return Err(unavailable(
                "The final answer must contain text within 256 KiB.",
            ));
        }
        if let Some(proposal) = &output.proposal
            && (proposal.rationale.trim().is_empty()
                || proposal.rationale.len() > 64 * 1024
                || proposal.edits.is_empty()
                || proposal.edits.len() > files::INVENTORY_LIMIT
                || proposal.edits.iter().any(|edit| {
                    [
                        edit.after_source.is_some(),
                        edit.replacements.is_some(),
                        edit.staged_file.is_some(),
                    ]
                    .into_iter()
                    .filter(|present| *present)
                    .count()
                        != 1
                })
                || serde_json::to_vec(proposal)?.len() > PROPOSAL_LIMIT)
        {
            return Err(unavailable(
                "The final proposal exceeded its bounded rationale/edit contract.",
            ));
        }
        Ok(output)
    }
}

/// Application-generated output identity and captured predecessor references are immutable run input.
#[derive(Deserialize)]
struct OutputContext {
    proposal_id: String,
    prior_proposals: Vec<PriorProposal>,
    #[serde(default)]
    selected_refinement_proposal_id: Option<String>,
}
/// A predecessor must have been visible in this exact captured discussion context.
#[derive(Deserialize)]
struct PriorProposal {
    proposal_id: String,
}

/// Prepares a result's proposal without the writer: verifies the captured context, materializes
/// compact or staged edits from the run's files and installs the proposal objects.
fn prepare_proposal(
    core: &CoreState,
    run: &AgentRun,
    proposal: &Suggestion,
) -> Result<crate::review::PreparedProposal, WorkbenchError> {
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
    let context: OutputContext = serde_json::from_str(&manifest)?;
    if context
        .selected_refinement_proposal_id
        .as_ref()
        .is_some_and(|selected| proposal.predecessor_id.as_ref() != Some(selected))
    {
        return Err(WorkbenchError::Conflict(
            "The result must refine the exact selected proposal version.".into(),
        ));
    }
    if proposal.predecessor_id.as_ref().is_some_and(|id| {
        context.selected_refinement_proposal_id.as_ref() != Some(id)
            && !context
                .prior_proposals
                .iter()
                .any(|prior| &prior.proposal_id == id)
    }) {
        return Err(WorkbenchError::Conflict(
            "The proposed predecessor was not captured in this discussion turn.".into(),
        ));
    }
    let directory = core.directory();
    let mut materialized_bytes = 0usize;
    let edits = proposal
        .edits
        .iter()
        .map(|edit| {
            let after_source = match (&edit.after_source, &edit.replacements, &edit.staged_file) {
                (Some(source), None, None) => source.clone(),
                (None, Some(replacements), None) => super::text_edits::materialize(
                    directory,
                    &run.run_id,
                    &edit.relative_path,
                    &edit.expected_revision,
                    replacements,
                )?,
                (None, None, Some(staged)) => {
                    super::text_edits::read_staged(directory, &run.run_id, staged)?
                }
                _ => {
                    return Err(unavailable(
                        "Choose exactly one edit representation per file.",
                    ));
                }
            };
            materialized_bytes += after_source.len();
            if materialized_bytes > PROPOSAL_LIMIT {
                return Err(unavailable("Materialized proposal text exceeds 4 MiB."));
            }
            Ok(ProposedEdit {
                relative_path: edit.relative_path.clone(),
                expected_revision: edit.expected_revision.clone(),
                after_source,
            })
        })
        .collect::<Result<Vec<_>, WorkbenchError>>()?;
    crate::review::prepare_publication(
        core,
        &run.run_id,
        &context.proposal_id,
        proposal.predecessor_id.clone(),
        &proposal.rationale,
        edits,
        false,
    )
}

/// Commits a completed result. Answer and evidence publication share one short transaction;
/// the proposal's files are read and its objects installed beforehand without the writer, and a
/// preparation error surfaces only where publication needs it, so exact replays still succeed.
/// Captured automatic approval then uses the checked source journal without the writer; exact
/// replays never reapply source.
pub(super) fn commit(
    core: &CoreState,
    run: &AgentRun,
    output: &CompletedOutput,
) -> Result<(), WorkbenchError> {
    let digest = output.receipt_digest();
    let prepared = output
        .proposal
        .as_ref()
        .map(|proposal| prepare_proposal(core, run, proposal))
        .transpose();
    let (mut completed, identity, proposal_id) = {
        let state = core.writer()?;
        let transaction = rusqlite::Transaction::new_unchecked(
            &state.store.connection,
            rusqlite::TransactionBehavior::Immediate,
        )?;
        let prior: Option<String> = transaction
            .query_row(
                "SELECT digest FROM agent_result_receipts WHERE run_id=?1",
                [&run.run_id],
                |r| r.get(0),
            )
            .optional()?;
        if let Some(prior) = prior {
            if prior != digest {
                return Err(WorkbenchError::Conflict(
                    "This run already retains a different completed result.".into(),
                ));
            }
            return Ok(());
        }
        if persistence::cancellation_requested(&transaction, &run.run_id)? {
            return Err(WorkbenchError::Conflict(
                "The run was stopped before its terminal result committed.".into(),
            ));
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
        let mut identity = super::capture::identity(&state, &saved)?;
        if let Some(evidence) = &identity.reconciliation {
            let decision = output.reconciliation_decision.as_ref().ok_or_else(|| {
                unavailable("Reconciliation requires an explicit compatibility decision.")
            })?;
            if output.proposal.as_ref().is_some_and(|p| {
                p.edits
                    .iter()
                    .any(|e| !evidence.eligible_paths.contains(&e.relative_path))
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
        if output.proposal.is_some()
            && identity.action.intent != super::AgentActionIntent::RequestEdit
        {
            return Err(WorkbenchError::Conflict(
                "Only a Request edit action can publish proposed source changes.".into(),
            ));
        }
        let mut completed = run.clone();
        completed.status = AgentRunStatus::Completed;
        completed.provisional_text = output.answer.clone();
        completed.error = None;
        completed.question_request = None;
        // Keep cancellation and provider capacity through automatic source admission.
        if identity.automatically_apply_edits {
            completed.status = AgentRunStatus::Applying;
        }
        persistence::save(&transaction, &completed)?;
        let proposal_id = match prepared? {
            Some(prepared) => Some(crate::review::publish_prepared(&state.store, prepared)?),
            None => None,
        };
        crate::conversations::append_agent_message(
            &transaction,
            &run.conversation_id,
            &run.run_id,
            &output.answer,
            &run.requested_model.author(),
        )?;
        transaction.execute(
            "INSERT INTO agent_result_receipts(run_id,digest,proposal_id) VALUES(?1,?2,?3)",
            params![run.run_id, digest, &proposal_id],
        )?;
        transaction.commit()?;
        persistence::publish_run(&state, &run.run_id)?;
        (completed, identity, proposal_id)
    };
    if identity.automatically_apply_edits {
        completed.status = AgentRunStatus::Completed;
        let mut receipt = None;
        if let Some(proposal_id) = proposal_id {
            match crate::review::apply_agent_proposal_with_policy(
                core,
                &proposal_id,
                Some(&run.run_id),
                identity.conflict_policy,
            ) {
                Ok(crate::review::AutomaticApplication::Applied) => {
                    receipt = Some((proposal_id, false))
                }
                Ok(crate::review::AutomaticApplication::AlreadySatisfied) => {
                    receipt = Some((proposal_id, true))
                }
                // An expected user edit: the run completed and its proposal waits for review
                // (Conflicted) with its diagnostic; no integration receipt is written.
                Ok(crate::review::AutomaticApplication::LeftForReview(_)) => {}
                // The answer stands, so the run completed; the fault stays visible on it.
                Ok(crate::review::AutomaticApplication::StoppedOnError(error)) => {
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
    fn proposed(fixture: &ProposalFixture) -> CompletedOutput {
        CompletedOutput::parse(&json!({"answer":"The exact changes are ready for your review.","proposal":{"rationale":"Align the documents", "predecessor_id":null,"edits":fixture.edits()}}).to_string()).unwrap()
    }

    fn automatic_run(fixture: &ProposalFixture, app: &Workbench, enabled: bool) -> AgentRun {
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
        manifest["automatically_apply_edits"] = json!(enabled);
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
        // Later preference changes cannot revoke or grant this run's captured approval.
        app.save_agent_edit_preferences(crate::preferences::AgentEditPreferences::default())
            .unwrap();
        let output = proposed(&fixture);
        commit(&app.core, &run, &output).unwrap();
        let summary = app.agent_run_proposal(&run.run_id).unwrap().unwrap();
        assert_eq!(summary.status, crate::review::ProposalStatus::Accepted);
        assert_eq!(
            app.agent_run(&run.run_id).unwrap().status,
            AgentRunStatus::Completed
        );
        for edit in fixture.edits() {
            assert_eq!(
                std::fs::read_to_string(fixture.root.join("spec").join(edit.relative_path))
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
        let human_source = "# Human edit\r\nCafé 🚀\r\n";
        std::fs::write(fixture.root.join("spec/README.md"), human_source).unwrap();
        let output = proposed(&fixture);
        commit(&app.core, &run, &output).unwrap();
        // An expected user edit leaves the proposal for review; the run itself completed.
        let completed = app.agent_run(&run.run_id).unwrap();
        assert_eq!(completed.status, AgentRunStatus::Completed);
        assert!(completed.error.is_none());
        assert_eq!(completed.provisional_text, output.answer);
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

    #[test]
    fn automatic_approval_never_applies_unapproved_or_cancelled_runs() {
        let fixture = ProposalFixture::new();
        let app = fixture.app();
        let run = automatic_run(&fixture, &app, false);
        app.save_agent_edit_preferences(crate::preferences::AgentEditPreferences {
            automatically_apply: true,
        })
        .unwrap();
        commit(&app.core, &run, &proposed(&fixture)).unwrap();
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
        stopped_fixture.database().execute(
            "INSERT INTO agent_reservations(run_id,conversation_id,specification_id,owner_id,cancel_requested) VALUES(?1,?2,?3,'test',1)",
            params![stopped.run_id, stopped.conversation_id, stopped.specification_id]
        ).unwrap();
        assert!(commit(&stopped_app.core, &stopped, &proposed(&stopped_fixture)).is_err());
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
            assert!(commit(&app.core, &run, &proposed(&fixture)).is_err());
            assert!(
                app.list_proposals(&run.conversation_id, 0)
                    .unwrap()
                    .is_empty()
            );
            assert_eq!(app.list_messages(&run.conversation_id, 0).unwrap().len(), 1);
            assert_eq!(
                std::fs::read_to_string(fixture.root.join("spec/rules.yaml")).unwrap(),
                "enabled: false\n"
            );
            let answer =
                CompletedOutput::parse(r#"{"answer":"Answer only","proposal":null}"#).unwrap();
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
        commit(&app.core, &run, &proposed(&fixture)).unwrap();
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
        commit(&app.core, &run, &proposed(&fixture)).unwrap();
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
    fn structured_commentary_shows_only_answer_and_never_commits_a_result() {
        let mut output = OutputStream::default();
        output
            .started(&json!({"id":"progress","phase":"commentary","text":""}))
            .unwrap();
        let text = json!({"answer":"Reading **source**.\nNext step.","proposal":null}).to_string();
        let mut saw_partial_answer = false;
        for character in text.chars().take(text.chars().count() - 1) {
            output.delta("progress", &character.to_string()).unwrap();
            let preview = output.provisional();
            if preview != "Preparing response and suggested changes…" {
                assert!("Reading **source**.\nNext step.".starts_with(&preview));
                saw_partial_answer |= preview == "Reading";
            }
            assert!(output.finish().is_err());
        }
        assert!(saw_partial_answer);
        output.delta("progress", "}").unwrap();
        assert_eq!(output.provisional(), "Reading **source**.\nNext step.");
        assert!(output.finish().is_err());
    }

    #[test]
    fn final_answer_streams_without_publishing_or_exposing_json() {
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
        output.delta("final", r#"{"answer":"Rea"#).unwrap();
        assert_eq!(output.provisional(), "Rea");
        assert!(output.finish().is_err());
        output.delta("final", r#"dy","proposal":null}"#).unwrap();
        assert_eq!(output.provisional(), "Ready");
        assert!(output.finish().is_err());
        output.completed(&json!({"id":"final","phase":"final_answer","text":r#"{"answer":"Ready","proposal":null}"#})).unwrap();
        assert_eq!(output.finish().unwrap().answer, "Ready");
        assert!(!output.provisional().contains("proposal"));
        assert!(output.completed(&json!({"id":"other-final","phase":"final_answer","text":r#"{"answer":"Other","proposal":null}"#})).is_err());
        let mut unknown = OutputStream::default();
        unknown.completed(&json!({"id":"unknown","phase":null,"text":r#"{"answer":"Ready","proposal":null}"#})).unwrap();
        assert!(unknown.finish().is_err());
        assert_eq!(
            unknown.provisional(),
            "Preparing response and suggested changes…"
        );
    }

    #[test]
    fn malformed_and_oversized_final_contracts_cannot_become_answers_or_proposals() {
        for text in [
            r#"Just ordinary text"#,
            r#"{"answer":"Ready"}"#,
            r#"{"answer":"Ready","proposal":null,"accept":true}"#,
            r#"{"answer":"","proposal":null}"#,
            r#"{"answer":"Ready","proposal":{"rationale":"x","edits":[]}}"#,
            r#"{"answer":"Ready","proposal":{"rationale":"x","predecessor_id":null,"edits":[{"relative_path":"README.md","expected_revision":"x","after_source":"y","write":true}]}}"#,
        ] {
            assert!(CompletedOutput::parse(text).is_err(), "{text}");
        }
        assert!(
            CompletedOutput::parse(
                &json!({"answer":"x".repeat(ANSWER_LIMIT+1),"proposal":null}).to_string()
            )
            .is_err()
        );
        assert!(CompletedOutput::parse(&" ".repeat(FINAL_LIMIT + 1)).is_err());
    }

    #[test]
    fn staged_command_results_are_digest_bound_and_retained_before_acceptance() {
        let fixture = ProposalFixture::new();
        let app = fixture.app();
        let run = active(&fixture, &app);
        let scratch = fixture
            .root
            .join("state/agent-runs")
            .join(&run.run_id)
            .join("scratch");
        std::fs::create_dir_all(scratch.join("proposals")).unwrap();
        let after = "# Script result\r\nCafé 🚀\r\n";
        std::fs::write(scratch.join("proposals/result.md"), after).unwrap();
        let mut value = json!({"answer":"Ready", "proposal":{"rationale":"Command-produced edit", "predecessor_id":null,
            "edits":[{"relative_path":"README.md", "expected_revision":fixture.edits()[0].expected_revision,
                "staged_file":{"relative_path":"proposals/result.md", "digest":files::digest(after.as_bytes())}}]}});
        for path in [
            "../capture/specification/README.md",
            "/etc/passwd",
            "result.md",
            "proposals/missing.md",
        ] {
            value["proposal"]["edits"][0]["staged_file"]["relative_path"] = json!(path);
            assert!(
                commit(
                    &app.core,
                    &run,
                    &CompletedOutput::parse(&value.to_string()).unwrap()
                )
                .is_err()
            );
        }
        crate::platform::symlink(
            fixture.root.join("spec/README.md"),
            scratch.join("proposals/link.md"),
        )
        .unwrap();
        value["proposal"]["edits"][0]["staged_file"]["relative_path"] = json!("proposals/link.md");
        assert!(
            commit(
                &app.core,
                &run,
                &CompletedOutput::parse(&value.to_string()).unwrap()
            )
            .is_err()
        );
        value["proposal"]["edits"][0]["staged_file"]["relative_path"] =
            json!("proposals/result.md");
        std::fs::write(scratch.join("proposals/result.md"), "changed after digest").unwrap();
        assert!(
            commit(
                &app.core,
                &run,
                &CompletedOutput::parse(&value.to_string()).unwrap()
            )
            .is_err()
        );
        std::fs::write(scratch.join("proposals/result.md"), after).unwrap();
        let output = CompletedOutput::parse(&value.to_string()).unwrap();
        commit(&app.core, &run, &output).unwrap();
        let summary = app.agent_run_proposal(&run.run_id).unwrap().unwrap();
        std::fs::remove_dir_all(scratch).unwrap();
        commit(&app.core, &run, &output).unwrap();
        let proposal = app.read_proposal(&summary.proposal_id).unwrap();
        assert_eq!(proposal.files[0].after_source, after);
        assert!(
            std::fs::read_to_string(fixture.root.join("spec/README.md"))
                .unwrap()
                .contains("Original")
        );
        fixture.accept(&app, &proposal).unwrap();
        assert_eq!(
            std::fs::read_to_string(fixture.root.join("spec/README.md")).unwrap(),
            after
        );
    }

    #[test]
    fn compact_edits_commit_exact_review_and_require_acceptance() {
        let fixture = ProposalFixture::new();
        let app = fixture.app();
        let run = active(&fixture, &app);
        let original = "# Original\r\nCafé 🚀\r\n";
        let mut value = json!({"answer":"Ready", "proposal":{"rationale":"Rename heading", "predecessor_id":null,
            "edits":[{"relative_path":"README.md", "expected_revision":files::digest(original.as_bytes()),
                "replacements":[{"before":"# Original", "after":"# Revised"}]}]}});
        value["proposal"]["edits"][0]["replacements"][0]["before"] = json!("absent");
        let invalid = CompletedOutput::parse(&value.to_string()).unwrap();
        assert!(commit(&app.core, &run, &invalid).is_err());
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
        value["proposal"]["edits"][0]["replacements"][0]["before"] = json!("# Original");
        let output = CompletedOutput::parse(&value.to_string()).unwrap();
        commit(&app.core, &run, &output).unwrap();
        commit(&app.core, &run, &output).unwrap();
        let summary = app.agent_run_proposal(&run.run_id).unwrap().unwrap();
        let proposal = app.read_proposal(&summary.proposal_id).unwrap();
        assert_eq!(proposal.files[0].before_source, original);
        assert_eq!(proposal.files[0].after_source, "# Revised\r\nCafé 🚀\r\n");
        assert_eq!(
            std::fs::read_to_string(fixture.root.join("spec/README.md")).unwrap(),
            original
        );
        fixture.accept(&app, &proposal).unwrap();
        assert_eq!(
            std::fs::read_to_string(fixture.root.join("spec/README.md")).unwrap(),
            proposal.files[0].after_source
        );
        value["proposal"]["edits"][0]["after_source"] = json!("also supplied");
        assert!(CompletedOutput::parse(&value.to_string()).is_err());
    }

    #[test]
    fn final_answer_proposal_and_run_commit_atomically_and_replay_exactly_once() {
        let fixture = ProposalFixture::new();
        let app = fixture.app();
        let run = active(&fixture, &app);
        let output = proposed(&fixture);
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
        let changed = CompletedOutput::parse(
            r#"{"answer":"The exact changes are ready for your review.","proposal":null}"#,
        )
        .unwrap();
        assert!(matches!(
            commit(&app.core, &run, &changed),
            Err(WorkbenchError::Conflict(_))
        ));
    }

    #[test]
    fn invalid_proposal_and_failed_receipt_commit_rollback_answer_and_completed_run() {
        let fixture = ProposalFixture::new();
        let app = fixture.app();
        let run = active(&fixture, &app);
        let mut output = proposed(&fixture);
        output.proposal.as_mut().unwrap().edits[0].expected_revision = "stale-digest".into();
        assert!(matches!(
            commit(&app.core, &run, &output),
            Err(WorkbenchError::Conflict(_))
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
        let output = proposed(&fixture);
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
    fn uncaptured_predecessor_refuses_publication_without_partial_answer() {
        let fixture = ProposalFixture::new();
        let app = fixture.app();
        let run = active(&fixture, &app);
        let mut output = proposed(&fixture);
        output.proposal.as_mut().unwrap().predecessor_id = Some(uuid::Uuid::new_v4().to_string());
        assert!(matches!(
            commit(&app.core, &run, &output),
            Err(WorkbenchError::Conflict(_))
        ));
        assert_eq!(
            app.list_messages(&fixture.conversation_id, 0)
                .unwrap()
                .len(),
            1
        );
        assert_eq!(
            app.agent_run(&run.run_id).unwrap().status,
            AgentRunStatus::Running
        );
    }
    #[test]
    fn capture_rejects_mixed_inventory_then_retries_with_new_output_identity_and_prior_versions() {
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
        let path = fixture.root.join("spec/README.md");
        super::super::capture::AFTER_SOURCE_COPY.with(|hook| {
            *hook.borrow_mut() = Some(Box::new(move || {
                std::fs::write(path, "# Changed during capture\n").unwrap()
            }))
        });
        let state = app.writer().unwrap();
        assert!(matches!(
            super::super::capture::prepare(
                &state,
                &fixture.conversation_id,
                1,
                &run_id,
                &configuration
            ),
            Err(WorkbenchError::Conflict(_))
        ));
        assert!(!fixture.root.join("state/agent-runs").join(&run_id).exists());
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
        assert_eq!(
            std::fs::read_to_string(capture.directory.join("specification/README.md")).unwrap(),
            "# Changed during capture\n"
        );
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
        let configuration = super::super::AgentConfiguration {
            executable_path: "/missing/peer-spec-refinement-test-codex".into(),
            model: crate::agent::ModelRef::codex("fixture"),
            reasoning_effort: "high".into(),
            mcp_servers_enabled: true,
            plugins_enabled: true,
            skills_enabled: true,
            debug_diagnostics: false,
        };
        fixture
            .database()
            .execute(
                "INSERT INTO agent_settings(id,configuration) VALUES(1,?1)",
                [serde_json::to_string(&configuration).unwrap()],
            )
            .unwrap();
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
                assert_eq!(bytes, source.as_bytes());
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
            std::fs::read_to_string(fixture.root.join("spec/README.md")).unwrap(),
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

    #[test]
    fn explicit_refinement_rejects_wrong_predecessor_atomically_and_allows_exact_revision_or_answer_only()
     {
        for answer_only in [false, true] {
            let fixture = ProposalFixture::new();
            let app = fixture.app();
            let selected = fixture.propose(&app);
            let other = fixture.propose(&app);
            let mut run = active(&fixture, &app);
            // This capture intentionally excludes the selected ID from the bounded recent list.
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
            manifest["selected_refinement_proposal_id"] = json!(selected.summary.proposal_id);
            manifest["prior_proposals"] = json!([{"proposal_id":other.summary.proposal_id}]);
            let manifest = manifest.to_string();
            run.capture = super::super::AgentCaptureState::Ready {
                digest: files::digest(manifest.as_bytes()),
            };
            state
                .store
                .connection
                .execute(
                    "UPDATE agent_captures SET manifest=?2,digest=?3 WHERE run_id=?1",
                    params![run.run_id, manifest, run.capture.digest().unwrap()],
                )
                .unwrap();
            persistence::save(&state.store.connection, &run).unwrap();
            drop(state);
            let mut output = proposed(&fixture);
            for predecessor in [None, Some(other.summary.proposal_id)] {
                output.proposal.as_mut().unwrap().predecessor_id = predecessor;
                assert!(matches!(
                    commit(&app.core, &run, &output),
                    Err(WorkbenchError::Conflict(_))
                ));
                let state = app.writer().unwrap();
                assert_eq!(
                    persistence::load(&state.store.connection, &run.run_id)
                        .unwrap()
                        .unwrap()
                        .status,
                    AgentRunStatus::Running
                );
                assert_eq!(
                    state
                        .store
                        .connection
                        .query_row("SELECT COUNT(*) FROM agent_result_receipts", [], |row| row
                            .get::<_, i64>(
                            0
                        ))
                        .unwrap(),
                    0
                );
            }
            if answer_only {
                output.proposal = None;
            } else {
                output.proposal.as_mut().unwrap().predecessor_id =
                    Some(selected.summary.proposal_id.clone());
            }
            commit(&app.core, &run, &output).unwrap();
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
                if answer_only { 2 } else { 3 }
            );
            if !answer_only {
                assert_eq!(
                    app.latest_proposal(&fixture.conversation_id)
                        .unwrap()
                        .unwrap()
                        .predecessor_id
                        .as_deref(),
                    Some(selected.summary.proposal_id.as_str())
                );
            }
            assert_eq!(
                std::fs::read_to_string(fixture.root.join("spec/README.md")).unwrap(),
                selected.files[0].before_source
            );
        }
    }
}

#[cfg(test)]
#[path = "action_tests.rs"]
pub(crate) mod action_tests;

#[cfg(test)]
#[path = "preparation_tests.rs"]
mod preparation_tests;

/// Requires a compatibility disposition only for an explicitly authorized replacement turn.
pub(super) fn reconciliation_schema() -> Value {
    let mut value = schema();
    value["required"]
        .as_array_mut()
        .expect("static schema required list")
        .push(json!("reconciliation_decision"));
    value["properties"]["reconciliation_decision"] =
        json!({"type":"string","enum":["Compatible","NeedsClarification","InsufficientEvidence"]});
    value
}
