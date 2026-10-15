//! What the composer of one discussion offers and why a send is unavailable (REQ-047.1; design §6,
//! "Composer send gating").
//!
//! The native app decided these in `ConversationSession` (`queuesEditingSession`,
//! `blocksNewEditingSubmission`, `isWorkerSubmission`, `composerModeLabel`,
//! `composerSendUnavailableReason`) and `AgentSettings.sendUnavailableReason`. [`Workbench::composer_state`]
//! returns them from the persisted composer choices, the specification's editing state and the
//! cached provider discovery, so every interface gets the same answer and only maps the typed
//! [`SendUnavailableReason`] to text.
//!
//! **Two targets.** A posted discussion is read with [`Workbench::composer_state`]; an unposted
//! chat is read with [`Workbench::composer_state_for_draft`], which applies the same rules to the
//! draft's specification and saved composer mode (an unposted chat has no waiting request and no
//! turn in progress). A reply draft of a posted discussion answers as its discussion.
//!
//! **Project discussions** (SPEC-014 T5). A project discussion has no specification editing
//! state: its turns are never queued (T4b), which is how a Parallel sessions specification admits
//! them, and its provider readiness is read for the project's repository root. Agent mode there
//! proposes a new specification for review (a creation proposal, SPEC-014 T6–T8), so it is
//! offered as in a specification's discussion.
//!
//! **Visibility** (SPEC-018 T7). An unposted discussion of a shared or joined specification
//! offers "Visible to: Everyone / Only me" (`offers_visibility_choice`); a guest's owner-only
//! discussion does not offer agent edits (`agent_mode_unavailable`), which its admission also
//! refuses.
//!
//! **No process starts.** Provider readiness comes from the discovery cache
//! ([`ProviderCache::advertised_models`](super::provider_cache::ProviderCache::advertised_models)
//! for the specification's working directory, which a project-level Codex configuration can make
//! differ, else [`ProviderCache::known_models`](super::provider_cache::ProviderCache::known_models)
//! for the current executable and configuration wherever it was discovered, Settings discovery
//! included). When none is cached the model cannot be judged here, so there is no
//! provider-model reason and the admission, which validates against a discovery it runs itself,
//! decides. Whether a discovery is running or Settings are being saved is interface state the
//! core does not know; the interface shows those itself.
//!
//! **Advice, not authority.** The admission validates the same choice again
//! ([`choice`](super::choice)) and the editing admission refuses a pending mode change
//! (`require_editing_admission`), so a stale state can enable a send that is then refused with
//! the matching typed error, never the other way round.
use super::{
    AgentConfiguration, AgentModel, ClaudeCodeSettings, CodexSettings, ModelRef, ProviderKind,
    choice, persistence,
    providers::codex::executable,
    repository::RepositoryContext,
    scheduling::{EditingMode, options_at},
};
use crate::{
    Workbench, WorkbenchError,
    conversations::{
        AgentModeUnavailableReason, ComposerPreferences, DiscussionAudience,
        DiscussionComposerMode, DiscussionOwner, DiscussionVisibility,
    },
};
use rusqlite::{Connection, OptionalExtension};
use serde::Serialize;
use std::path::Path;

/// What the editing composer mode does with a submission: it starts an agent turn, or hands the
/// draft to the specification's worker ("Submit work").
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub enum EditingAction {
    Agent,
    SubmitWork,
}

/// The model and reasoning effort the composer's next submission would use: the discussion's saved
/// choice, else (for a Single worker submission) the worker override, else the Settings defaults.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct ComposerSelection {
    pub model: ModelRef,
    pub reasoning_effort: String,
}

