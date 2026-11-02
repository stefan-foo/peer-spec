import type {
  AgentActionIntent,
  ComposerState,
  EditingMode,
  SendUnavailableReason,
} from "../../generated/bindings";
import { isImageAttachment } from "../discussions/attachmentModel";
import type { ComposerSnapshot } from "./composerSession";
import { type ComposerRecipient, chatName, recipientUnavailableText } from "./recipient";

/**
 * What the composer tells the person about sending (`conversations-review.md` §6, §10). Whether a
 * send is possible, and why not, is the core's answer (`composer_state`); this file only words the
 * core's typed reasons, words the recipients and decides when the interface-local states (a post in
 * flight, an empty draft) hold Send back.
 */

/** The keys the placeholder names, as this platform spells them. */
export interface PlaceholderKeys {
  /** Enter on its own (Return on a Mac). */
  enter: string;
  /** Steer now while the turn runs; null when the turn cannot take steering now. */
  steer: string | null;
}

/** The empty field names its recipient and the most useful action in the current discussion. */
export function placeholderFor(
  snapshot: ComposerSnapshot,
  toName: string,
  resume: boolean,
  keys: PlaceholderKeys,
): string {
  const { to, state, latestHuman } = snapshot;
  switch (to.kind) {
    case "chat":
      return state?.audience === "Shared"
        ? "Reply to the people here · /agent to ask your agent"
        : "Write a note · /agent to ask your agent";
    case "own_agent": {
      if (asksBesideTurn(snapshot))
        return snapshot.state?.ask != null
          ? `Ask your agent · ${keys.enter} to ask once it has answered`
          : `Ask your agent · ${keys.enter} to ask now while it keeps cooking`;
      if (steersTurn(snapshot))
        return keys.steer === null
          ? `Write a follow-up · ${keys.enter} to queue it for the next turn`
          : `${keys.enter} to queue a follow-up · ${keys.steer} to steer the agent now`;
      if (state?.audience === "Shared" && latestHuman !== null && !latestHuman.person.is_self)
        return "Use /chat to reply directly without the agent";
      if (resume)
        return answersOnly(snapshot)
          ? `${keys.enter} to continue with an answer only · or write a message`
          : `${keys.enter} to continue with your agent · /ask for an answer only`;
      if (state?.agent_mode_unavailable != null)
        return "Ask your agent · this discussion supports answers only";
      return snapshot.answerOnly
        ? "Ask your agent · /agent to allow changes"
        : "Message your agent · /ask for an answer only";
    }
    case "person_agent":
      return `Message ${toName} · /agent for your own agent`;
  }
}

/** The editing mode's name, as the native app calls it. */
export function editingModeLabel(mode: EditingMode): string {
  switch (mode) {
    case "ParallelSessions":
      return "Parallel sessions";
    case "SequentialSessions":
      return "Sequential sessions";
    case "SingleWorker":
      return "One session";
  }
}

/**
 * Sentence-case text for the core's typed reason. Each reason is the admission's own refusal in
 * advance and names what resolves it.
 */
export function sendUnavailableMessage(reason: SendUnavailableReason): string {
  if (reason === "ProviderNotConfigured") {
    return "The agent is not set up. Configure it in Settings before sending.";
  }
  if (reason === "ModelMissing") return "Choose a model before sending.";
  if ("ProviderUnavailable" in reason)
    return `The agent is unavailable: ${reason.ProviderUnavailable.detail}`;
  if ("ModelNotAdvertised" in reason) {
    return "This chat’s saved model is unavailable. Choose another model or refresh models.";
  }
  if ("EffortUnsupported" in reason) return "Choose a supported reasoning effort for this model.";
  return `Switching to ${editingModeLabel(reason.ModeChangePending.selected_mode)}. Finish or resolve existing requests in Activity before sending changes. Messages with /ask remain available.`;
}

/** Whether Send is available, the notice that explains why not, and Send's tooltip. */
export interface SendAdvice {
  canSend: boolean;
  /** A required decision shown beside a draft; `null` when nothing holds the send back or the draft is empty. */
  notice: string | null;
  help: string;
  /** Send is Play (Continue conversation): your agent responds to what was written since; nothing is posted. */
  resume: boolean;
  /** `help` is the whole tooltip: it says why Send is disabled and has no key hint to add. */
  plainHelp?: boolean;
}

/** The interface's own states that hold a send back. */
export interface AdviceContext {
  snapshot: ComposerSnapshot;
  /** A model discovery is running; its result changes what the core advises. */
  discoveringModels: boolean;
  /** The selected model's name, for what it cannot read. */
  modelName: string;
  /**
   * The conversation's latest run failed and the person has not dismissed it: the transcript's Retry
   * is then the one control that runs it again, so an empty composer offers no Continue conversation.
   */
  latestRunFailed: boolean;
}

