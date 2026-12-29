//! Composers: unposted and reply drafts and their autosave, the composer's choices and send
//! availability, the idempotent submission and its receipt, prompt refinement, model discovery and
//! the skill mention catalog. The core owns every rule (draft revisions, the send gating in
//! `composer_state`, submission identity and receipts, refinement, the skill codec and ranking);
//! these commands only forward its calls on the matching execution lane. Long operations
//! run as cancellable operations under an interface-chosen identifier (`cancel_operation`).

use peer_spec_core::agent::skills::{AgentSkill, SkillCatalog};
use peer_spec_core::agent::{
    AgentConfiguration, AgentRequestReceipt, AgentSetup, ComposerState, FollowUpAsked,
    FollowUpDelivery, FollowUpList, FollowUpReceipt, FollowUpRequest, ProviderKind,
    SteerWithMessage, SubmitReceipt, SubmitRequest, SuggestedReplyReceipt,
};
use peer_spec_core::anchors::{AnchorKind, DiagramPlace, Utf16Range};
use peer_spec_core::conversations::{
    ComposerPreferences, DiscussionFork, DiscussionOwner, DiscussionVisibility, Draft,
};
use peer_spec_core::discussions::DiscussionAnchor;
use peer_spec_core::extension_commands::{self, ExtensionCommand, LocatedExtensionCommand};
use peer_spec_core::peer_tokens::{EncodedPeerToken, LocatedPeerToken};
use peer_spec_core::preferences::InlineChatDefaults;
use peer_spec_core::skill_mentions::{self, LocatedSkillMention};
use peer_spec_core::spec_references::{self, LocatedSpecReference, ReferenceCandidate};
use peer_spec_core::{DocumentSelection, Lane, WorkbenchFailure};
use tauri::State;

use super::{run_operation, submit, workbench};
use crate::state::LaunchedWorkbench;

/// Reopens a specification's latest unsent global composer, or starts a new one. Project
/// discussions start by the proposed UUID. Edits use the returned draft identity.
#[tauri::command(rename_all = "snake_case")]
pub async fn start_chat_draft(
    launched: State<'_, LaunchedWorkbench>,
    owner: DiscussionOwner,
    draft_id: String,
) -> Result<Draft, WorkbenchFailure> {
    let workbench = workbench(&launched)?;
    submit(Lane::Mutation, move |_| {
        workbench.start_chat_draft(&owner, &draft_id)
    })
    .await
}

/// Opens a reply composer bound to a posted discussion. Repeating a `draft_id` returns the same
/// composer.
#[tauri::command(rename_all = "snake_case")]
pub async fn start_reply_draft(
    launched: State<'_, LaunchedWorkbench>,
    conversation_id: String,
    draft_id: String,
) -> Result<Draft, WorkbenchFailure> {
    let workbench = workbench(&launched)?;
    submit(Lane::Mutation, move |_| {
        workbench.start_reply_draft(&conversation_id, &draft_id)
    })
    .await
}

/// Opens an empty composer of a side chat of the posted message `parent_message_id` of
/// `parent_conversation_id`, about `excerpt`, without creating durable data; the core names the
/// draft. Refused for a parent that is itself a side chat or a message outside the parent
/// (`invalid_input`) and an excerpt over its limit (`limit`).
#[tauri::command(rename_all = "snake_case")]
pub async fn start_side_chat_draft(
    launched: State<'_, LaunchedWorkbench>,
    parent_conversation_id: String,
    parent_message_id: String,
    excerpt: String,
) -> Result<Draft, WorkbenchFailure> {
    let workbench = workbench(&launched)?;
    submit(Lane::Mutation, move |_| {
        workbench.start_side_chat_draft(&parent_conversation_id, &parent_message_id, &excerpt)
    })
    .await
}