/// Why the composer cannot send now. Interfaces map each reason to text and, where it applies, to
/// the action that resolves it; none is a transient interface state.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub enum SendUnavailableReason {
    /// No default model was saved: choose one in Settings.
    ProviderNotConfigured,
    /// The configured executable cannot be used (it is missing, not absolute or unsupported here).
    ProviderUnavailable { detail: String },
    /// The selection names no model.
    ModelMissing,
    /// The selected model is not among the models its provider advertises. `model` is the
    /// provider's model identifier.
    ModelNotAdvertised { model: String },
    /// The model does not support the selected reasoning effort. `model` is the provider's model
    /// identifier.
    EffortUnsupported { model: String, effort: String },
    /// The specification's selected editing mode is not effective yet and this discussion has no
    /// waiting request to update; finish or resolve existing editing work first. Ask remains
    /// available.
    ModeChangePending { selected_mode: EditingMode },
}

/// The composer of one discussion: its next submission and whether it can be sent.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct ComposerState {
    /// The persisted composer mode, which the question below assumes.
    pub mode: DiscussionComposerMode,
    /// What the editing mode is called and does: "Agent" in Parallel and Sequential specifications,
    /// "Submit work" when the selected mode is Single worker.
    pub editing_action: EditingAction,
    /// An Agent submission is queued rather than started: the composer is in Agent mode and the
    /// specification's effective mode is Sequential or Single worker.
    pub next_submission_queued: bool,
    /// This discussion's waiting request in the ordered queue, which the next queued submission
    /// updates in place without changing its position.
    pub waiting_job_id: Option<String>,
    /// The choice the next submission would use; absent while no provider is configured.
    pub selection: Option<ComposerSelection>,
    pub send_unavailable: Option<SendUnavailableReason>,
    /// Why the composer does not offer Agent mode (Edit), or `None` when it does. A
    /// specification's discussion proposes edits and a project's proposes a new specification
    /// (SPEC-014 T8); a guest's owner-only discussion offers Ask only (SPEC-018 REQ-116.5).
    /// Interfaces read the offer from the core rather than assume it.
    pub agent_mode_unavailable: Option<AgentModeUnavailableReason>,
    /// Starting this discussion offers "Visible to: Everyone / Only me": an unposted discussion
    /// of a specification that is shared now or joined (SPEC-018 REQ-116.1, .6). The draft holds
    /// the choice ([`Workbench::set_draft_visibility`]).
    pub offers_visibility_choice: bool,
    /// Who reads the discussion besides you ([`Workbench::audience`]): decides the tag a new
    /// message starts with, whether a stale tag is flagged and whether typing is reported.
    pub audience: DiscussionAudience,
    /// The discussion's turn in progress that a sent Ask or Agent message waits for as a
    /// follow-up and Steer now reaches (SPEC-016 D22): its own run, or the Single worker's run of
    /// the job it queued; `None` when none runs.
    pub turn_run_id: Option<String>,
}

/// What the cached provider facts say about a configured provider.
#[derive(Clone, Debug)]
pub(super) enum Readiness {
    /// The executable cannot be used.
    Unavailable(String),
    /// The executable is usable but no discovery for it is cached: the models are not known, so
    /// only the selection itself can be judged.
    Undiscovered,
    Discovered(Vec<AgentModel>),
}

/// The saved provider settings and the readiness of every registered provider, so a selection
/// of any provider is judged by its own provider (D22).
#[derive(Clone, Debug)]
pub(super) enum Provider {
    /// Every provider is turned off in Settings (SPEC-010 E14); nothing can send until one is on.
    NoneEnabled,
    NotConfigured,
    Configured {
        configuration: AgentConfiguration,
        readiness: Vec<(ProviderKind, Readiness)>,
    },
}

/// Everything the composer rules read, gathered without the writer.
#[derive(Clone, Debug)]
pub(super) struct ComposerFacts {
    pub preferences: ComposerPreferences,
    pub selected_mode: EditingMode,
    pub effective_mode: EditingMode,
    pub worker_override: Option<(ModelRef, String)>,
    pub waiting_job_id: Option<String>,
    /// The discussion's turn in progress ([`super::DISCUSSION_TURN`]).
    pub turn_run_id: Option<String>,
    pub provider: Provider,
    pub agent_mode_unavailable: Option<AgentModeUnavailableReason>,
    pub offers_visibility_choice: bool,
    pub audience: DiscussionAudience,
}