/**
 * Whether the draft has something to send: text, attachments or excerpt replies (a message of only
 * attachments or chips can be sent). Files still being added do not count: Send waits for them.
 */
export function hasContent(snapshot: Pick<ComposerSnapshot, "projection" | "draft">): boolean {
  return (
    snapshot.projection.text.trim() !== "" ||
    snapshot.draft.attachments.length > 0 ||
    snapshot.draft.excerpt_replies.length > 0
  );
}

/** Why a discussion the person joined takes no attachments (`attachments_unavailable`). */
export const attachmentsUnavailableText = "Attachments can’t be sent to a shared discussion you joined yet.";

/**
 * Why the composer takes no attachments now (the paperclip, a drop and a paste), worded from the core's
 * `attachments_unavailable`; `null` when it takes them.
 */
export function attachmentsBlockedReason(snapshot: Pick<ComposerSnapshot, "state">): string | null {
  return snapshot.state?.attachments_unavailable == null ? null : attachmentsUnavailableText;
}

/**
 * Why the selected model cannot read the images the draft holds, or `null` (the core's `image_input` is
 * `Unsupported` only when it knows; `Unknown` does not block). Such a message to your agent is not sent, and the
 * image tiles show this as a warning. `modelName` is the selected model's name.
 */
export function imagesBlockedReason(
  snapshot: Pick<ComposerSnapshot, "draft" | "state">,
  modelName: string,
): string | null {
  const unreadable =
    snapshot.state?.image_input === "Unsupported" && snapshot.draft.attachments.some(isImageAttachment);
  return unreadable ? `${modelName} can’t read images` : null;
}

/**
 * Whether the discussion’s turn is in progress as the core names it (`turn_run_id`, SPEC-016 D22):
 * its own run, or in One session the worker’s run of the job it queued. Its follow-ups wait for it
 * and their Steer now reaches it.
 */
export function hasDiscussionTurn(snapshot: ComposerSnapshot): boolean {
  return (snapshot.state?.turn_run_id ?? null) !== null;
}

/**
 * The run Stop ends: the discussion’s turn as the core names it, or its own run until the core has
 * answered. Resume of a paused One session queue starts the worker’s run, which is not the
 * discussion’s own (`activeRunId`) but is its turn.
 */
export function discussionTurnRunId(
  snapshot: Pick<ComposerSnapshot, "activeRunId" | "state">,
): string | null {
  return snapshot.state?.turn_run_id ?? snapshot.activeRunId;
}

/**
 * Whether the next message to your agent meets the discussion’s turn in progress: it then waits for
 * the turn as a follow-up (Enter) or steers it (Steer now) instead of starting or queuing another,
 * whatever the editing mode.
 */
export function steersTurn(snapshot: ComposerSnapshot): boolean {
  return snapshot.to.kind === "own_agent" && hasDiscussionTurn(snapshot);
}

/**
 * Whether the next message to your agent is an ask while the discussion's work turn is in
 * progress: it does not wait for the turn or steer it, but runs at once beside it (or, while
 * another ask is answered, right after that one). An ask during a turn that answers only waits
 * for it or steers it, as any follow-up.
 */
export function asksBesideTurn(snapshot: ComposerSnapshot): boolean {
  return steersTurn(snapshot) && snapshot.answerOnly && snapshot.state?.turn_answers_only !== true;
}

/**
 * Whether an empty composer offers Play (D4, REQ-129.3): To is your agent and a person has
 * written; your agent then responds to what was written since its last turn without a new
 * message. The specification's worker takes the draft in its own mode, so it has no such action.
 */
export function showsResumeAction(snapshot: ComposerSnapshot): boolean {
  const { to, state, latestHuman } = snapshot;
  return (
    to.kind === "own_agent" &&
    latestHuman !== null &&
    state?.editing_action !== "SubmitWork" &&
    !hasContent(snapshot) &&
    snapshot.pendingAttachments.length === 0
  );
}

/** What Play asks for: a Request edit turn, or an Answer turn under `/ask` or where edits are not offered. */
export function resumeIntent(snapshot: Pick<ComposerSnapshot, "answerOnly" | "state">): AgentActionIntent {
  return answersOnly(snapshot) ? "Answer" : "RequestEdit";
}

/**
 * Whether the next message to your agent asks for an answer only: `/ask` chose it, or the core does
 * not offer changes in this discussion (`agent_mode_unavailable`).
 */