/// Starts a new discussion from the agent's answer `message_id` of `conversation_id`, with a copy of
/// every message up to it, and returns it with its empty reply composer. Refused for any other
/// message and in a side chat (`invalid_input`).
#[tauri::command(rename_all = "snake_case")]
pub async fn fork_discussion(
    launched: State<'_, LaunchedWorkbench>,
    conversation_id: String,
    message_id: String,
) -> Result<DiscussionFork, WorkbenchFailure> {
    let workbench = workbench(&launched)?;
    submit(Lane::Mutation, move |_| {
        workbench.fork_discussion(&conversation_id, &message_id)
    })
    .await
}

/// Brings a second agent into the discussion, or gives its part to another model or level. Refused
/// for a provider that cannot take the part (`invalid_input`) and where the discussion cannot have
/// one (`conflict`).
#[tauri::command(rename_all = "snake_case")]
pub async fn set_second_agent(
    launched: State<'_, LaunchedWorkbench>,
    conversation_id: String,
    choice: InlineChatDefaults,
) -> Result<(), WorkbenchFailure> {
    let workbench = workbench(&launched)?;
    submit(Lane::Mutation, move |_| {
        workbench.set_companion(&conversation_id, choice)
    })
    .await
}

/// Takes the second agent out of the discussion at once; its messages stay.
#[tauri::command(rename_all = "snake_case")]
pub async fn remove_second_agent(
    launched: State<'_, LaunchedWorkbench>,
    conversation_id: String,
) -> Result<(), WorkbenchFailure> {
    let workbench = workbench(&launched)?;
    submit(Lane::Mutation, move |_| {
        workbench.remove_companion(&conversation_id)
    })
    .await
}

/// Lets the discussion's two agents go on after their exchange stopped or paused. Refused when it
/// does not wait for the person (`conflict`).
#[tauri::command(rename_all = "snake_case")]
pub async fn continue_agent_exchange(
    launched: State<'_, LaunchedWorkbench>,
    conversation_id: String,
) -> Result<(), WorkbenchFailure> {
    let workbench = workbench(&launched)?;
    submit(Lane::Mutation, move |_| {
        workbench.continue_exchange(&conversation_id)
    })
    .await
}

/// Opens a composer for a new inline discussion on the resolved `selection` of `relative_path` at
/// the displayed `expected_revision`; the core captures the source evidence. On a diagram,
/// `diagram_place` is the point or box the person pointed at (SPEC-034 D8), `null` for the whole
/// diagram. Repeating a `draft_id` with the same input returns the same composer.
#[tauri::command(rename_all = "snake_case")]
pub async fn start_inline_discussion_draft(
    launched: State<'_, LaunchedWorkbench>,
    specification_id: String,
    draft_id: String,
    relative_path: String,
    expected_revision: String,
    selection: DocumentSelection,
    diagram_place: Option<DiagramPlace>,
) -> Result<Draft, WorkbenchFailure> {
    let workbench = workbench(&launched)?;
    submit(Lane::Mutation, move |_| {
        workbench.start_inline_discussion_draft(
            &specification_id,
            &draft_id,
            &relative_path,
            &expected_revision,
            Utf16Range::new(selection.start_utf16, selection.end_utf16),
            AnchorKind::from(selection.kind),
            diagram_place,
        )
    })
    .await
}

/// The latest live or saved input of a composer.
#[tauri::command(rename_all = "snake_case")]
pub async fn read_draft(
    launched: State<'_, LaunchedWorkbench>,
    draft_id: String,
) -> Result<Draft, WorkbenchFailure> {
    let workbench = workbench(&launched)?;
    submit(Lane::Interactive, move |_| workbench.read_draft(&draft_id)).await
}

/// At most 50 saved composers of a specification or project after `after_id` (empty for the
/// first page): unposted ones first, then discussions' by latest message.
#[tauri::command(rename_all = "snake_case")]
pub async fn list_drafts(
    launched: State<'_, LaunchedWorkbench>,
    owner: DiscussionOwner,
    after_id: String,
) -> Result<Vec<Draft>, WorkbenchFailure> {
    let workbench = workbench(&launched)?;
    submit(Lane::Interactive, move |_| {
        workbench.list_drafts(&owner, &after_id)
    })
    .await
}