/// Applies the composer rules. A pure function of the gathered facts.
pub(super) fn compose(facts: &ComposerFacts) -> ComposerState {
    let mode = facts.preferences.mode;
    let agent = mode == DiscussionComposerMode::Agent;
    let queues = (agent && facts.effective_mode != EditingMode::ParallelSessions)
        || (mode == DiscussionComposerMode::Ask
            && facts.effective_mode == EditingMode::SingleWorker);
    let submits_work = facts.selected_mode == EditingMode::SingleWorker;
    let mode_change_pending = facts.selected_mode != facts.effective_mode;
    let is_worker_submission = (agent || mode == DiscussionComposerMode::Ask)
        && facts.effective_mode == EditingMode::SingleWorker;
    let selection = match &facts.provider {
        Provider::NoneEnabled | Provider::NotConfigured => None,
        Provider::Configured { configuration, .. } => {
            let worker = is_worker_submission
                .then_some(facts.worker_override.as_ref())
                .flatten()
                .map(|(model, effort)| (model, effort.as_str()));
            let (model, reasoning_effort) = choice::select_model(
                None,
                facts.preferences.model.as_ref(),
                worker,
                configuration,
            );
            Some(ComposerSelection {
                model,
                reasoning_effort,
            })
        }
    };
    // An Ask or Agent message for the discussion's turn in progress is its follow-up in every
    // editing mode (SPEC-016 D22, DD-13a): it waits for the turn or steers it, so it needs no new
    // admission now; its delivery is admitted, and refused with the reason, when the turn ends.
    let follows_turn = facts.turn_run_id.is_some();
    let send_unavailable = if mode == DiscussionComposerMode::Comment || follows_turn {
        None
    } else if agent
        && mode_change_pending
        && facts.waiting_job_id.is_none()
        && facts.effective_mode != EditingMode::SingleWorker
    {
        Some(SendUnavailableReason::ModeChangePending {
            selected_mode: facts.selected_mode,
        })
    } else {
        provider_reason(&facts.provider, selection.as_ref())
    };
    ComposerState {
        mode,
        editing_action: if submits_work {
            EditingAction::SubmitWork
        } else {
            EditingAction::Agent
        },
        next_submission_queued: queues,
        waiting_job_id: facts.waiting_job_id.clone(),
        selection,
        send_unavailable,
        agent_mode_unavailable: facts.agent_mode_unavailable,
        offers_visibility_choice: facts.offers_visibility_choice,
        audience: facts.audience,
        turn_run_id: facts.turn_run_id.clone(),
    }
}

fn provider_reason(
    provider: &Provider,
    selection: Option<&ComposerSelection>,
) -> Option<SendUnavailableReason> {
    if matches!(provider, Provider::NoneEnabled) {
        return Some(SendUnavailableReason::ProviderUnavailable {
            detail: "No agent provider is turned on. Turn on Codex or Claude Code in Settings."
                .into(),
        });
    }
    let (Provider::Configured { readiness, .. }, Some(selection)) = (provider, selection) else {
        return Some(SendUnavailableReason::ProviderNotConfigured);
    };
    let Some((_, readiness)) = readiness
        .iter()
        .find(|(kind, _)| *kind == selection.model.provider)
    else {
        return Some(SendUnavailableReason::ProviderNotConfigured);
    };
    let models = match readiness {
        Readiness::Unavailable(detail) => {
            return Some(SendUnavailableReason::ProviderUnavailable {
                detail: detail.clone(),
            });
        }
        Readiness::Undiscovered => None,
        Readiness::Discovered(models) => Some(models),
    };
    if selection.model.model_id.is_empty() {
        return Some(SendUnavailableReason::ModelMissing);
    }
    let models = models?;
    let Some(model) = models.iter().find(|model| model.is(&selection.model)) else {
        return Some(SendUnavailableReason::ModelNotAdvertised {
            model: selection.model.model_id.clone(),
        });
    };
    if !model
        .reasoning_efforts
        .contains(&selection.reasoning_effort)
    {
        return Some(SendUnavailableReason::EffortUnsupported {
            model: selection.model.model_id.clone(),
            effort: selection.reasoning_effort.clone(),
        });
    }
    None
}

