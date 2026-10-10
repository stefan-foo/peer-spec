import type {
  AgentActionIntent,
  AgentRunStatus,
  ComposerState,
  DiscussionComposerMode,
  EditingMode,
  SendUnavailableReason,
} from "../../generated/bindings";
import type { ComposerSnapshot } from "./composerSession";

/**
 * What the composer tells the person about sending (`conversations-review.md` §6, §10). Whether a
 * send is possible, and why not, is the core's answer (`composer_state`); this file only words the
 * core's typed reasons, names the modes and decides when the interface-local states (a post in
 * flight, an empty draft) hold Send back.
 */

/** The modes of the next message, as the pop-up lists them. */
export const composerModes: ReadonlyArray<{ value: DiscussionComposerMode; label: string; help: string }> = [
  { value: "comment", label: "Comment", help: "Save a note without starting Codex" },
  { value: "ask", label: "Ask", help: "Post your message and ask Codex to discuss it" },
  { value: "agent", label: "Agent", help: "Post your message and ask Codex to propose changes for review" },
];

/**
 * The modes the composer offers: the core leaves Agent out where it is not available. The current
 * mode always stays listed, so a saved choice is shown as it is and its send is judged by the core.
 */
export function offeredModes(
  mode: DiscussionComposerMode,
  state: ComposerState | null,
): ReadonlyArray<(typeof composerModes)[number]> {
  return composerModes.filter(
    (entry) => entry.value !== "agent" || entry.value === mode || state?.agent_mode_available !== false,
  );
}

/** What the mode is called: Agent hands the draft to the specification’s worker in a Single worker specification. */
export function modeLabel(mode: DiscussionComposerMode, state: ComposerState | null): string {
  if (mode === "agent" && state?.editing_action === "SubmitWork") return "Submit work";
  return composerModes.find((entry) => entry.value === mode)?.label ?? mode;
}

/**
 * What the empty input suggests for the mode (an improvement over the native composer, which has
 * none): what the next message will do, in the words of the mode. In a project discussion Agent
 * proposes a new specification (SPEC-014 T8) rather than changes.
 */
export function placeholderFor(
  mode: DiscussionComposerMode,
  state: ComposerState | null,
  inProject = false,
): string {
  switch (mode) {
    case "comment":
      return "Add a comment";
    case "ask":
      return "Ask Codex about this";
    case "agent":
      if (inProject) return "Describe the specification you want";
      return state?.editing_action === "SubmitWork"
        ? "Describe the work to hand over"
        : "Describe the change you want";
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
      return "Single worker";
  }
}

/**
 * Sentence-case text for the core's typed reason. Each reason is the admission's own refusal in
 * advance and names what resolves it.
 */
export function sendUnavailableMessage(reason: SendUnavailableReason): string {
  if (reason === "ProviderNotConfigured") {
    return "Codex is not set up. Configure it in Settings before sending.";
  }
  if (reason === "ModelMissing") return "Choose a model before sending.";
  if ("ProviderUnavailable" in reason)
    return `The agent is unavailable: ${reason.ProviderUnavailable.detail}`;
  if ("ModelNotAdvertised" in reason) {
    return "This chat’s saved model is unavailable. Choose another model or refresh models.";
  }
  if ("EffortUnsupported" in reason) return "Choose a supported reasoning effort for this model.";
  return `Switching to ${editingModeLabel(reason.ModeChangePending.selected_mode)}. Finish or resolve existing requests in Activity before sending edits. Ask remains available.`;
}

/** Whether Send is available, the notice that explains why not, and Send's tooltip. */
export interface SendAdvice {
  canSend: boolean;
  /** A required decision shown beside a draft; `null` when nothing holds the send back or the draft is empty. */
  notice: string | null;
  help: string;
  /** Send is Continue conversation: it acts on the newest posted comment and posts nothing. */
  resume: boolean;
}

/** The interface's own states that hold a send back. */
export interface AdviceContext {
  snapshot: ComposerSnapshot;
  /** A model discovery is running; its result changes what the core advises. */
  discoveringModels: boolean;
}

/**
 * Whether the next Ask or Agent message meets the discussion’s turn in progress: it then waits for
 * the turn as a follow-up (Enter) or steers it (Ctrl+Enter) instead of starting or queuing another.
 */