/// The source evidence of an unposted inline composer (or, once posted, of its discussion) and
/// where the core finds it now; `null` for a composer without one.
#[tauri::command(rename_all = "snake_case")]
pub async fn read_draft_anchor(
    launched: State<'_, LaunchedWorkbench>,
    draft_id: String,
) -> Result<Option<DiscussionAnchor>, WorkbenchFailure> {
    let workbench = workbench(&launched)?;
    submit(Lane::Interactive, move |_| {
        workbench.read_discussion_anchor(&draft_id, None)
    })
    .await
}

/// Saves the draft's text when `expected_revision` is still its head; the returned draft carries
/// the new revision. A stale revision conflicts.
#[tauri::command(rename_all = "snake_case")]
pub async fn save_draft(
    launched: State<'_, LaunchedWorkbench>,
    draft_id: String,
    expected_revision: i64,
    title: String,
    body: String,
) -> Result<Draft, WorkbenchFailure> {
    let workbench = workbench(&launched)?;
    submit(Lane::Mutation, move |_| {
        workbench.save_draft(&draft_id, expected_revision, &title, &body)
    })
    .await
}

/// Adds an excerpt of the posted message `source_message_id` with its note to the reply draft
/// when `expected_revision` is still its head; the returned draft carries the new revision and
/// lists the excerpt reply last. The core refuses a source outside the draft's discussion
/// (`invalid_input`), an excerpt or count over its limit (`limit`) and a stale revision.
#[tauri::command(rename_all = "snake_case")]
pub async fn add_draft_excerpt_reply(
    launched: State<'_, LaunchedWorkbench>,
    draft_id: String,
    expected_revision: i64,
    source_message_id: String,
    excerpt: String,
    note: String,
) -> Result<Draft, WorkbenchFailure> {
    let workbench = workbench(&launched)?;
    submit(Lane::Mutation, move |_| {
        workbench.add_draft_excerpt_reply(
            &draft_id,
            expected_revision,
            &source_message_id,
            &excerpt,
            &note,
        )
    })
    .await
}

/// Replaces the note of the draft's excerpt reply at `index` when `expected_revision` is still
/// the draft's head, and returns the new draft revision.
#[tauri::command(rename_all = "snake_case")]
pub async fn update_draft_excerpt_reply_note(
    launched: State<'_, LaunchedWorkbench>,
    draft_id: String,
    expected_revision: i64,
    index: u32,
    note: String,
) -> Result<Draft, WorkbenchFailure> {
    let workbench = workbench(&launched)?;
    submit(Lane::Mutation, move |_| {
        workbench.update_draft_excerpt_reply_note(&draft_id, expected_revision, index, &note)
    })
    .await
}

/// Takes the draft's excerpt reply at `index` off when `expected_revision` is still the draft's
/// head, and returns the new draft revision (a draft left empty returns to an unsaved composer).
#[tauri::command(rename_all = "snake_case")]
pub async fn remove_draft_excerpt_reply(
    launched: State<'_, LaunchedWorkbench>,
    draft_id: String,
    expected_revision: i64,
    index: u32,
) -> Result<Draft, WorkbenchFailure> {
    let workbench = workbench(&launched)?;
    submit(Lane::Mutation, move |_| {
        workbench.remove_draft_excerpt_reply(&draft_id, expected_revision, index)
    })
    .await
}

/// Saves the composer's mode and model choice without touching its text or the provider defaults.
#[tauri::command(rename_all = "snake_case")]
pub async fn save_composer_preferences(
    launched: State<'_, LaunchedWorkbench>,
    draft_id: String,
    preferences: ComposerPreferences,
) -> Result<(), WorkbenchFailure> {
    let workbench = workbench(&launched)?;
    submit(Lane::Mutation, move |_| {
        workbench.save_composer_preferences(&draft_id, preferences)
    })
    .await
}

/// Chooses who can read the discussion an unposted draft starts ("Visible to: Everyone / Only
/// me"); the draft takes its new audience's composer default. Returns the changed draft.
#[tauri::command(rename_all = "snake_case")]
pub async fn set_draft_visibility(
    launched: State<'_, LaunchedWorkbench>,
    draft_id: String,
    visibility: DiscussionVisibility,
) -> Result<Draft, WorkbenchFailure> {
    let workbench = workbench(&launched)?;
    submit(Lane::Mutation, move |_| {
        workbench.set_draft_visibility(&draft_id, visibility)
    })
    .await
}

