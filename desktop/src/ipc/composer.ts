import type {
  AgentConfiguration,
  AgentRequestReceipt,
  AgentSetup,
  AgentSkill,
  ComposerPreferences,
  ComposerState,
  DiagramPlace,
  DiscussionAnchor,
  DiscussionFork,
  DiscussionOwner,
  DiscussionVisibility,
  DocumentSelection,
  Draft,
  EncodedPeerToken,
  ExtensionCommand,
  InlineChatDefaults,
  LocatedExtensionCommand,
  LocatedPeerToken,
  LocatedSkillMention,
  LocatedSpecReference,
  ProviderKind,
  ReferenceCandidate,
  ScreenOnCanvas,
  SkillCatalog,
  SteerWithMessage,
  SubmitReceipt,
  SubmitRequest,
  SuggestedReplyReceipt,
} from "../generated/bindings";
import { call, describeFailure } from "./host";

/** The owner of a specification's discussions and drafts (`DiscussionOwner`). */
export function specificationOwner(specificationId: string): DiscussionOwner {
  return { Specification: { specification_id: specificationId } };
}

/** The owner of a project's discussions and drafts (SPEC-014 project discussions). */
export function projectOwner(projectId: string): DiscussionOwner {
  return { Project: { project_id: projectId } };
}

/** A stable text key of an owner, for maps and state kept per owner. */
export function ownerKey(owner: DiscussionOwner): string {
  return "Specification" in owner
    ? `specification:${owner.Specification.specification_id}`
    : `project:${owner.Project.project_id}`;
}

/** Reopens the specification's unposted global composer, or starts one. Edits use the returned draft ID. */
export function startChatDraft(owner: DiscussionOwner, draftId: string): Promise<Draft> {
  return call("start_chat_draft", { owner, draft_id: draftId });
}

/** An unposted global composer, or the failure shown wherever a new discussion is started. */
export type NewDiscussionComposer = { kind: "ready"; draft: Draft } | { kind: "failed"; failure: string };

/** Starts an unposted global or project discussion and words a host failure for its presentation. */
export async function startNewDiscussion(owner: DiscussionOwner): Promise<NewDiscussionComposer> {
  try {
    return { kind: "ready", draft: await startChatDraft(owner, crypto.randomUUID()) };
  } catch (error: unknown) {
    return { kind: "failed", failure: `A new discussion could not be started: ${describeFailure(error)}` };
  }
}

/** `start_reply_draft`: a reply composer bound to a posted discussion. */
export function startReplyDraft(conversationId: string, draftId: string): Promise<Draft> {
  return call("start_reply_draft", { conversation_id: conversationId, draft_id: draftId });
}

/** `start_inline_discussion_draft`: a composer for a new inline discussion on a resolved selection. */
export function startInlineDiscussionDraft(
  specificationId: string,
  draftId: string,
  relativePath: string,
  expectedRevision: string,
  selection: DocumentSelection,
  diagramPlace: DiagramPlace | null = null,
): Promise<Draft> {
  return call("start_inline_discussion_draft", {
    specification_id: specificationId,
    draft_id: draftId,
    relative_path: relativePath,
    expected_revision: expectedRevision,
    selection,
    diagram_place: diagramPlace,
  });
}

/** `read_draft`: the latest live or saved input of a composer. */
export function readDraft(draftId: string): Promise<Draft> {
  return call("read_draft", { draft_id: draftId });
}

/** `list_drafts`: up to 50 saved composers of a specification or project after `afterId` (empty for the first page). */
export function listDrafts(owner: DiscussionOwner, afterId: string): Promise<Draft[]> {
  return call("list_drafts", { owner, after_id: afterId });
}

/** `read_draft_anchor`: the source evidence of an inline composer and where the core finds it now. */
export function readDraftAnchor(draftId: string): Promise<DiscussionAnchor | null> {
  return call("read_draft_anchor", { draft_id: draftId });
}

/** `save_draft`: saves the text when `expectedRevision` is still the draft's head. */
export function saveDraft(
  draftId: string,
  expectedRevision: number,
  title: string,
  body: string,
): Promise<Draft> {
  return call("save_draft", {
    draft_id: draftId,
    expected_revision: expectedRevision,
    title,
    body,
  });
}

/**
 * `add_draft_excerpt_reply`: adds an excerpt of the posted message `sourceMessageId` with its note to
 * a reply draft as its next revision; the returned draft lists it last.
 */
export function addDraftExcerptReply(
  draftId: string,
  expectedRevision: number,
  sourceMessageId: string,
  excerpt: string,
  note: string,
): Promise<Draft> {
  return call("add_draft_excerpt_reply", {
    draft_id: draftId,
    expected_revision: expectedRevision,
    source_message_id: sourceMessageId,
    excerpt,
    note,
  });
}

/** `update_draft_excerpt_reply_note`: replaces the note of the draft's excerpt reply at `index`. */
export function updateDraftExcerptReplyNote(
  draftId: string,
  expectedRevision: number,
  index: number,
  note: string,
): Promise<Draft> {
  return call("update_draft_excerpt_reply_note", {
    draft_id: draftId,
    expected_revision: expectedRevision,
    index,
    note,
  });
}

