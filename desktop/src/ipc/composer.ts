import type {
  AgentConfiguration,
  AgentSetup,
  AgentSkill,
  ComposerPreferences,
  ComposerState,
  DiscussionAnchor,
  DiscussionOwner,
  DocumentSelection,
  Draft,
  LocatedSkillMention,
  SkillCatalog,
  SubmitReceipt,
  SubmitRequest,
} from "../generated/bindings";
import { call, describeFailure } from "./host";

/** The owner of a specification's discussions and drafts (`DiscussionOwner`). */
export function specificationOwner(specificationId: string): DiscussionOwner {
  return { Specification: { specification_id: specificationId } };
}

/** `start_chat_draft`: an empty specification-wide composer; repeating the `draftId` returns the same one. */
export function startChatDraft(specificationId: string, draftId: string): Promise<Draft> {
  return call("start_chat_draft", { owner: specificationOwner(specificationId), draft_id: draftId });
}

/** An unposted global composer, or the failure shown wherever a new discussion is started. */
export type NewDiscussionComposer = { kind: "ready"; draft: Draft } | { kind: "failed"; failure: string };

/** Starts an unposted global discussion and words a host failure for its presentation. */
export async function startNewDiscussion(specificationId: string): Promise<NewDiscussionComposer> {
  try {
    return { kind: "ready", draft: await startChatDraft(specificationId, crypto.randomUUID()) };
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
): Promise<Draft> {
  return call("start_inline_discussion_draft", {
    specification_id: specificationId,
    draft_id: draftId,
    relative_path: relativePath,
    expected_revision: expectedRevision,
    selection,
  });
}

/** `read_draft`: the latest live or saved input of a composer. */
export function readDraft(draftId: string): Promise<Draft> {
  return call("read_draft", { draft_id: draftId });
}

/** `list_drafts`: up to 50 saved composers of a specification after `afterId` (empty for the first page). */
export function listDrafts(specificationId: string, afterId: string): Promise<Draft[]> {
  return call("list_drafts", { owner: specificationOwner(specificationId), after_id: afterId });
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

/** `save_composer_preferences`: the composer's mode and model choice. */
export function saveComposerPreferences(draftId: string, preferences: ComposerPreferences): Promise<null> {
  return call("save_composer_preferences", { draft_id: draftId, preferences });
}

/** `composer_state`: what a posted discussion's composer offers and why a send is unavailable. */
export function composerState(conversationId: string): Promise<ComposerState> {
  return call("composer_state", { conversation_id: conversationId });
}

/** `composer_state_for_draft`: the same answer for an unposted composer. */
export function composerStateForDraft(draftId: string): Promise<ComposerState> {
  return call("composer_state_for_draft", { draft_id: draftId });
}

/** `submit_and_act`: posts a saved draft revision and acts on it, idempotently by `submission_id`. */
export function submitAndAct(request: SubmitRequest): Promise<SubmitReceipt> {
  return call("submit_and_act", { request });
}

/** `submission_receipt`: the stored receipt of a submission; `null` means nothing was posted. */
export function submissionReceipt(submissionId: string): Promise<SubmitReceipt | null> {
  return call("submission_receipt", { submission_id: submissionId });
}

/** `refine_prompt`: rewrites an unsent draft with the global refinement settings. Cancellable under `operationId`. */
export function refinePrompt(operationId: string, specificationId: string, draft: string): Promise<string> {
  return call("refine_prompt", { operation_id: operationId, specification_id: specificationId, draft });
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

/** `discover_skills`: the skills selectable in a specification's discussions. Cancellable under `operationId`. */
export function discoverSkills(operationId: string, specificationId: string): Promise<SkillCatalog> {
  return call("discover_skills", { operation_id: operationId, owner: specificationOwner(specificationId) });
}

/** `validate_skill_mentions`: refuses a body whose pinned skill selections changed. */
export function validateSkillMentions(
  operationId: string,
  specificationId: string,
  body: string,
): Promise<null> {
  return call("validate_skill_mentions", {
    operation_id: operationId,
    owner: specificationOwner(specificationId),
    body,
  });
}

/** `rank_skills`: the discovered skills that match a completion query, best first. */
export function rankSkills(skills: readonly AgentSkill[], query: string): Promise<AgentSkill[]> {
  return call("rank_skills", { skills, query });
}

/** `locate_skill_mentions`: the active skill mentions of a body, in UTF-8 and UTF-16 offsets. */
export function locateSkillMentions(body: string): Promise<LocatedSkillMention[]> {
  return call("locate_skill_mentions", { body });
}