/// What a composer offers and why a send is unavailable, from its draft (posted or not): the
/// core's `composer_state`. Starts no provider.
#[tauri::command(rename_all = "snake_case")]
pub async fn composer_state_for_draft(
    launched: State<'_, LaunchedWorkbench>,
    draft_id: String,
) -> Result<ComposerState, WorkbenchFailure> {
    let workbench = workbench(&launched)?;
    submit(Lane::Interactive, move |_| {
        workbench.composer_state_for_draft(&draft_id)
    })
    .await
}

/// Posts a saved draft revision and acts on it (post only, ask, request edits or steer) in one
/// idempotent command. The same `submission_id` and digest return the stored receipt; after an
/// `outcome_unknown` failure the interface asks `submission_receipt` before submitting again.
#[tauri::command(rename_all = "snake_case")]
pub async fn submit_and_act(
    launched: State<'_, LaunchedWorkbench>,
    request: SubmitRequest,
) -> Result<SubmitReceipt, WorkbenchFailure> {
    let workbench = workbench(&launched)?;
    submit(Lane::Mutation, move |_| workbench.submit_and_act(request)).await
}

/// Posts a specification discussion's draft as a Design a screen request to your own agent
/// (SPEC-024 REQ-187.1): `submit_and_act` for an editing request whose turn receives the design
/// guide. `canvas` names the canvas and node of Add ▸ New screen… (REQ-237.2), whose proposal adds
/// the screen's node too. Idempotent by `submission_id` and digest, like `submit_and_act`; the
/// interface asks `submission_receipt` after an `outcome_unknown` failure.
#[tauri::command(rename_all = "snake_case")]
pub async fn submit_design_screen(
    launched: State<'_, LaunchedWorkbench>,
    request: SubmitRequest,
    canvas: Option<peer_spec_core::ScreenOnCanvas>,
) -> Result<SubmitReceipt, WorkbenchFailure> {
    let workbench = workbench(&launched)?;
    submit(Lane::Mutation, move |_| {
        workbench.submit_design_screen(request, canvas)
    })
    .await
}

/// Sends suggested reply `index` of the agent answer `message_id` as the person's next message
/// and acts on it (SPEC-026 D15). Idempotent by `(message_id, index)`; `Conflict` when the reply
/// is no longer offered.
#[tauri::command(rename_all = "snake_case")]
pub async fn send_suggested_reply(
    launched: State<'_, LaunchedWorkbench>,
    conversation_id: String,
    message_id: String,
    index: u32,
) -> Result<SuggestedReplyReceipt, WorkbenchFailure> {
    let workbench = workbench(&launched)?;
    submit(Lane::Mutation, move |_| {
        workbench.send_suggested_reply(&conversation_id, &message_id, index)
    })
    .await
}

/// Sends the person's choice of the options `chosen` (0-based) of the options block in agent
/// answer `message_id` as their next message and acts on it (SPEC-034 D10). One choice per
/// answer: choosing again returns the first choice's receipt; `Conflict` when the answer is no
/// longer the discussion's latest message.
#[tauri::command(rename_all = "snake_case")]
pub async fn send_option_choice(
    launched: State<'_, LaunchedWorkbench>,
    conversation_id: String,
    message_id: String,
    chosen: Vec<u32>,
) -> Result<SuggestedReplyReceipt, WorkbenchFailure> {
    let workbench = workbench(&launched)?;
    submit(Lane::Mutation, move |_| {
        workbench.send_option_choice(&conversation_id, &message_id, &chosen)
    })
    .await
}

