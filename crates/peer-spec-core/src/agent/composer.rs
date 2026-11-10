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
//! draft's specification and saved recipient (an unposted chat has no waiting request and no
//! turn in progress). A reply draft of a posted discussion answers as its discussion.
//!
//! **Project discussions**. A project discussion has no specification editing
//! state: its turns are never queued (T4b), which is how a Parallel sessions specification admits
//! them, and its provider readiness is read for the project's repository root. Agent mode there
//! changes its selected project directly and is offered as in a specification's discussion.
//!
//! **Visibility** (SPEC-018 T7). An unposted discussion of a shared or joined specification
//! offers "Visible to: Everyone / Only me" (`offers_visibility_choice`); a guest's owner-only
//! discussion does not offer agent edits (`agent_mode_unavailable`), which its admission also
//! refuses.
//!
//! **To** (SPEC-020 D1, D10, REQ-128.5). The state names every other person's agent the composer
//! can offer, with why it cannot take a message now ([`RecipientUnavailable`]: not one of the
//! discussion's people, its owner offline in presence, or not brought in). An empty composer
//! whose saved To is such an agent answers with your agent and the reason (`to_notice`), so
//! opening a discussion never points at an agent out of reach; a written message keeps To and is
//! refused with the reason (`to_unavailable`).
//!
//! **`/compact`.** What the command does now comes from Compact now's own rules
//! ([`compaction::command`]), so the composer and [`Workbench::compact_agent_context`] agree.
//!
//! **No process starts.** Provider readiness comes from the discovery caches (Claude Code's
//! [`ClaudeModelCache::known`](super::ClaudeModelCache::known); for Codex
//! [`ProviderCache::advertised_models`](super::provider_cache::ProviderCache::advertised_models)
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
    Access, AgentConfiguration, AgentMode, AgentModel, ClaudeCodeSettings, CodexSettings,
    CompactCommand, CompactUnavailableReason, InputSupport, ModelRef, ProviderKind,
    SpecificationChanges, choice, compaction, persistence,
    providers::codex::executable,
    repository::RepositoryContext,
    requests::{PersonAgent, RecipientUnavailable, agent_unavailable},
    scheduling::{EditingMode, options_at},
};
use crate::{
    Workbench, WorkbenchError,
    conversations::{
        AgentModeUnavailableReason, ComposerPreferences, ComposerRecipient, DiscussionAudience,
        DiscussionOwner, DiscussionVisibility,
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

/// Why the specification changes cannot be chosen at full access
/// ([`ComposerState::specification_changes_locked`]).
const FULL_ACCESS_APPLIES_DIRECTLY: &str = "Full access applies changes directly";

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
    /// The discussion's own mode is one its model's provider does not offer (auto review on
    /// OpenCode); `detail` names the choice to make. The admission refuses it the same way.
    ModeUnavailable { detail: String },
    /// The specification's selected editing mode is not effective yet and this discussion has no
    /// waiting request to update; finish or resolve existing editing work first. Ask remains
    /// available.
    ModeChangePending { selected_mode: EditingMode },
}

/// The composer of one discussion: its next submission and whether it can be sent.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct ComposerState {
    /// Who the next message goes to, which the answers below assume: the persisted To choice,
    /// or your agent when an empty composer's To cannot take a message (`to_notice`). Only your
    /// own agent runs here: Chat and another person's agent post without a run.
    pub to: ComposerRecipient,
    /// Why the persisted To (another person's agent) was answered with your agent (D10).
    pub to_notice: Option<RecipientUnavailable>,
    /// Why To cannot take the written message now; Send is refused with it (REQ-128.5).
    pub to_unavailable: Option<RecipientUnavailable>,
    /// Every other person's agent the To menu and `@` offer in a shared discussion: the people
    /// who wrote in it and a joined specification's members, each once.
    pub agents: Vec<PersonAgent>,
    /// What the editing mode is called and does: "Agent" in Parallel and Sequential specifications,
    /// "Submit work" when the selected mode is Single worker.
    pub editing_action: EditingAction,
    /// A message to your agent is queued rather than started: the specification's effective mode
    /// is Sequential or Single worker.
    pub next_submission_queued: bool,
    /// This discussion's waiting request in the ordered queue, which the next queued submission
    /// updates in place without changing its position.
    pub waiting_job_id: Option<String>,
    /// The choice the next submission would use; absent while no provider is configured.
    pub selection: Option<ComposerSelection>,
    /// The mode the next turn runs in: the discussion's own ([`Self::mode_overridden`]), else the
    /// default of the selected model's provider (Ask while no provider is selected).
    pub mode: AgentMode,
    /// The discussion chose its own mode; "Use default" resets it.
    pub mode_overridden: bool,
    /// Why the selected model's provider does not offer auto review, or `None` when it does or no
    /// provider is selected.
    pub auto_review_unavailable: Option<String>,
    /// What the next turn does with its changes of the specification: the discussion's own
    /// choice, else the default, and always applied directly at full access. `None` where no
    /// specification is involved (a project's discussion and the Home composer), whose turns
    /// change their project directly.
    pub specification_changes: Option<SpecificationChanges>,
    /// The discussion chose its own specification changes; "Use default" resets it. Always
    /// `false` where [`Self::specification_changes`] is `None`.
    pub specification_changes_overridden: bool,
    /// Why the specification changes cannot be chosen now (the mode is full access, which
    /// applies them directly); `None` when they can, or where [`Self::specification_changes`] is
    /// `None`.
    pub specification_changes_locked: Option<String>,
    /// The discussion allows commands where no sandbox confines them, which the Access menu
    /// shows as a checked row ([`ComposerPreferences::commands_allowed`]).
    pub commands_allowed: bool,
    /// A separate screenshot grant for this chat, which the Access menu may revoke.
    pub app_screenshots_allowed: bool,
    pub send_unavailable: Option<SendUnavailableReason>,
    /// Why the composer does not offer Agent mode (Edit), or `None` when it does. A
    /// specification's discussion proposes edits and a project's changes its project directly
    /// (SPEC-014 T8); a guest's owner-only discussion offers Ask only (SPEC-018 REQ-116.5).
    /// Interfaces read the offer from the core rather than assume it.
    pub agent_mode_unavailable: Option<AgentModeUnavailableReason>,
    /// Why this discussion takes no attachments ([`crate::attachments::unavailable`]), or `None`
    /// when it does; the paperclip is disabled ahead of the refusal by
    /// [`Workbench::add_draft_attachment`].
    pub attachments_unavailable: Option<crate::attachments::AttachmentsUnavailableReason>,
    /// Starting this discussion offers "Visible to: Everyone / Only me": an unposted discussion
    /// of a specification that is shared now or joined (SPEC-018 REQ-116.1, .6). The draft holds
    /// the choice ([`Workbench::set_draft_visibility`]).
    pub offers_visibility_choice: bool,
    /// Who reads the discussion besides you ([`Workbench::audience`]): decides the recipient a new
    /// discussion starts with, whether Chat is called "Note" and whether typing is reported.
    pub audience: DiscussionAudience,
    /// The discussion's turn in progress that a message to your agent waits for as a
    /// follow-up and Steer now reaches (SPEC-016 D22): its own run, or the Single worker's run of
    /// the job it queued; `None` when none runs.
    pub turn_run_id: Option<String>,
    /// A stop was requested for [`Self::turn_run_id`] and the turn has not settled yet: the
    /// composer shows it as stopping until the run ends. Always `false` without a turn.
    pub stop_requested: bool,
    /// The discussion's ask beside its turn in progress (`agent::asks`), with its question and
    /// whether it is stopping; `None` when none runs.
    pub ask: Option<super::AskInProgress>,
    /// [`Self::turn_run_id`] answers only (an ask that is the discussion's turn): a new ask
    /// waits for it or steers it, instead of running beside it. Always `false` without a turn.
    pub turn_answers_only: bool,
    /// The next submission goes to your agent and runs Claude Code with commands on and no
    /// command sandbox on this OS (SPEC-026 D9): its commands can change anything the user can, so the composer says so
    /// before sending.
    pub unsandboxed_commands: bool,
    /// Whether the selected model can look at an image, for Send while an image is pending.
    /// `Unknown` while no provider is selected and until the selected provider's models are
    /// discovered, which the core cannot start from here.
    pub image_input: InputSupport,
    /// What `/compact` does now ([`Workbench::compact_agent_context`]): it compacts your agent's
    /// context, in One session it sets "Compact before next request", or why it cannot be sent.
    pub compact_command: CompactCommand,
    /// Send is offered with an empty field: only a design's selection dialog
    /// ([`Workbench::design_composer_state`]) while a selection is open (Polish, SPEC-024 D32) or
    /// the design draft has places. Send stays unavailable for `send_unavailable`.
    pub send_without_text: bool,
}