export function answersOnly(snapshot: Pick<ComposerSnapshot, "answerOnly" | "state">): boolean {
  return snapshot.answerOnly || (snapshot.state?.agent_mode_unavailable ?? null) !== null;
}

/**
 * Whether Play can be chosen now, from what the session itself knows: nothing is being sent,
 * retained or followed, the turn in progress (if any) is not the composer's own, and the core's
 * answer for the choices shown says a send is possible. A posted discussion waits for that answer.
 */
export function canResumeConversation(snapshot: ComposerSnapshot): boolean {
  const { loaded, posting, submissionPending, continuing, state, messageVersion, activeRunId } = snapshot;
  return (
    loaded &&
    !posting &&
    !submissionPending &&
    showsResumeAction(snapshot) &&
    !continuing &&
    messageVersion !== null &&
    state !== null &&
    blockingReason(snapshot, state) === null &&
    (activeRunId === null || state.next_submission_queued)
  );
}

/**
 * The core's reason that holds a message to your agent back. A pending editing mode change holds
 * back changes only, so a message under `/ask` passes it.
 */
function blockingReason(
  snapshot: Pick<ComposerSnapshot, "answerOnly" | "state">,
  state: ComposerState,
): SendUnavailableReason | null {
  const reason = state.send_unavailable;
  return answersOnly(snapshot) && isModeChangePending(reason) ? null : reason;
}

/** Whether the reason is resolved in the Agent settings (set up the agent, choose its default model). */
export function needsAgentSettings(reason: SendUnavailableReason | null): boolean {
  if (reason === null) return false;
  if (reason === "ProviderNotConfigured" || reason === "ModelMissing") return true;
  return typeof reason === "object" && "ProviderUnavailable" in reason;
}

/** Whether the core holds editing input back because the selected mode is not effective yet. */
export function isModeChangePending(reason: SendUnavailableReason | null): boolean {
  return reason !== null && typeof reason === "object" && "ModeChangePending" in reason;
}

/** What a message does for each recipient, for Send's tooltip. */
function recipientHelp(to: ComposerRecipient, snapshot: ComposerSnapshot): string {
  switch (to.kind) {
    case "chat":
      return snapshot.state?.audience === "Shared"
        ? "Send to the people here; no agent runs"
        : `Save as a ${chatName("Solo").toLowerCase()}; no agent runs`;
    case "own_agent":
      return answersOnly(snapshot) ? "Send to your agent for an answer" : "Send to your agent";
    case "person_agent":
      return "Send to this person's agent; it runs on their computer";
  }
}

function helpFor(snapshot: ComposerSnapshot, reason: string | null): string {
  const { to, state } = snapshot;
  if (reason !== null) return reason;
  if (asksBesideTurn(snapshot)) {
    return snapshot.state?.ask != null ? "Ask once your agent has answered" : "Ask now; the turn continues";
  }
  if (steersTurn(snapshot)) {
    return "Queue for the next turn";
  }
  if (to.kind === "own_agent" && !answersOnly(snapshot) && state?.next_submission_queued === true) {
    if (state.waiting_job_id !== null) return "Update this queued chat without changing its position";
    return state.editing_action === "SubmitWork"
      ? "Queue this chat for the specification’s worker"
      : "Queue this chat for editing";
  }
  return recipientHelp(to, snapshot);
}

/**
 * Whether the message can steer the discussion’s running turn now instead of waiting for it
 * (the primary modifier with Enter): while a send is possible, the message is no ask (an ask
 * runs beside the turn) and the turn’s session takes
 * messages (`steerUnavailable` is the reason it does not: the core’s, or that a stop is under
 * way). A turn not taking messages yet refuses in the core, which keeps the draft.
 */
export function canSteerNow(
  advice: SendAdvice,
  snapshot: ComposerSnapshot,
  steerUnavailable: string | null,
): boolean {
  return (
    advice.canSend &&
    !advice.resume &&
    steersTurn(snapshot) &&
    !asksBesideTurn(snapshot) &&
    steerUnavailable === null &&
    snapshot.draft.attachments.length === 0
  );
}

/** The keys Send's tooltip names, as this platform spells them. */
export interface SendKeys {
  /** Enter on its own (Return on a Mac). */
  enter: string;
  /** The primary modifier with Enter, which steers the running turn. */
  steer: string;
  /** Shift with Enter, which adds a line. */
  lineBreak: string;
}