export function steersTurn(snapshot: ComposerSnapshot): boolean {
  const { mode, state, activeRunId } = snapshot;
  return (
    mode !== "comment" &&
    activeRunId !== null &&
    state !== null &&
    !state.next_submission_queued &&
    !(mode === "agent" && state.editing_action === "SubmitWork")
  );
}

/**
 * Whether the discussion’s own turn is in progress, so Send is the discussion’s Stop
 * (`conversations-review.md` §6.2). A turn the next message would queue behind, or that the
 * specification's worker takes, is not the composer's own.
 */
export function hasComposerActiveRun(snapshot: ComposerSnapshot): boolean {
  const { mode, state, activeRunId } = snapshot;
  return (
    activeRunId !== null &&
    state?.next_submission_queued !== true &&
    !(mode === "agent" && state?.editing_action === "SubmitWork")
  );
}

/**
 * Whether Send keeps the Ask or Agent text for the next turn while the discussion’s own turn runs
 * (Queue for next turn, with Steer now beside it). Unlike {@link steersTurn} it holds while the
 * core’s answer for the choices shown is not read yet; Send and Steer now then wait for it.
 */
export function queuesForNextTurn(snapshot: ComposerSnapshot): boolean {
  return (
    hasComposerActiveRun(snapshot) && snapshot.mode !== "comment" && snapshot.projection.text.trim() !== ""
  );
}

/**
 * Whether an empty Ask or Agent composer offers Continue conversation: acting on the newest
 * posted comment of a person without adding a message (`conversations-review.md` §6.2). The
 * specification's worker takes the draft in its own mode, so it has no such action.
 */
export function showsResumeAction(snapshot: ComposerSnapshot): boolean {
  const { mode, state, latestHuman, projection } = snapshot;
  return (
    mode !== "comment" &&
    latestHuman !== null &&
    !(mode === "agent" && state?.editing_action === "SubmitWork") &&
    projection.text.trim() === ""
  );
}

/** The explicit action Continue conversation asks for: Ask answers, Agent proposes changes. */
export function resumeIntent(mode: DiscussionComposerMode): AgentActionIntent {
  return mode === "ask" ? "Answer" : "RequestEdit";
}

/**
 * Whether Continue conversation can be chosen now, from what the session itself knows: nothing is
 * being sent, retained or followed, the turn in progress (if any) is not the composer's own, and
 * the core's answer for the choices shown says a send is possible. A posted discussion waits for
 * that answer.
 */
export function canResumeConversation(snapshot: ComposerSnapshot): boolean {
  const { loaded, posting, submissionPending, pendingAction, steering, state, messageVersion, activeRunId } =
    snapshot;
  return (
    loaded &&
    !posting &&
    !submissionPending &&
    showsResumeAction(snapshot) &&
    pendingAction === null &&
    steering?.following !== true &&
    messageVersion !== null &&
    state !== null &&
    state.send_unavailable === null &&
    (activeRunId === null || state.next_submission_queued)
  );
}

/** Whether the reason is resolved in the Agent settings (set up Codex, choose its default model). */
export function needsAgentSettings(reason: SendUnavailableReason | null): boolean {
  if (reason === null) return false;
  if (reason === "ProviderNotConfigured" || reason === "ModelMissing") return true;
  return typeof reason === "object" && "ProviderUnavailable" in reason;
}

/** Whether the core holds editing input back because the selected mode is not effective yet. */
export function isModeChangePending(reason: SendUnavailableReason | null): boolean {
  return reason !== null && typeof reason === "object" && "ModeChangePending" in reason;
}

function helpFor(snapshot: ComposerSnapshot, reason: string | null): string {
  const { mode, state } = snapshot;
  if (reason !== null) return reason;
  const base = composerModes.find((entry) => entry.value === mode)?.help ?? "";
  if (mode === "agent" && state !== null && isModeChangePending(state.send_unavailable)) {
    return "New edits are paused until existing work finishes or is resolved. Ask remains available.";
  }
  if (mode === "agent" && state?.next_submission_queued === true) {
    if (state.waiting_job_id !== null) return "Update this queued chat without changing its position";
    return state.editing_action === "SubmitWork"
      ? "Queue this chat for the specification’s worker"
      : "Queue this chat for editing";
  }
  if (mode !== "comment" && steersTurn(snapshot)) {
    return "Queue this message for Codex’s next turn; it is sent when the current turn ends";
  }
  return base;
}