/// The rows the composer rules read, in one consistent read.
struct Rows {
    owner: DiscussionOwner,
    preferences: ComposerPreferences,
    selected_mode: EditingMode,
    effective_mode: EditingMode,
    worker_override: Option<(ModelRef, String)>,
    waiting_job_id: Option<String>,
    turn_run_id: Option<String>,
    agent_mode_unavailable: Option<AgentModeUnavailableReason>,
    offers_visibility_choice: bool,
    audience: DiscussionAudience,
}

/// The discussion-specific facts both targets read around their owner's editing state.
struct DiscussionFacts {
    preferences: ComposerPreferences,
    visibility: DiscussionVisibility,
    waiting_job_id: Option<String>,
    turn_run_id: Option<String>,
    offers_visibility_choice: bool,
    audience: DiscussionAudience,
}

/// Reads a posted discussion's rows. A posted discussion's visibility is fixed, so it offers no
/// visibility choice.
fn read_conversation_rows(
    workbench: &Workbench,
    connection: &Connection,
    conversation_id: &str,
) -> Result<Rows, WorkbenchError> {
    let conversation = crate::conversations::required_conversation(connection, conversation_id)?;
    let waiting_job_id = connection
        .query_row(
            "SELECT id FROM editing_jobs WHERE conversation_id=?1 AND state='Queued'
             AND mode!='ParallelSessions' ORDER BY ordinal LIMIT 1",
            [conversation_id],
            |row| row.get(0),
        )
        .optional()?;
    read_rows(
        connection,
        conversation.owner()?,
        DiscussionFacts {
            preferences: crate::conversations::preferences::for_conversation(
                connection,
                conversation_id,
            )?,
            visibility: conversation.visibility,
            waiting_job_id,
            turn_run_id: super::discussion_turn_id(connection, conversation_id)?,
            offers_visibility_choice: false,
            audience: workbench.audience(
                connection,
                conversation.specification_id.as_deref(),
                conversation.visibility,
            )?,
        },
    )
}

/// The rows shared by both targets: the owner's editing state around the given
/// discussion-specific facts. A project has no editing state: its turns are admitted directly,
/// as in Parallel sessions, and it has no worker override.
fn read_rows(
    connection: &Connection,
    owner: DiscussionOwner,
    discussion: DiscussionFacts,
) -> Result<Rows, WorkbenchError> {
    let DiscussionFacts {
        preferences,
        visibility,
        waiting_job_id,
        turn_run_id,
        offers_visibility_choice,
        audience,
    } = discussion;
    let specification_id = match &owner {
        DiscussionOwner::Specification { specification_id } => specification_id.clone(),
        DiscussionOwner::Project { .. } => {
            return Ok(Rows {
                owner,
                preferences,
                selected_mode: EditingMode::ParallelSessions,
                effective_mode: EditingMode::ParallelSessions,
                worker_override: None,
                waiting_job_id,
                turn_run_id,
                agent_mode_unavailable: None,
                offers_visibility_choice,
                audience,
            });
        }
    };
    let specification_id = specification_id.as_str();
    let (selected, effective): (String, String) = connection.query_row(
        "SELECT selected_mode,effective_mode FROM editing_specs WHERE specification_id=?1",
        [specification_id],
        |row| Ok((row.get(0)?, row.get(1)?)),
    )?;
    let decode = |value: String| -> Result<EditingMode, WorkbenchError> {
        Ok(serde_json::from_value(serde_json::Value::String(value))?)
    };
    let options = options_at(connection, Some(specification_id))?.0;
    Ok(Rows {
        owner,
        preferences,
        selected_mode: decode(selected)?,
        effective_mode: decode(effective)?,
        worker_override: options.worker_model.zip(options.worker_reasoning),
        waiting_job_id,
        turn_run_id,
        agent_mode_unavailable: crate::conversations::agent_mode_unavailable(
            connection,
            Some(specification_id),
            visibility,
        )?,
        offers_visibility_choice,
        audience,
    })
}