/**
 * Send's tooltip. During the discussion’s turn it names both actions: the message is queued for the
 * next turn, and, when the turn takes messages now (`steerable`), it can steer the turn instead.
 * Attachments say why they only queue. A disabled Send says why, in the advice's own words.
 */
export function sendTooltip(
  advice: SendAdvice,
  snapshot: ComposerSnapshot,
  steerable: boolean,
  keys: SendKeys,
): string {
  if (advice.plainHelp === true || !advice.canSend) return advice.help;
  if (advice.resume) return `${advice.help} (${keys.enter})`;
  if (!steersTurn(snapshot) || asksBesideTurn(snapshot))
    return `${advice.help} (${keys.enter}); ${keys.lineBreak} adds a line`;
  const lines = [`${advice.help} (${keys.enter})`];
  if (steerable) lines.push(`Steer now (${keys.steer})`);
  else if (snapshot.draft.attachments.length > 0) lines.push("Attachments can’t steer a running turn");
  return lines.join("\n");
}

const resumeHelp = "Continue conversation: your agent responds to what was written since";

/** The advice for the composer as it is shown now. */
export function sendAdvice({
  snapshot,
  discoveringModels,
  modelName,
  latestRunFailed,
}: AdviceContext): SendAdvice {
  const { to, state, stateFailure, activeRunId, posting, submissionPending, loaded, draft, continuing } =
    snapshot;
  // A design's selection may send an empty field (Polish, D32): the core says so.
  const hasText = hasContent(snapshot) || state?.send_without_text === true;
  const unposted = draft.conversation_id === null;
  const none = (help: string): SendAdvice => ({ canSend: false, notice: null, help, resume: false });
  if (!loaded || posting) return none(helpFor(snapshot, null));
  // Send waits for the files being added, so the message never leaves without one the person chose.
  if (snapshot.pendingAttachments.length > 0) {
    return { ...none("Waiting for the attachments to be added"), plainHelp: true };
  }
  if (!hasText) {
    if (latestRunFailed || !showsResumeAction(snapshot)) return none(helpFor(snapshot, null));
    // An empty composer to your agent offers Play; the required decisions stay visible beside it,
    // as they do beside a draft.
    if (continuing || submissionPending) return { ...none(resumeHelp), resume: true };
    const reason = state === null ? null : blockingReason(snapshot, state);
    const notice = reason === null ? null : sendUnavailableMessage(reason);
    return {
      canSend: canResumeConversation(snapshot) && !discoveringModels,
      notice,
      help: notice ?? resumeHelp,
      resume: true,
    };
  }
  if (submissionPending) return { canSend: true, notice: null, help: helpFor(snapshot, null), resume: false };
  // Another person's agent out of reach refuses the send with the core's reason (REQ-128.5).
  const unavailable = state?.to_unavailable ?? null;
  if (unavailable !== null) {
    const notice = recipientUnavailableText(unavailable);
    return { canSend: false, notice, help: notice, resume: false };
  }
  if (to.kind !== "own_agent")
    return { canSend: true, notice: null, help: helpFor(snapshot, null), resume: false };
  // Continue conversation is admitted before another message.
  if (continuing) return none(helpFor(snapshot, null));
  // The core refuses such a turn as well; here Send says why instead.
  const imagesBlocked = imagesBlockedReason(snapshot, modelName);
  if (imagesBlocked !== null) {
    return { canSend: false, notice: null, help: imagesBlocked, resume: false, plainHelp: true };
  }
  // Whether a message steers the running turn or is queued behind it is the core's answer for the
  // choices shown; until it is read again after a choice, sending could steer what it should queue.
  if (activeRunId !== null && state === null) {
    return { canSend: false, notice: stateFailure, help: helpFor(snapshot, stateFailure), resume: false };
  }
  if (steersTurn(snapshot)) {
    // The message is the turn's follow-up; the core submits it at once if the turn has just ended.
    // Handing it to the turn now instead is `canSteerNow`.
    return { canSend: true, notice: null, help: helpFor(snapshot, null), resume: false };
  }
  if (discoveringModels) {
    const notice = "Loading available agent models…";
    return { canSend: false, notice, help: notice, resume: false };
  }
  if (state === null) {
    // A posted discussion waits for the answer; an unposted one may send, because its first post
    // is also the admission, which refuses what the core would have advised against.
    return {
      canSend: unposted && stateFailure === null,
      notice: stateFailure,
      help: helpFor(snapshot, stateFailure),
      resume: false,
    };
  }
  const reason = blockingReason(snapshot, state);
  const notice = reason === null ? null : sendUnavailableMessage(reason);
  return { canSend: notice === null, notice, help: helpFor(snapshot, notice), resume: false };
}