/// The stored receipt of `submission_id`; `null` means nothing was posted under this identity.
#[tauri::command(rename_all = "snake_case")]
pub async fn submission_receipt(
    launched: State<'_, LaunchedWorkbench>,
    submission_id: String,
) -> Result<Option<SubmitReceipt>, WorkbenchFailure> {
    let workbench = workbench(&launched)?;
    submit(Lane::Interactive, move |_| {
        workbench.submission_receipt(&submission_id)
    })
    .await
}

/// Keeps a saved reply-draft revision as a follow-up row of its own of the discussion's running
/// turn, or submits it now when nothing runs or waits; idempotent by `submission_id` like `submit_and_act`.
#[tauri::command(rename_all = "snake_case")]
pub async fn queue_follow_up(
    launched: State<'_, LaunchedWorkbench>,
    request: FollowUpRequest,
) -> Result<FollowUpReceipt, WorkbenchFailure> {
    let workbench = workbench(&launched)?;
    submit(Lane::Mutation, move |_| workbench.queue_follow_up(request)).await
}

/// A discussion's follow-ups in delivery order, at the version `FollowUpsChanged` names.
#[tauri::command(rename_all = "snake_case")]
pub async fn list_follow_ups(
    launched: State<'_, LaunchedWorkbench>,
    conversation_id: String,
) -> Result<FollowUpList, WorkbenchFailure> {
    let workbench = workbench(&launched)?;
    submit(Lane::Interactive, move |_| {
        workbench.list_follow_ups(&conversation_id)
    })
    .await
}

/// Takes a follow-up back into the discussion's reply draft (after its text) and returns the
/// saved draft.
#[tauri::command(rename_all = "snake_case")]
pub async fn edit_follow_up(
    launched: State<'_, LaunchedWorkbench>,
    follow_up_id: String,
    expected_version: i64,
    draft_id: String,
    expected_draft_revision: i64,
) -> Result<Draft, WorkbenchFailure> {
    let workbench = workbench(&launched)?;
    submit(Lane::Mutation, move |_| {
        workbench.edit_follow_up(
            &follow_up_id,
            expected_version,
            &draft_id,
            expected_draft_revision,
        )
    })
    .await
}

/// Removes a follow-up; nothing is posted.
#[tauri::command(rename_all = "snake_case")]
pub async fn remove_follow_up(
    launched: State<'_, LaunchedWorkbench>,
    follow_up_id: String,
    expected_version: i64,
) -> Result<(), WorkbenchFailure> {
    let workbench = workbench(&launched)?;
    submit(Lane::Mutation, move |_| {
        workbench.remove_follow_up(&follow_up_id, expected_version)
    })
    .await
}

/// Sends a follow-up now: steers the running turn, else posts and acts on it.
#[tauri::command(rename_all = "snake_case")]
pub async fn send_follow_up_now(
    launched: State<'_, LaunchedWorkbench>,
    follow_up_id: String,
    expected_version: i64,
) -> Result<FollowUpDelivery, WorkbenchFailure> {
    let workbench = workbench(&launched)?;
    submit(Lane::Mutation, move |_| {
        workbench.send_follow_up_now(&follow_up_id, expected_version)
    })
    .await
}

/// Asks the agent with a follow-up now: it leaves the queue and runs as an ask, beside the turn
/// in progress, or waits as an ask while another ask of the discussion is in progress.
#[tauri::command(rename_all = "snake_case")]
pub async fn ask_follow_up_now(
    launched: State<'_, LaunchedWorkbench>,
    follow_up_id: String,
    expected_version: i64,
) -> Result<FollowUpAsked, WorkbenchFailure> {
    let workbench = workbench(&launched)?;
    submit(Lane::Mutation, move |_| {
        workbench.ask_follow_up_now(&follow_up_id, expected_version)
    })
    .await
}

/// Approves another person's request for this device's agent: the agent starts on their message,
/// or keeps it as a follow-up while it cooks in that discussion (SPEC-018 REQ-115.3). Refused
/// when the message is no longer `seen_version`, the version the person read.
#[tauri::command(rename_all = "snake_case")]
pub async fn approve_agent_request(
    launched: State<'_, LaunchedWorkbench>,
    message_id: String,
    seen_version: i64,
) -> Result<AgentRequestReceipt, WorkbenchFailure> {
    let workbench = workbench(&launched)?;
    submit(Lane::Mutation, move |_| {
        workbench.approve_agent_request(&message_id, seen_version)
    })
    .await
}