/** `remove_draft_excerpt_reply`: takes the draft's excerpt reply at `index` off. */
export function removeDraftExcerptReply(
  draftId: string,
  expectedRevision: number,
  index: number,
): Promise<Draft> {
  return call("remove_draft_excerpt_reply", {
    draft_id: draftId,
    expected_revision: expectedRevision,
    index,
  });
}

/**
 * `start_side_chat_draft`: an empty composer of a side chat of the posted message `parentMessageId`
 * of `parentConversationId`, about `excerpt`. Nothing is stored until the composer holds something.
 */
export function startSideChatDraft(
  parentConversationId: string,
  parentMessageId: string,
  excerpt: string,
): Promise<Draft> {
  return call("start_side_chat_draft", {
    parent_conversation_id: parentConversationId,
    parent_message_id: parentMessageId,
    excerpt,
  });
}

/**
 * `fork_discussion`: a new discussion with a copy of every message of `conversationId` up to the
 * agent's answer `messageId`, and its empty reply composer.
 */
export function forkDiscussion(conversationId: string, messageId: string): Promise<DiscussionFork> {
  return call("fork_discussion", { conversation_id: conversationId, message_id: messageId });
}

/** `set_second_agent`: brings a second agent into the discussion, or gives its part to another model or level. */
export function setSecondAgent(conversationId: string, choice: InlineChatDefaults): Promise<null> {
  return call("set_second_agent", { conversation_id: conversationId, choice });
}

/** `remove_second_agent`: takes the second agent out of the discussion at once; its messages stay. */
export function removeSecondAgent(conversationId: string): Promise<null> {
  return call("remove_second_agent", { conversation_id: conversationId });
}

/** `continue_agent_exchange`: lets the discussion's two agents go on after their exchange stopped or paused. */
export function continueAgentExchange(conversationId: string): Promise<null> {
  return call("continue_agent_exchange", { conversation_id: conversationId });
}

/** `save_composer_preferences`: the composer's mode and model choice. */
export function saveComposerPreferences(draftId: string, preferences: ComposerPreferences): Promise<null> {
  return call("save_composer_preferences", { draft_id: draftId, preferences });
}

/**
 * `set_draft_visibility`: who can read the discussion an unposted draft starts ("Visible to:
 * Everyone / Only me"); the returned draft has its new audience's composer default.
 */
export function setDraftVisibility(draftId: string, visibility: DiscussionVisibility): Promise<Draft> {
  return call("set_draft_visibility", { draft_id: draftId, visibility });
}

/** `composer_state_for_draft`: what a composer (posted or not) offers and why a send is unavailable. */
export function composerStateForDraft(draftId: string): Promise<ComposerState> {
  return call("composer_state_for_draft", { draft_id: draftId });
}

/** `submit_and_act`: posts a saved draft revision and acts on it, idempotently by `submission_id`. */
export function submitAndAct(request: SubmitRequest): Promise<SubmitReceipt> {
  return call("submit_and_act", { request });
}

/**
 * `submit_design_screen`: posts a specification discussion's first message as a Design a screen
 * request to your own agent, idempotently by `submission_id` like `submit_and_act`. `canvas` is Add ▸ New
 * screen…'s canvas and node (REQ-237.2), whose proposal adds the screen's node too.
 */
export function submitDesignScreen(
  request: SubmitRequest,
  canvas: ScreenOnCanvas | null,
): Promise<SubmitReceipt> {
  return call("submit_design_screen", { request, canvas });
}

/**
 * `send_suggested_reply`: sends suggested reply `index` of the agent answer `messageId` as the
 * person's next message and acts on it; a `Conflict` failure means the reply is no longer offered.
 */
export function sendSuggestedReply(
  conversationId: string,
  messageId: string,
  index: number,
): Promise<SuggestedReplyReceipt> {
  return call("send_suggested_reply", { conversation_id: conversationId, message_id: messageId, index });
}

/**
 * `send_option_choice`: sends the options `chosen` (0-based) of the options block in agent answer
 * `messageId` as the person's next message and acts on it (SPEC-034 D10). One choice per answer;
 * a `Conflict` failure means the answer is no longer the discussion's latest message.
 */
export function sendOptionChoice(
  conversationId: string,
  messageId: string,
  chosen: readonly number[],
): Promise<SuggestedReplyReceipt> {
  return call("send_option_choice", { conversation_id: conversationId, message_id: messageId, chosen });
}

/** `submission_receipt`: the stored receipt of a submission; `null` means nothing was posted. */
export function submissionReceipt(submissionId: string): Promise<SubmitReceipt | null> {
  return call("submission_receipt", { submission_id: submissionId });
}

/** `refine_prompt`: rewrites an unsent draft of `owner`'s discussion with the global refinement settings. Cancellable under `operationId`. */
export function refinePrompt(operationId: string, owner: DiscussionOwner, draft: string): Promise<string> {
  return call("refine_prompt", { operation_id: operationId, owner, draft });
}

/** `agent_configuration`: the saved provider selection (the Settings defaults); no discovery. */
export function agentConfiguration(): Promise<AgentConfiguration | null> {
  return call("agent_configuration");
}