impl Workbench {
    /// Reads the composer of one discussion: its persisted mode, whether an Agent submission would
    /// be queued, what the editing action is called, the choice a send would use and, when a send
    /// is not possible, why.
    ///
    /// Reads the read pool, the saved provider settings and the discovery cache. It never starts
    /// a provider process or a discovery, never writes and never takes the writer.
    ///
    /// # Errors
    ///
    /// [`WorkbenchError::InvalidInput`] for an unknown conversation, and the errors of reading
    /// the saved provider settings or resolving the specification's working directory.
    pub fn composer_state(&self, conversation_id: &str) -> Result<ComposerState, WorkbenchError> {
        let rows = {
            let reads = self.core.reads()?;
            let transaction = reads.unchecked_transaction()?;
            read_conversation_rows(self, &transaction, conversation_id)?
        };
        self.compose_rows(rows)
    }

    /// Reads the composer of an unposted chat draft, with the same rules as
    /// [`Self::composer_state`]: the draft's saved composer mode and choice, and its
    /// specification's editing state and provider readiness. An unposted chat has no waiting
    /// request and no turn in progress. A reply draft of a posted discussion answers as that
    /// discussion.
    ///
    /// Reads the draft (which may live only in the writer's transient state, so this takes the
    /// writer briefly), then the read pool, the saved provider settings and the discovery cache.
    /// It never starts a provider process or a discovery and never writes.
    ///
    /// # Errors
    ///
    /// [`WorkbenchError::InvalidInput`] for an unknown or deleted draft, and the errors of reading
    /// the saved provider settings or resolving the specification's working directory.
    pub fn composer_state_for_draft(
        &self,
        draft_id: &str,
    ) -> Result<ComposerState, WorkbenchError> {
        let draft = self.read_draft(draft_id)?;
        if let Some(conversation_id) = &draft.conversation_id {
            return self.composer_state(conversation_id);
        }
        let owner = draft.owner()?;
        let rows = {
            let reads = self.core.reads()?;
            let transaction = reads.unchecked_transaction()?;
            let facts = DiscussionFacts {
                offers_visibility_choice: self.offers_visibility_choice(&transaction, &draft)?,
                audience: self.audience(
                    &transaction,
                    draft.specification_id.as_deref(),
                    draft.visibility,
                )?,
                preferences: draft.composer_preferences,
                visibility: draft.visibility,
                waiting_job_id: None,
                turn_run_id: None,
            };
            read_rows(&transaction, owner, facts)?
        };
        self.compose_rows(rows)
    }

    fn compose_rows(&self, rows: Rows) -> Result<ComposerState, WorkbenchError> {
        let provider = self.provider_facts(&rows.owner)?;
        Ok(compose(&ComposerFacts {
            preferences: rows.preferences,
            selected_mode: rows.selected_mode,
            effective_mode: rows.effective_mode,
            worker_override: rows.worker_override,
            waiting_job_id: rows.waiting_job_id,
            turn_run_id: rows.turn_run_id,
            provider,
            agent_mode_unavailable: rows.agent_mode_unavailable,
            offers_visibility_choice: rows.offers_visibility_choice,
            audience: rows.audience,
        }))
    }