/**
 * Whether the message can steer the discussion’s running turn now instead of waiting for it
 * (Steer now, Ctrl+Enter): only while a send is possible and the turn is working.
 */
export function canSteerNow(
  advice: SendAdvice,
  snapshot: ComposerSnapshot,
  runStatus: AgentRunStatus | null,
): boolean {
  return advice.canSend && !advice.resume && steersTurn(snapshot) && runStatus === "Running";
}

/** The keyboard hints shown under the composer while the discussion’s own turn runs. */
export function turnHints({
  snapshot,
  steerable,
  followUps,
  steerShortcut,
}: {
  snapshot: ComposerSnapshot;
  steerable: boolean;
  /** The discussion has follow-ups that Up takes back into an empty composer. */
  followUps: boolean;
  /** The platform’s spelling of the steering shortcut. */
  steerShortcut: string;
}): string[] {
  if (!hasComposerActiveRun(snapshot)) return [];
  if (snapshot.projection.text.trim() !== "") {
    if (!steersTurn(snapshot)) return [];
    return steerable ? ["Enter to queue", `${steerShortcut} to steer`] : ["Enter to queue"];
  }
  return followUps ? ["Esc to stop", "↑ to edit queued"] : ["Esc to stop"];
}

/** What Continue conversation does, in the words of the mode. */
function resumeHelp(mode: DiscussionComposerMode): string {
  return mode === "ask"
    ? "Ask Codex about your latest comment"
    : "Ask Codex to propose changes from your latest comment";
}

/** The advice for the composer as it is shown now. */
export function sendAdvice({ snapshot, discoveringModels }: AdviceContext): SendAdvice {
  const {
    mode,
    state,
    stateFailure,
    activeRunId,
    posting,
    submissionPending,
    loaded,
    draft,
    pendingAction,
    steering,
  } = snapshot;
  const hasText = snapshot.projection.text.trim() !== "";
  const unposted = draft.conversation_id === null;
  const none = (help: string): SendAdvice => ({ canSend: false, notice: null, help, resume: false });
  if (!loaded || posting) return none(helpFor(snapshot, null));
  if (!hasText) {
    if (!showsResumeAction(snapshot)) return none(helpFor(snapshot, null));
    // An empty Ask or Agent composer acts on the newest posted comment; the required decisions
    // stay visible beside it, as they do beside a draft.
    if (pendingAction !== null || submissionPending) return { ...none(resumeHelp(mode)), resume: true };
    const reason = state?.send_unavailable ?? null;
    const notice = reason === null ? null : sendUnavailableMessage(reason);
    return {
      canSend: canResumeConversation(snapshot) && !discoveringModels,
      notice,
      help: notice ?? resumeHelp(mode),
      resume: true,
    };
  }
  if (submissionPending || mode === "comment") {
    return { canSend: true, notice: null, help: helpFor(snapshot, null), resume: false };
  }
  // A held action or an undelivered steering comment is settled before another message.
  if (pendingAction !== null || steering?.following === true) return none(helpFor(snapshot, null));
  // Whether a message steers the running turn or is queued behind it is the core's answer for the
  // choices shown; until it is read again after a choice, sending could steer what it should queue.
  if (activeRunId !== null && state === null) {
    return { canSend: false, notice: stateFailure, help: helpFor(snapshot, stateFailure), resume: false };
  }
  if (steersTurn(snapshot)) {
    // The message waits for the turn as a follow-up; the core submits it at once if the turn has
    // just ended. Steering it in instead is `canSteerNow`.
    return { canSend: true, notice: null, help: helpFor(snapshot, null), resume: false };
  }
  if (discoveringModels) {
    const notice = "Loading available Codex models…";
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
  const notice = state.send_unavailable === null ? null : sendUnavailableMessage(state.send_unavailable);
  return { canSend: notice === null, notice, help: helpFor(snapshot, notice), resume: false };
}