/// Declines another person's request for this device's agent; nothing runs.
#[tauri::command(rename_all = "snake_case")]
pub async fn decline_agent_request(
    launched: State<'_, LaunchedWorkbench>,
    message_id: String,
) -> Result<(), WorkbenchFailure> {
    let workbench = workbench(&launched)?;
    submit(Lane::Mutation, move |_| {
        workbench.decline_agent_request(&message_id)
    })
    .await
}

/// "Steer my agent": hands another person's message to this device's running turn in its
/// discussion, or keeps it as a follow-up and says why (SPEC-018 REQ-115.7).
#[tauri::command(rename_all = "snake_case")]
pub async fn steer_agent_with_message(
    launched: State<'_, LaunchedWorkbench>,
    message_id: String,
) -> Result<SteerWithMessage, WorkbenchFailure> {
    let workbench = workbench(&launched)?;
    submit(Lane::Mutation, move |_| {
        workbench.steer_agent_with_message(&message_id)
    })
    .await
}

/// Rewrites an unsent draft of a discussion of `owner` with the person's global refinement
/// instructions and model in a fresh provider thread, where that discussion's turns run. Posts
/// nothing and changes no draft. Cancellable under `operation_id`.
#[tauri::command(rename_all = "snake_case")]
pub async fn refine_prompt(
    launched: State<'_, LaunchedWorkbench>,
    operation_id: String,
    owner: DiscussionOwner,
    draft: String,
) -> Result<String, WorkbenchFailure> {
    run_operation(
        workbench(&launched)?,
        Lane::External,
        operation_id,
        move |workbench, cancellation| workbench.refine_prompt(&owner, &draft, &cancellation),
    )
    .await
}

/// The saved provider selection (the Settings defaults); no discovery, no provider process.
#[tauri::command(rename_all = "snake_case")]
pub async fn agent_configuration(
    launched: State<'_, LaunchedWorkbench>,
) -> Result<Option<AgentConfiguration>, WorkbenchFailure> {
    let workbench = workbench(&launched)?;
    submit(Lane::Interactive, move |_| workbench.agent_configuration()).await
}

/// Discovers the models the provider advertises, which also fills the core's discovery cache.
/// Starts the provider's metadata discovery only, never a turn. Cancellable under `operation_id`.
#[tauri::command(rename_all = "snake_case")]
pub async fn discover_agent(
    launched: State<'_, LaunchedWorkbench>,
    operation_id: String,
) -> Result<AgentSetup, WorkbenchFailure> {
    run_operation(
        workbench(&launched)?,
        Lane::External,
        operation_id,
        move |workbench, cancellation| workbench.discover_agent_with_cancellation(&cancellation),
    )
    .await
}

/// The latest model discovery's setup for a window that opens (SPEC-014 D12): the launch's
/// discovery, waited for while it runs, or a later Refresh models. `None` when none ran or the
/// launch's discovery produced no setup. Starts nothing and holds no lane thread while it waits.
#[tauri::command(rename_all = "snake_case")]
pub async fn latest_agent_setup(
    launched: State<'_, LaunchedWorkbench>,
) -> Result<Option<AgentSetup>, WorkbenchFailure> {
    let workbench = workbench(&launched)?;
    Ok(workbench.latest_agent_setup().await)
}

/// The skills of `provider` (`None`: the Settings default model's provider) selectable in the
/// discussions of `owner` (a specification's folder, or a project discussion's repository root),
/// discovered without a model turn. Cancellable under `operation_id`.
#[tauri::command(rename_all = "snake_case")]
pub async fn discover_skills(
    launched: State<'_, LaunchedWorkbench>,
    operation_id: String,
    owner: DiscussionOwner,
    provider: Option<ProviderKind>,
) -> Result<SkillCatalog, WorkbenchFailure> {
    run_operation(
        workbench(&launched)?,
        Lane::External,
        operation_id,
        move |workbench, cancellation| workbench.discover_skills(&owner, provider, &cancellation),
    )
    .await
}