/** `discover_agent`: the models the provider advertises. Starts the provider's metadata discovery only. */
export function discoverAgent(operationId: string): Promise<AgentSetup> {
  return call("discover_agent", { operation_id: operationId });
}

/**
 * `latest_agent_setup`: the latest discovery's models, waiting while the launch's discovery runs
 * (SPEC-014 D12); `null` when none ran. Starts nothing.
 */
export function latestAgentSetup(): Promise<AgentSetup | null> {
  return call("latest_agent_setup");
}

/**
 * `discover_skills`: the skills of `provider` (`null`: the Settings default model's provider) selectable in a
 * specification's or project's discussions. Cancellable under `operationId`.
 */
export function discoverSkills(
  operationId: string,
  owner: DiscussionOwner,
  provider: ProviderKind | null,
): Promise<SkillCatalog> {
  return call("discover_skills", { operation_id: operationId, owner, provider });
}

/**
 * `prepare_skill_mentions`: the body as it is sent to `provider` (`null`: the Settings default model's provider),
 * with typed `$name`s of its skills pinned; refuses a body whose pinned skill selections changed.
 */
export function prepareSkillMentions(
  operationId: string,
  owner: DiscussionOwner,
  provider: ProviderKind | null,
  body: string,
): Promise<string> {
  return call("prepare_skill_mentions", { operation_id: operationId, owner, provider, body });
}

/** `rank_skills`: the discovered skills that match a completion query, best first. */
export function rankSkills(skills: readonly AgentSkill[], query: string): Promise<AgentSkill[]> {
  return call("rank_skills", { skills, query });
}

/** `locate_skill_mentions`: the active skill mentions of a body, in UTF-8 and UTF-16 offsets. */
export function locateSkillMentions(body: string): Promise<LocatedSkillMention[]> {
  return call("locate_skill_mentions", { body });
}

/**
 * `locate_peer_tokens`: the person tokens of a body (SPEC-018 §4.1), in UTF-8 and UTF-16
 * offsets, each with its label for this reader and the local person its key pin names.
 */
export function locatePeerTokens(body: string): Promise<LocatedPeerToken[]> {
  return call("locate_peer_tokens", { body });
}

/**
 * `reference_candidates`: what `#` offers in a specification (SPEC-018 §10): its requirements,
 * headings and files, each with the canonical reference the composer inserts.
 */
export function referenceCandidates(specificationId: string): Promise<ReferenceCandidate[]> {
  return call("reference_candidates", { specification_id: specificationId });
}

/** `rank_references`: the candidates that match the completion query, best first (the core's ranking). */
export function rankReferences(
  candidates: readonly ReferenceCandidate[],
  query: string,
): Promise<ReferenceCandidate[]> {
  return call("rank_references", { candidates, query });
}

/**
 * `passage_reference`: the `#` reference to a resolved selection of a document as the reader shows
 * it at `expectedRevision` (SPEC-018 D19), for "Reference in message".
 */
export function passageReference(
  specificationId: string,
  relativePath: string,
  expectedRevision: string,
  selection: DocumentSelection,
): Promise<ReferenceCandidate> {
  return call("passage_reference", {
    specification_id: specificationId,
    relative_path: relativePath,
    expected_revision: expectedRevision,
    selection,
  });
}

/** `locate_references`: the `#` references of a body, in UTF-8 and UTF-16 offsets. */
export function locateReferences(body: string): Promise<LocatedSpecReference[]> {
  return call("locate_references", { body });
}

/** `encode_peer_token`: the token of a local person as the composer inserts it. */
export function encodePeerToken(personId: string): Promise<EncodedPeerToken> {
  return call("encode_peer_token", { person_id: personId });
}

/**
 * `approve_agent_request`: the owner approves another person's request for their agent (SPEC-018
 * REQ-115.3): the agent starts on that message, or keeps it as a follow-up while it cooks there.
 * Refused when the author corrected the message after `seenVersion`, the version the owner read.
 */
export function approveAgentRequest(
  messageId: string,
  seenVersion: number,
): Promise<AgentRequestReceipt> {
  return call("approve_agent_request", { message_id: messageId, seen_version: seenVersion });
}

/** `decline_agent_request`: the owner declines the request; nothing runs and the author sees "Declined". */
export function declineAgentRequest(messageId: string): Promise<null> {
  return call("decline_agent_request", { message_id: messageId });
}

/**
 * `steer_agent_with_message`: "Steer my agent" (REQ-115.7) hands another person's message to the
 * running turn, or keeps it as a follow-up and says why.
 */
export function steerAgentWithMessage(messageId: string): Promise<SteerWithMessage> {
  return call("steer_agent_with_message", { message_id: messageId });
}

/** Lists enabled extension commands without starting their programs or a provider. */
export function listExtensionCommands(): Promise<ExtensionCommand[]> {
  return call("list_extension_commands", {});
}

/** Locates persisted command selections in source text without requiring an installed extension. */
export function locateExtensionCommands(body: string): Promise<LocatedExtensionCommand[]> {
  return call("locate_extension_commands", { body });
}