    /// The saved provider settings and what is known of every registered provider.
    fn provider_facts(&self, owner: &DiscussionOwner) -> Result<Provider, WorkbenchError> {
        let settings = persistence::saved_settings_at(self.core.directory(), || self.core.reads())?;
        if !settings.codex.enabled && !settings.claude.enabled {
            return Ok(Provider::NoneEnabled);
        }
        let Some(saved) = settings.configuration else {
            return Ok(Provider::NotConfigured);
        };
        let (configuration, unresolved) = resolve_for_composer(saved.clone(), |saved| {
            persistence::resolved(saved, &settings.codex)
        })?;
        let readiness = ProviderKind::all()
            .iter()
            .map(|&kind| {
                Ok((
                    kind,
                    match (kind, &unresolved) {
                        (ProviderKind::Codex, Some(detail)) if settings.codex.enabled => {
                            Readiness::Unavailable(detail.clone())
                        }
                        _ => self.readiness(
                            kind,
                            &configuration,
                            &settings.codex,
                            &settings.claude,
                            owner,
                        )?,
                    },
                ))
            })
            .collect::<Result<_, WorkbenchError>>()?;
        Ok(Provider::Configured {
            configuration,
            readiness,
        })
    }

    /// What is known of `provider` without starting it. For Codex: the discovery from the owner's
    /// working directory (the specification's folder, or a project's repository root), which is
    /// what its admission validates against (a project-level Codex configuration can change the
    /// models), else any discovery for the same executable and configuration. For Claude Code:
    /// its allowlist while it is turned on; installation and sign-in are checked when a turn
    /// starts, because checking them here would start a process.
    fn readiness(
        &self,
        provider: ProviderKind,
        configuration: &AgentConfiguration,
        codex: &CodexSettings,
        claude: &ClaudeCodeSettings,
        owner: &DiscussionOwner,
    ) -> Result<Readiness, WorkbenchError> {
        match provider {
            ProviderKind::Codex if !codex.enabled => Ok(Readiness::Unavailable(
                "Codex is turned off. Turn it on in Settings, or choose another model.".into(),
            )),
            ProviderKind::Codex => {
                match executable::verify_binary(Path::new(&configuration.executable_path)) {
                    Err(WorkbenchError::Unavailable(detail)) => Ok(Readiness::Unavailable(detail)),
                    Err(error) => Err(error),
                    Ok(()) => {
                        let cache = self.core.provider_cache();
                        let working_directory =
                            RepositoryContext::resolve_owner(&self.core, owner)?.working_directory;
                        Ok(
                            match cache
                                .advertised_models(configuration, &working_directory)
                                .or_else(|| cache.known_models(configuration))
                            {
                                Some(models) => Readiness::Discovered(models),
                                None => Readiness::Undiscovered,
                            },
                        )
                    }
                }
            }
            ProviderKind::ClaudeCode if claude.enabled => Ok(Readiness::Discovered(
                super::providers::claude::models::models(),
            )),
            ProviderKind::ClaudeCode => Ok(Readiness::Unavailable(
                "Claude Code is turned off. Turn it on in Settings, or choose another model."
                    .into(),
            )),
            #[cfg(test)]
            ProviderKind::Fake => Ok(Readiness::Discovered(super::providers::fake::models())),
        }
    }
}

/// The configuration the composer judges: `saved` with its executable resolved by `resolve`.
/// A saved path that cannot be resolved keeps the saved configuration and returns the typed
/// reason, which the composer shows as Codex being unavailable instead of failing.
fn resolve_for_composer(
    saved: AgentConfiguration,
    resolve: impl FnOnce(AgentConfiguration) -> Result<AgentConfiguration, WorkbenchError>,
) -> Result<(AgentConfiguration, Option<String>), WorkbenchError> {
    match resolve(saved.clone()) {
        Ok(resolved) => Ok((resolved, None)),
        Err(WorkbenchError::Unavailable(detail)) => Ok((saved, Some(detail))),
        Err(error) => Err(error),
    }
}

#[cfg(test)]
mod tests;