/// The `body` as it is sent to `provider` (`None`: the Settings default model's provider): typed
/// `$name`s of its skills pinned, and every selection checked; refuses a selection that changed
/// or became unavailable. Cancellable under `operation_id`.
#[tauri::command(rename_all = "snake_case")]
pub async fn prepare_skill_mentions(
    launched: State<'_, LaunchedWorkbench>,
    operation_id: String,
    owner: DiscussionOwner,
    provider: Option<ProviderKind>,
    body: String,
) -> Result<String, WorkbenchFailure> {
    run_operation(
        workbench(&launched)?,
        Lane::External,
        operation_id,
        move |workbench, cancellation| {
            workbench.prepare_skill_mentions(&owner, provider, &body, &cancellation)
        },
    )
    .await
}

/// The discovered `skills` that match the completion `query`, best first (the core's ranking).
#[tauri::command(rename_all = "snake_case")]
pub async fn rank_skills(
    launched: State<'_, LaunchedWorkbench>,
    skills: Vec<AgentSkill>,
    query: String,
) -> Result<Vec<AgentSkill>, WorkbenchFailure> {
    let _ = workbench(&launched)?;
    submit(Lane::Interactive, move |_| {
        Ok(skill_mentions::rank(&skills, &query)
            .into_iter()
            .cloned()
            .collect())
    })
    .await
}

/// The active skill mentions of `body` in source order, located in UTF-8 and UTF-16 offsets; a
/// damaged selection is an error.
#[tauri::command(rename_all = "snake_case")]
pub async fn locate_skill_mentions(
    launched: State<'_, LaunchedWorkbench>,
    body: String,
) -> Result<Vec<LocatedSkillMention>, WorkbenchFailure> {
    let _ = workbench(&launched)?;
    submit(Lane::Interactive, move |_| skill_mentions::locate(&body)).await
}

/// The agent and person tokens of `body` in source order, located in UTF-8 and UTF-16 offsets,
/// each with its label for this reader and the local person its key pin names (SPEC-018 §4.1).
#[tauri::command(rename_all = "snake_case")]
pub async fn locate_peer_tokens(
    launched: State<'_, LaunchedWorkbench>,
    body: String,
) -> Result<Vec<LocatedPeerToken>, WorkbenchFailure> {
    let workbench = workbench(&launched)?;
    submit(Lane::Interactive, move |_| {
        workbench.locate_peer_tokens(&body)
    })
    .await
}

/// The token for the local person `person_id` as the composer inserts it: its canonical link
/// and label.
#[tauri::command(rename_all = "snake_case")]
pub async fn encode_peer_token(
    launched: State<'_, LaunchedWorkbench>,
    person_id: String,
) -> Result<EncodedPeerToken, WorkbenchFailure> {
    let workbench = workbench(&launched)?;
    submit(Lane::Interactive, move |_| {
        workbench.encode_peer_token(&person_id)
    })
    .await
}

/// What `#` offers in `specification_id`: its requirements, headings and files with the canonical
/// reference of each (SPEC-018 §10). Reads the specification's saved files and stores nothing.
#[tauri::command(rename_all = "snake_case")]
pub async fn reference_candidates(
    launched: State<'_, LaunchedWorkbench>,
    specification_id: String,
) -> Result<Vec<ReferenceCandidate>, WorkbenchFailure> {
    let workbench = workbench(&launched)?;
    submit(Lane::Interactive, move |cancellation| {
        workbench.reference_candidates(&specification_id, &cancellation)
    })
    .await
}

/// The `candidates` that match the completion `query`, best first (the core's ranking).
#[tauri::command(rename_all = "snake_case")]
pub async fn rank_references(
    launched: State<'_, LaunchedWorkbench>,
    candidates: Vec<ReferenceCandidate>,
    query: String,
) -> Result<Vec<ReferenceCandidate>, WorkbenchFailure> {
    let _ = workbench(&launched)?;
    submit(Lane::Interactive, move |_| {
        Ok(spec_references::rank(&candidates, &query)
            .into_iter()
            .cloned()
            .collect())
    })
    .await
}