/// The composer of a design's selection dialog (SPEC-024 design §8, §24): the design, the
/// dialog's inline draft once it has one, and whether a selection is open in it.
///
/// On the interface wire every field is required and unknown fields are refused.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, serde::Deserialize)]
#[serde(deny_unknown_fields)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct DesignComposerRequest {
    pub specification_id: String,
    /// The design or canvas, relative to the specification.
    pub relative_path: String,
    /// The dialog's inline draft; `None` while its field has never held text.
    #[serde(deserialize_with = "crate::wire::required_option")]
    #[cfg_attr(feature = "specta", specta(type = Option<String>))]
    pub discussion_draft_id: Option<String>,
    pub selection_open: bool,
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
    /// The saved provider settings, whose defaults a discussion without its own mode or
    /// specification changes follows.
    pub settings: persistence::ProviderSettings,
    /// The discussion belongs to a specification, the only place specification changes mean
    /// anything.
    pub specification_scoped: bool,
    pub selected_mode: EditingMode,
    pub effective_mode: EditingMode,
    pub worker_override: Option<(ModelRef, String)>,
    pub waiting_job_id: Option<String>,
    /// The discussion's turn in progress ([`super::DISCUSSION_TURN`]).
    pub turn_run_id: Option<String>,
    /// A stop was requested for that turn ([`ComposerState::stop_requested`]).
    pub stop_requested: bool,
    /// [`ComposerState::ask`].
    pub ask: Option<super::AskInProgress>,
    /// [`ComposerState::turn_answers_only`].
    pub turn_answers_only: bool,
    pub provider: Provider,
    pub agent_mode_unavailable: Option<AgentModeUnavailableReason>,
    pub attachments_unavailable: Option<crate::attachments::AttachmentsUnavailableReason>,
    pub offers_visibility_choice: bool,
    pub audience: DiscussionAudience,
    /// The draft holds no text.
    pub draft_empty: bool,
    pub agents: Vec<PersonAgent>,
    /// Why the persisted To cannot take a message now.
    pub to_unavailable: Option<RecipientUnavailable>,
    /// This OS has no command sandbox for Claude Code's commands.
    pub unsandboxed_claude_commands: bool,
    /// The latest settled provider discovery ([`Workbench::discovered_models`]). It is where the
    /// models of a provider the core keeps no discovery cache for (OpenCode) are known from.
    pub discovered: Vec<AgentModel>,
    /// [`ComposerState::compact_command`].
    pub compact_command: CompactCommand,
}

