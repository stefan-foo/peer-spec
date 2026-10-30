import type {
  AgentAction,
  AgentActionIntent,
  AgentAnswer,
  AgentQuestionDraft,
  AgentRun,
  AgentRunInput,
  CompactionOutcome,
  ConversationRunWorkSteps,
  Message,
  RunWorkStep,
} from "../generated/bindings";
import { call } from "./host";

/** `agent_run`: a run's durable snapshot (status, models, provisional text, error, live question). */
export function agentRun(runId: string): Promise<AgentRun> {
  return call("agent_run", { run_id: runId });
}

/** Provider-reported work evidence; null means capture was not recorded. */
export function runWorkSteps(runId: string): Promise<RunWorkStep[] | null> {
  return call("run_work_steps", { run_id: runId });
}

/** All local runs and their optional work capture, read in one conversation batch. */
export function conversationWorkSteps(conversationId: string): Promise<ConversationRunWorkSteps[]> {
  return call("conversation_work_steps", { conversation_id: conversationId });
}

/** `find_agent_run`: the run, or `null` when no run has this identity. An error is not absence. */
export function findAgentRun(runId: string): Promise<AgentRun | null> {
  return call("find_agent_run", { run_id: runId });
}

/** `stop_agent`: requests a stop and returns at once; the outcome arrives as a run change. */
export function stopAgent(runId: string): Promise<AgentRun> {
  return call("stop_agent", { run_id: runId });
}

/** Consumes the pending capacity retry now; the core owns its single retry allowance. */
export function retryCapacityRun(runId: string): Promise<null> {
  return call("retry_capacity_run", { run_id: runId });
}

/**
 * `dismiss_run_failure`: the person acknowledged the failure of their own failed or interrupted
 * run, so its discussion no longer needs them; the run stays unchanged. Repeating it changes nothing.
 */
export function dismissRunFailure(runId: string): Promise<null> {
  return call("dismiss_run_failure", { run_id: runId });
}

/**
 * `reset_agent_context`: starts a new agent session for the discussion, so its next turn opens a new
 * context that reads the whole discussion again. Messages and runs stay.
 */
export function resetAgentContext(conversationId: string): Promise<null> {
  return call("reset_agent_context", { conversation_id: conversationId });
}

/**
 * `compact_agent_context`: compacts the discussion's own agent context now, outside a turn, as the
 * long operation `operationId` (`cancel_operation` stops it). Posts no message; refused while the
 * discussion's turn runs, when there is no context yet or when its provider cannot compact.
 */
export function compactAgentContext(operationId: string, conversationId: string): Promise<CompactionOutcome> {
  return call("compact_agent_context", { operation_id: operationId, conversation_id: conversationId });
}

/** `agent_action`: the action a run was admitted for. */
export function agentAction(runId: string): Promise<AgentAction> {
  return call("agent_action", { run_id: runId });
}

/**
 * `agent_run_input`: what the run's agent received for its turn (instructions, prompt, context
 * entries by name and size), or `null` when the run sent no turn or ran before it was recorded.
 * Untrusted entries come without their text; {@link agentRunInputEntry} returns it. Starts nothing.
 */
export function agentRunInput(runId: string): Promise<AgentRunInput | null> {
  return call("agent_run_input", { run_id: runId });
}

/** `agent_run_input_entry`: the text of one context entry of the run's recorded turn input. */
export function agentRunInputEntry(runId: string, name: string): Promise<string> {
  return call("agent_run_input_entry", { run_id: runId, name });
}

/**
 * `begin_agent_action`: admits an explicit action on a posted comment under the caller's `runId`;
 * repeating the same identity returns the admitted run.
 */
export function beginAgentAction(
  conversationId: string,
  runId: string,
  expectedMessageVersion: number,
  triggerMessageId: string,
  intent: AgentActionIntent,
): Promise<AgentRun> {
  return call("begin_agent_action", {
    conversation_id: conversationId,
    run_id: runId,
    expected_message_version: expectedMessageVersion,
    trigger_message_id: triggerMessageId,
    intent,
    refinement_proposal_id: null,
  });
}

/** `latest_human_message`: the newest posted comment of a person, independent of transcript paging. */
export function latestHumanMessage(conversationId: string): Promise<Message | null> {
  return call("latest_human_message", { conversation_id: conversationId });
}

/** `list_agent_question_drafts`: the retained question requests of a run with their saved answers. */
export function listAgentQuestionDrafts(runId: string): Promise<AgentQuestionDraft[]> {
  return call("list_agent_question_drafts", { run_id: runId });
}

/** `read_agent_question_draft`: one retained question request. */
export function readAgentQuestionDraft(runId: string, requestId: string): Promise<AgentQuestionDraft> {
  return call("read_agent_question_draft", { run_id: runId, request_id: requestId });
}

/** `save_agent_question_draft`: saves answers when `expectedRevision` is still the draft's head. */
export function saveAgentQuestionDraft(
  runId: string,
  requestId: string,
  expectedRevision: number,
  answers: AgentAnswer[],
): Promise<AgentQuestionDraft> {
  return call("save_agent_question_draft", {
    run_id: runId,
    request_id: requestId,
    expected_revision: expectedRevision,
    answers,
  });
}

/** `answer_agent_questions`: sends (or posts) the saved answers of exactly this draft revision. */
export function answerAgentQuestions(
  runId: string,
  requestId: string,
  expectedDraftRevision: number,
): Promise<null> {
  return call("answer_agent_questions", {
    run_id: runId,
    request_id: requestId,
    expected_draft_revision: expectedDraftRevision,
  });
}