/// The `#` reference to the resolved `selection` of `relative_path` as the reader showed it at
/// `expected_revision` (SPEC-018 D19), for "Reference in message". Reads the saved document and
/// stores nothing.
#[tauri::command(rename_all = "snake_case")]
pub async fn passage_reference(
    launched: State<'_, LaunchedWorkbench>,
    specification_id: String,
    relative_path: String,
    expected_revision: String,
    selection: DocumentSelection,
) -> Result<ReferenceCandidate, WorkbenchFailure> {
    let workbench = workbench(&launched)?;
    submit(Lane::Interactive, move |cancellation| {
        workbench.passage_reference(
            &specification_id,
            &relative_path,
            &expected_revision,
            Utf16Range::new(selection.start_utf16, selection.end_utf16),
            &cancellation,
        )
    })
    .await
}

/// The `#` references of `body` in source order, located in UTF-8 and UTF-16 offsets. Reads no
/// file.
#[tauri::command(rename_all = "snake_case")]
pub async fn locate_references(
    launched: State<'_, LaunchedWorkbench>,
    body: String,
) -> Result<Vec<LocatedSpecReference>, WorkbenchFailure> {
    let _ = workbench(&launched)?;
    submit(Lane::Interactive, move |_| {
        Ok(spec_references::locate(&body))
    })
    .await
}

#[cfg(test)]
mod tests {
    use peer_spec_core::agent::SubmitRequest;
    use peer_spec_core::conversations::{ComposerPreferences, ComposerRecipient};
    use serde_json::json;

    /// The interface sends the composer's choices and a submission as JSON in the core's wire
    /// format (D28): the recipient tagged by its snake_case kind, an absent value as `null`.
    #[test]
    fn arguments_use_the_core_wire_format() {
        let preferences: ComposerPreferences = serde_json::from_value(json!({
            "to": {"kind": "own_agent"},
            "model": {
                "model": {"provider": "codex", "model_id": "m"},
                "reasoning_effort": "high"
            }
        }))
        .unwrap();
        assert_eq!(preferences.to, ComposerRecipient::OwnAgent);
        assert_eq!(preferences.mode, None);
        assert!(!preferences.commands_allowed);
        assert!(
            serde_json::from_value::<ComposerPreferences>(
                json!({"to": {"kind": "OwnAgent"}, "model": null})
            )
            .is_err()
        );
        let request: SubmitRequest = serde_json::from_value(json!({
            "draft_id": "d", "draft_revision": 2, "submission_id": "s", "content_digest": "c",
            "to": {"kind": "chat"}, "answer_only": false, "choice": null, "refinement_id": null
        }))
        .unwrap();
        assert_eq!(request.to, ComposerRecipient::Chat);
        // A dropped field is an error, not a silent default.
        assert!(
            serde_json::from_value::<SubmitRequest>(json!({
                "draft_id": "d", "draft_revision": 2, "submission_id": "s", "content_digest": "c",
                "to": {"kind": "chat"}, "answer_only": false
            }))
            .is_err()
        );
    }
}

/// Lists enabled extension workflows without starting a program.
#[tauri::command(rename_all = "snake_case")]
pub async fn list_extension_commands(
    launched: State<'_, LaunchedWorkbench>,
) -> Result<Vec<ExtensionCommand>, WorkbenchFailure> {
    let workbench = workbench(&launched)?;
    submit(Lane::Interactive, move |_| {
        workbench.list_extension_commands()
    })
    .await
}

/// Locates canonical and typed namespaced commands for presentation only.
#[tauri::command(rename_all = "snake_case")]
pub async fn locate_extension_commands(
    launched: State<'_, LaunchedWorkbench>,
    body: String,
) -> Result<Vec<LocatedExtensionCommand>, WorkbenchFailure> {
    let _ = workbench(&launched)?;
    submit(Lane::Interactive, move |_| {
        extension_commands::locate(&body)
    })
    .await
}