/// Applies the composer rules. A pure function of the gathered facts.
pub(super) fn compose(facts: &ComposerFacts) -> ComposerState {
    // D10: an empty composer never points at an agent out of reach; a written message keeps To.
    let (to, to_notice, to_unavailable) = match &facts.to_unavailable {
        Some(reason) if facts.draft_empty => {
            (ComposerRecipient::OwnAgent, Some(reason.clone()), None)
        }
        reason => (facts.preferences.to.clone(), None, reason.clone()),
    };
    // Only your own agent runs on this device; Chat and another person's agent only post.
    let agent = to == ComposerRecipient::OwnAgent;
    let queues = agent && facts.effective_mode != EditingMode::ParallelSessions;
    let submits_work = facts.selected_mode == EditingMode::SingleWorker;
    let mode_change_pending = facts.selected_mode != facts.effective_mode;
    let is_worker_submission = agent && facts.effective_mode == EditingMode::SingleWorker;
    let selection = match &facts.provider {
        Provider::NoneEnabled | Provider::NotConfigured => None,
        Provider::Configured {
            configuration,
            readiness,
        } => {
            let worker = is_worker_submission
                .then_some(facts.worker_override.as_ref())
                .flatten()
                .map(|(model, effort)| (model, effort.as_str()));
            let (model, mut reasoning_effort) = choice::select_model(
                None,
                facts.preferences.model.as_ref(),
                worker,
                configuration,
            );
            // The admission replaces a level the model no longer offers; show what it will use.
            if let Some((_, Readiness::Discovered(models))) =
                readiness.iter().find(|(kind, _)| *kind == model.provider)
            {
                reasoning_effort = choice::offered_effort(&model, reasoning_effort, models);
            }
            Some(ComposerSelection {
                model,
                reasoning_effort,
            })
        }
    };
    // A message to your agent during the discussion's turn in progress is its follow-up in every
    // editing mode (SPEC-016 D22, DD-13a): it waits for the turn or steers it, so it needs no new
    // admission now; its delivery is admitted, and refused with the reason, when the turn ends.
    let follows_turn = facts.turn_run_id.is_some();
    let selected_provider = selection.as_ref().map(|selection| selection.model.provider);
    // The access the next turn's admission resolves; without a selected provider (nothing can be
    // sent) the mode is the discussion's own or Ask.
    let access = match selected_provider {
        Some(provider) => facts.settings.resolved(&facts.preferences, provider),
        None => Access::new(
            facts.preferences.mode.unwrap_or(AgentMode::Ask),
            facts
                .preferences
                .specification_changes
                .unwrap_or(facts.settings.specification_changes),
        ),
    };
    let specification_changes = facts
        .specification_scoped
        .then(|| access.specification_changes());
    let send_unavailable = if !agent || follows_turn {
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
        provider_reason(&facts.provider, selection.as_ref()).or_else(|| {
            selected_provider
                .and_then(|provider| provider.mode_unavailable(access.mode()))
                .map(|detail| SendUnavailableReason::ModeUnavailable { detail })
        })
    };
    let image_input = selection
        .as_ref()
        .map_or(InputSupport::Unknown, |selection| {
            selected_image_input(&facts.provider, &selection.model, &facts.discovered)
        });
    ComposerState {
        image_input,
        to,
        to_notice,
        to_unavailable,
        agents: facts.agents.clone(),
        editing_action: if submits_work {
            EditingAction::SubmitWork
        } else {
            EditingAction::Agent
        },
        next_submission_queued: queues,
        waiting_job_id: facts.waiting_job_id.clone(),
        send_unavailable,
        agent_mode_unavailable: facts.agent_mode_unavailable,
        attachments_unavailable: facts.attachments_unavailable,
        offers_visibility_choice: facts.offers_visibility_choice,
        audience: facts.audience,
        turn_run_id: facts.turn_run_id.clone(),
        stop_requested: facts.stop_requested,
        ask: facts.ask.clone(),
        turn_answers_only: facts.turn_answers_only,
        compact_command: facts.compact_command,
        send_without_text: false,
        unsandboxed_commands: agent
            && selection
                .as_ref()
                .is_some_and(|selection| match selection.model.provider {
                    ProviderKind::ClaudeCode => facts.unsandboxed_claude_commands,
                    ProviderKind::OpenCode => true,
                    _ => false,
                }),
        selection,
        mode: access.mode(),
        mode_overridden: facts.preferences.mode.is_some(),
        auto_review_unavailable: selected_provider
            .and_then(|provider| provider.mode_unavailable(AgentMode::AutoReview)),
        specification_changes,
        specification_changes_overridden: specification_changes.is_some()
            && facts.preferences.specification_changes.is_some(),
        specification_changes_locked: (specification_changes.is_some() && access.is_full())
            .then(|| FULL_ACCESS_APPLIES_DIRECTLY.to_owned()),
        commands_allowed: facts.preferences.commands_allowed,
        app_screenshots_allowed: facts.preferences.app_screenshots_allowed,
    }
}

/// Whether the discovery says `model` takes images: its provider's cached discovery, else the
/// latest settled one (`discovered`).
fn selected_image_input(
    provider: &Provider,
    model: &ModelRef,
    discovered: &[AgentModel],
) -> InputSupport {
    let Provider::Configured { readiness, .. } = provider else {
        return InputSupport::Unknown;
    };
    let listed = match readiness.iter().find(|(kind, _)| *kind == model.provider) {
        Some((_, Readiness::Discovered(models))) => models.as_slice(),
        Some((_, Readiness::Undiscovered)) => discovered,
        Some((_, Readiness::Unavailable(_))) | None => return InputSupport::Unknown,
    };
    listed
        .iter()
        .find(|candidate| candidate.is(model))
        .map_or(InputSupport::Unknown, |candidate| candidate.image_input)
}

fn provider_reason(
    provider: &Provider,
    selection: Option<&ComposerSelection>,
) -> Option<SendUnavailableReason> {
    if matches!(provider, Provider::NoneEnabled) {
        return Some(SendUnavailableReason::ProviderUnavailable {
            detail: "No agent provider is turned on. Turn on a provider in Settings.".into(),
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
    /// The posted discussion; `None` for an unposted one.
    conversation_id: Option<String>,
    draft_empty: bool,
    preferences: ComposerPreferences,
    selected_mode: EditingMode,
    effective_mode: EditingMode,
    worker_override: Option<(ModelRef, String)>,
    waiting_job_id: Option<String>,
    turn_run_id: Option<String>,
    stop_requested: bool,
    ask: Option<super::AskInProgress>,
    turn_answers_only: bool,
    compact_command: CompactCommand,
    agent_mode_unavailable: Option<AgentModeUnavailableReason>,
    attachments_unavailable: Option<crate::attachments::AttachmentsUnavailableReason>,
    offers_visibility_choice: bool,
    audience: DiscussionAudience,
}

/// The discussion-specific facts both targets read around their owner's editing state.
struct DiscussionFacts {
    conversation_id: Option<String>,
    draft_empty: bool,
    preferences: ComposerPreferences,
    visibility: DiscussionVisibility,
    waiting_job_id: Option<String>,
    turn_run_id: Option<String>,
    stop_requested: bool,
    ask: Option<super::AskInProgress>,
    turn_answers_only: bool,
    compact_command: CompactCommand,
    offers_visibility_choice: bool,
    audience: DiscussionAudience,
}

/// Reads a posted discussion's rows. A posted discussion's visibility is fixed, so it offers no
/// visibility choice.
fn read_conversation_rows(
    workbench: &Workbench,
    connection: &Connection,
    conversation_id: &str,
    draft_empty: bool,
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
    let turn_run_id = super::discussion_turn_id(connection, conversation_id)?;
    let stop_requested = match &turn_run_id {
        Some(run_id) => persistence::cancellation_requested(connection, run_id)?,
        None => false,
    };
    let turn_answers_only = match &turn_run_id {
        Some(run_id) => super::asks::turn_answers_only(connection, run_id)?,
        None => false,
    };
    let owner = conversation.owner()?;
    let compact_command = compaction::command(
        connection,
        workbench.core.directory(),
        &workbench.agents.compactions,
        &owner,
        conversation_id,
    )?;
    read_rows(
        connection,
        owner,
        DiscussionFacts {
            conversation_id: Some(conversation_id.to_owned()),
            draft_empty,
            preferences: crate::conversations::preferences::for_conversation(
                connection,
                conversation_id,
            )?,
            visibility: conversation.visibility,
            waiting_job_id,
            turn_run_id,
            stop_requested,
            ask: super::asks::in_progress_detail(connection, conversation_id)?,
            turn_answers_only,
            compact_command,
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
        conversation_id,
        draft_empty,
        preferences,
        visibility,
        waiting_job_id,
        turn_run_id,
        stop_requested,
        ask,
        turn_answers_only,
        compact_command,
        offers_visibility_choice,
        audience,
    } = discussion;
    let specification_id = match &owner {
        DiscussionOwner::Specification { specification_id } => specification_id.clone(),
        DiscussionOwner::Project { .. } => {
            return Ok(Rows {
                owner,
                conversation_id,
                draft_empty,
                preferences,
                selected_mode: EditingMode::ParallelSessions,
                effective_mode: EditingMode::ParallelSessions,
                worker_override: None,
                waiting_job_id,
                turn_run_id,
                stop_requested,
                ask,
                turn_answers_only,
                compact_command,
                agent_mode_unavailable: None,
                attachments_unavailable: None,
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
        conversation_id,
        draft_empty,
        preferences,
        selected_mode: decode(selected)?,
        effective_mode: decode(effective)?,
        worker_override: options.worker_model.zip(options.worker_reasoning),
        waiting_job_id,
        turn_run_id,
        stop_requested,
        ask,
        turn_answers_only,
        compact_command,
        agent_mode_unavailable: crate::conversations::agent_mode_unavailable(
            connection,
            Some(specification_id),
            visibility,
        )?,
        attachments_unavailable: crate::attachments::unavailable(
            connection,
            Some(specification_id),
            visibility,
        )?,
        offers_visibility_choice,
        audience,
    })
}

impl Workbench {
    /// Reads the composer of one discussion: its persisted recipient, whether a message to your agent would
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
        self.conversation_composer_state(conversation_id, true)
    }

    fn conversation_composer_state(
        &self,
        conversation_id: &str,
        draft_empty: bool,
    ) -> Result<ComposerState, WorkbenchError> {
        let rows = {
            let reads = self.core.reads()?;
            let transaction = reads.unchecked_transaction()?;
            read_conversation_rows(self, &transaction, conversation_id, draft_empty)?
        };
        self.compose_rows(rows)
    }

    /// Reads the composer of an unposted chat draft, with the same rules as
    /// [`Self::composer_state`]: the draft's saved recipient and choice, and its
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
        self.unposted_composer_state(draft)
    }

    /// Reads the composer of a design's selection dialog with the rules of
    /// [`Self::composer_state_for_draft`]: the dialog's inline draft once it has one, else an
    /// unposted inline discussion of the design's specification with the design draft's
    /// recipient and visibility (or a new draft's). Send is offered with an empty field while a
    /// selection is open or the design draft has places
    /// ([`ComposerState::send_without_text`]); the interface adds no rule of its own.
    ///
    /// # Errors
    ///
    /// Those of [`Self::composer_state_for_draft`], and `InvalidInput` for an unknown
    /// specification.
    pub fn design_composer_state(
        &self,
        request: DesignComposerRequest,
    ) -> Result<ComposerState, WorkbenchError> {
        let design = {
            let reads = self.core.reads()?;
            crate::storage::spec_identity(&reads, &request.specification_id)?;
            crate::design::requests::draft_composer_facts(
                &reads,
                &request.specification_id,
                &request.relative_path,
            )?
        };
        let draft = match &request.discussion_draft_id {
            Some(draft_id) => self.read_draft(draft_id)?,
            None => {
                let mut draft = crate::conversations::Draft {
                    composer_preferences: ComposerPreferences::default(),
                    scope: crate::conversations::DiscussionScope::Inline,
                    visibility: design
                        .as_ref()
                        .map_or(DiscussionVisibility::Everyone, |design| design.visibility),
                    id: String::new(),
                    specification_id: Some(request.specification_id.clone()),
                    project_id: None,
                    conversation_id: None,
                    revision: 0,
                    title: String::new(),
                    body: String::new(),
                    attachments: Vec::new(),
                    excerpt_replies: Vec::new(),
                    viewer_contexts: Vec::new(),
                    side_chat_parent: None,
                };
                draft.composer_preferences = match &design {
                    Some(design) => design.preferences.clone(),
                    None => self.new_draft_preferences(&*self.core.reads()?, &draft)?,
                };
                draft
            }
        };
        let empty = draft.body.trim().is_empty();
        let mut state = self.unposted_composer_state(draft)?;
        state.send_without_text =
            empty && (request.selection_open || design.is_some_and(|design| design.has_places));
        Ok(state)
    }

    /// The composer of the unposted (or reply) `draft`; see [`Self::composer_state_for_draft`].
    fn unposted_composer_state(
        &self,
        draft: crate::conversations::Draft,
    ) -> Result<ComposerState, WorkbenchError> {
        let draft_empty = draft.body.trim().is_empty();
        if let Some(conversation_id) = &draft.conversation_id {
            return self.conversation_composer_state(conversation_id, draft_empty);
        }
        let owner = draft.owner()?;
        let rows = {
            let reads = self.core.reads()?;
            let transaction = reads.unchecked_transaction()?;
            let facts = DiscussionFacts {
                conversation_id: None,
                draft_empty,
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
                stop_requested: false,
                ask: None,
                turn_answers_only: false,
                // An unposted discussion has no agent context yet.
                compact_command: CompactCommand::Unavailable {
                    reason: CompactUnavailableReason::NoContext,
                },
            };
            read_rows(&transaction, owner, facts)?
        };
        self.compose_rows(rows)
    }

    fn compose_rows(&self, rows: Rows) -> Result<ComposerState, WorkbenchError> {
        let settings = persistence::settings_at(self.core.directory())?;
        let provider = self.provider_facts(&settings, &rows.owner)?;
        let agents = self.person_agents(&rows)?;
        let to_unavailable = match &rows.preferences.to {
            ComposerRecipient::PersonAgent { person_id } => Some(
                agents
                    .iter()
                    .find(|agent| agent.person.id == *person_id)
                    .map_or(Some(RecipientUnavailable::NotInDiscussion), |agent| {
                        agent.unavailable.clone()
                    }),
            )
            .flatten(),
            _ => None,
        };
        Ok(compose(&ComposerFacts {
            draft_empty: rows.draft_empty,
            agents,
            to_unavailable,
            specification_scoped: matches!(rows.owner, DiscussionOwner::Specification { .. }),
            preferences: rows.preferences,
            settings,
            selected_mode: rows.selected_mode,
            effective_mode: rows.effective_mode,
            worker_override: rows.worker_override,
            waiting_job_id: rows.waiting_job_id,
            turn_run_id: rows.turn_run_id,
            stop_requested: rows.stop_requested,
            ask: rows.ask,
            turn_answers_only: rows.turn_answers_only,
            compact_command: rows.compact_command,
            provider,
            agent_mode_unavailable: rows.agent_mode_unavailable,
            attachments_unavailable: rows.attachments_unavailable,
            offers_visibility_choice: rows.offers_visibility_choice,
            audience: rows.audience,
            unsandboxed_claude_commands: crate::platform::command_sandbox().is_none(),
            discovered: self.discovered_models(),
        }))
    }

    /// Every other person's agent a shared discussion offers, with why it cannot take a message
    /// now: the people who wrote in it, then a joined specification's members. Presence comes
    /// from memory; only you read any other discussion, so it offers none.
    fn person_agents(&self, rows: &Rows) -> Result<Vec<PersonAgent>, WorkbenchError> {
        let DiscussionOwner::Specification { specification_id } = &rows.owner else {
            return Ok(Vec::new());
        };
        if rows.audience != DiscussionAudience::Shared {
            return Ok(Vec::new());
        }
        let members = self
            .replica_status(specification_id)?
            .map(|replica| replica.people)
            .unwrap_or_default();
        let presence = self.presence_status(specification_id);
        let reads = self.core.reads()?;
        let mut people = match &rows.conversation_id {
            Some(conversation_id) => {
                crate::conversations::discussion_people(&reads, conversation_id)?
            }
            None => Vec::new(),
        };
        for member in members {
            if !member.person.is_self && !people.iter().any(|known| known.id == member.person.id) {
                people.push(member.person);
            }
        }
        people
            .into_iter()
            .map(|person| {
                let present = presence.as_ref().is_some_and(|presence| {
                    presence.people.iter().any(|present| {
                        !present.is_self
                            && person.pin.as_deref() == Some(present.pin.to_string().as_str())
                    })
                });
                let unavailable = agent_unavailable(
                    &reads,
                    rows.conversation_id.as_deref(),
                    true,
                    &person,
                    present,
                )?;
                Ok(PersonAgent {
                    person,
                    unavailable,
                })
            })
            .collect()
    }

    /// The saved provider `settings` and what is known of every registered provider.
    fn provider_facts(
        &self,
        settings: &persistence::ProviderSettings,
        owner: &DiscussionOwner,
    ) -> Result<Provider, WorkbenchError> {
        if !settings.codex.enabled && !settings.claude.enabled && !settings.opencode.enabled {
            return Ok(Provider::NoneEnabled);
        }
        let Some(model) = &settings.default_model else {
            return Ok(Provider::NotConfigured);
        };
        let saved = settings.configuration_with(
            model,
            settings.codex.executable_path.clone().unwrap_or_default(),
        );
        let (configuration, unresolved) =
            resolve_for_composer(saved, |_| settings.configuration_for(model))?;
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
                            &settings.opencode,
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
    /// the cached discovery of its program while it is turned on (its curated list when that
    /// discovery fell back); installation and sign-in are checked when a turn starts, because
    /// checking them here would start a process.
    fn readiness(
        &self,
        provider: ProviderKind,
        configuration: &AgentConfiguration,
        codex: &CodexSettings,
        claude: &ClaudeCodeSettings,
        opencode: &super::ProviderProgram,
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
            ProviderKind::ClaudeCode if claude.enabled => {
                Ok(match self.core.claude_models().known(claude) {
                    Some(known) => Readiness::Discovered(known.models()),
                    None => Readiness::Undiscovered,
                })
            }
            ProviderKind::ClaudeCode => Ok(Readiness::Unavailable(
                "Claude Code is turned off. Turn it on in Settings, or choose another model."
                    .into(),
            )),
            ProviderKind::OpenCode if opencode.enabled => Ok(Readiness::Undiscovered),
            ProviderKind::OpenCode => Ok(Readiness::Unavailable(
                "OpenCode is turned off. Turn it on in Settings, or choose another model.".into(),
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
