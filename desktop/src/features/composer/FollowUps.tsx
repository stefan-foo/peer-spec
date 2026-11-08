import { type ReactElement, useCallback, useState } from "react";

import { entityKeys } from "../../app/entityCache";
import { useCoalescedRead } from "../../app/useCoalescedRead";
import { pluralize } from "../../components";
import type {
  AskInProgress,
  FollowUp,
  FollowUpHoldReason,
  FollowUpList as FollowUpListModel,
} from "../../generated/bindings";
import { stopAgent } from "../../ipc/agentRuns";
import { askFollowUpNow, listFollowUps, removeFollowUp, sendFollowUpNow } from "../../ipc/followUps";
import { describeFailure, failureCode } from "../../ipc/host";
import { instructionExcerpt } from "../editing/editingModel";
import { type PendingItem, type PendingItemAction, PendingItemList } from "../editing/PendingRequests";
import { failureWording } from "./submitFlow";
import { ViewerContextChips } from "./ViewerContextChips";

/** The badge of every held follow-up; why it is held is in the badge's tooltip. */
const heldBadgeLabel = "Not sent";

/** Why a follow-up is held, as the badge's tooltip begins. */
function holdReasonText(reason: FollowUpHoldReason): string {
  switch (reason) {
    case "TurnStopped":
      return "The turn was stopped";
    case "TurnFailed":
      return "The turn failed";
    case "QuestionPending":
      return "The agent asked a question";
    case "Restarted":
      return "The app restarted";
    case "DeliveryRefused":
      return "Not sent";
  }
}

/** What a follow-up shows of its attachments: their number, or nothing without any. */
function attachmentSummary(followUp: FollowUp): string | null {
  const { length } = followUp.attachments;
  return length === 0 ? null : pluralize(length, "file");
}

/**
 * A discussion's follow-ups as pending items above its composer (SPEC-008 D42): what waits for the
 * running turn to end, what Steer is sending into it (SPEC-016 DD-13a), and what the core held
 * (a stopped or failed turn, a question, a restart, a refused delivery). **Edit** takes one back
 * into the composer; **Steer** sends one into the running turn at its next step and
 * **Send now** sends one when no turn runs; **Ask** asks your agent with one now, beside the
 * running turn; **Remove** drops it. A row being sent cannot be changed until the agent takes it
 * (it then leaves the list as a posted message) or it returns. The ask your agent is answering
 * beside the turn comes first, with its **Stop**. Renders nothing without either.
 */
export function FollowUpList({
  followUps,
  ask,
  running,
  turnAnswersOnly,
  steerUnavailable,
  busy,
  onEdit,
  onSendNow,
  onAskNow,
  onStopAsk,
  onRemove,
}: {
  followUps: readonly FollowUp[];
  /** The ask your agent is answering beside the discussion's turn (`ComposerState.ask`). */
  ask: AskInProgress | null;
  /** The discussion's own turn is running, so every row's action steers it, except an ask beside a work turn. */
  running: boolean;
  /** The running turn answers only: an ask row steers it too (`ComposerState.turn_answers_only`). */
  turnAnswersOnly: boolean;
  /** Why the running turn takes no messages (or is stopping): Steer is disabled with this as its tooltip. */
  steerUnavailable: string | null;
  busy: boolean;
  onEdit: (followUp: FollowUp) => void;
  onSendNow: (followUp: FollowUp) => void;
  onAskNow: (followUp: FollowUp) => void;
  onStopAsk: (ask: AskInProgress) => void;
  onRemove: (followUp: FollowUp) => void;
}): ReactElement | null {
  const asking: PendingItem[] =
    ask === null
      ? []
      : [
          {
            id: `ask:${ask.run_id}`,
            text: ask.question,
            status: ask.stop_requested ? "Stopping…" : "Answering",
            actions: [
              {
                label: `Stop answering “${instructionExcerpt(ask.question, 30)}”`,
                title: ask.stop_requested ? "The answer is stopping" : "Stop answering this question",
                kind: "text",
                text: "Stop",
                disabled: ask.stop_requested,
                onSelect: () => {
                  onStopAsk(ask);
                },
              },
            ],
          },
        ];
  const items: PendingItem[] = followUps.map((followUp) => {
    // A follow-up of only attachments is named by its files, one of only excerpt replies by its first excerpt.
    const text =
      followUp.body.trim() !== ""
        ? followUp.body
        : followUp.attachments.length > 0
          ? followUp.attachments.map((item) => item.name).join(", ")
          : (followUp.excerpt_replies[0]?.excerpt ?? "");
    const excerpt = instructionExcerpt(text, 30);
    const attachments = attachmentSummary(followUp);
    const sent = followUp.state === "Sent";
    const sending = followUp.state === "Sending" || sent;
    const held = typeof followUp.state === "object" ? followUp.state.Held : null;
    // An ask runs beside a work turn; a turn that answers only is steered by asks too.
    const isAsk = followUp.mode === "Ask" && !turnAnswersOnly;
    // While the turn runs every other row, waiting or held, can only steer it (DD-13a); an ask runs
    // beside the turn instead.
    const steers = running && !isAsk;
    // The core does not hand attachments to a running turn; they go with the message when the turn ends.
    const attachmentsHold = steers && attachments !== null;
    const sendingTitle = sent
      ? "Sent into the running turn; waiting for the agent"
      : "Being sent into the running turn";
    const askNow: PendingItemAction[] =
      running && !isAsk && !sending
        ? [
            {
              label: `Ask with follow-up “${excerpt}” now`,
              title: "Ask your agent this now for an answer only; the turn continues",
              kind: "text",
              text: "Ask",
              onSelect: () => {
                onAskNow(followUp);
              },
            },
          ]
        : [];
    const actions: PendingItemAction[] = [
      {
        label: `Edit follow-up “${excerpt}”`,
        title: sending ? sendingTitle : "Take this follow-up back into the composer",
        kind: "icon",
        icon: "rename",
        disabled: sending,
        onSelect: () => {
          onEdit(followUp);
        },
      },
      ...askNow,
      {
        label: steers
          ? `Steer with follow-up “${excerpt}”`
          : running
            ? `Ask with follow-up “${excerpt}” now`
            : `Send follow-up “${excerpt}” now`,
        title: sending
          ? sendingTitle
          : steers
            ? attachmentsHold
              ? "Attachments can’t steer a running turn; this follow-up is sent when the turn ends"
              : (steerUnavailable ?? "Steer the running turn with this follow-up at its next step")
            : running
              ? "Ask your agent this now; the turn continues"
              : "Send this follow-up now",
        kind: "text",
        text: steers ? "Steer" : running ? "Ask now" : "Send now",
        disabled: sending || attachmentsHold || (steers && steerUnavailable !== null),
        onSelect: () => {
          // An ask beside the running turn waits for an ask already being answered instead of failing.
          if (running && isAsk) onAskNow(followUp);
          else onSendNow(followUp);
        },
      },
      {
        label: `Remove follow-up “${excerpt}”`,
        title: sending ? sendingTitle : "Remove this follow-up; nothing is sent",
        kind: "icon",
        icon: "close",
        disabled: sending,
        onSelect: () => {
          onRemove(followUp);
        },
      },
    ];
    const status = sent
      ? "Sent, waiting for the agent"
      : sending
        ? "Sending"
        : held === null
          ? followUp.mode === "Ask"
            ? "Queued · Ask"
            : "Queued"
          : heldBadgeLabel;
    return {
      id: followUp.id,
      text,
      context: <ViewerContextChips contexts={followUp.viewer_contexts} />,
      status: attachments === null ? status : `${status} · ${attachments}`,
      ...(held === null
        ? {}
        : {
            badge: {
              detail:
                held.detail === null
                  ? holdReasonText(held.reason)
                  : `${holdReasonText(held.reason)} · ${held.detail}`,
            },
          }),
      actions,
    };
  });
  return <PendingItemList label="Follow-ups" items={[...asking, ...items]} busy={busy} />;
}

/** A discussion's follow-ups as last read, the actions on them and why one failed. */
export interface FollowUpsState {
  followUps: readonly FollowUp[];
  /** Why the discussion's running turn takes no messages, as the core reported with the list. */
  steerUnavailable: string | null;
  failure: string | null;
  /** How the failure is shown: a Steer the turn could not take yet is a notice, not an error. */
  failureSeverity: "error" | "information";
  busy: boolean;
  remove: (followUp: FollowUp) => void;
  sendNow: (followUp: FollowUp) => void;
  /** Asks your agent with a follow-up now, beside the running turn (or after the ask it answers). */
  askNow: (followUp: FollowUp) => void;
  /** Stops the ask your agent is answering beside the turn. */
  stopAsk: (ask: AskInProgress) => void;
  dismissFailure: () => void;
}

/**
 * Follows a discussion's follow-ups: reads them (`list_follow_ups`) and reads again on every
 * `FollowUpsChanged` notice for the discussion; nothing polls. Reads are coalesced
 * (`useCoalescedRead`). Remove and Send now act at the displayed version; a refusal is shown and the list is
 * read again.
 */
export function useFollowUps(conversationId: string | null): FollowUpsState {
  const [state, setState] = useState<{ conversationId: string; list: FollowUpListModel } | null>(null);
  const [failure, setFailure] = useState<string | null>(null);
  const [failureSeverity, setFailureSeverity] = useState<"error" | "information">("error");
  const [busy, setBusy] = useState(false);
  const read = useCoalescedRead(conversationId, entityKeys.followUps, async (id, isCurrent) => {
    try {
      const list = await listFollowUps(id);
      if (isCurrent()) setState({ conversationId: id, list });
    } catch (error: unknown) {
      if (isCurrent()) setFailure(`Follow-ups could not be read: ${describeFailure(error)}`);
    }
  });

  const act = useCallback(
    (action: () => Promise<unknown>, what: string, refusalIsNotice: boolean) => {
      setBusy(true);
      setFailure(null);
      action().then(
        () => {
          setBusy(false);
        },
        (error: unknown) => {
          setBusy(false);
          setFailureSeverity(refusalIsNotice && failureCode(error) === "conflict" ? "information" : "error");
          setFailure(`${what}: ${failureWording(error)}`);
          read();
        },
      );
    },
    [read],
  );

  const list = conversationId !== null && state?.conversationId === conversationId ? state.list : null;
  return {
    followUps: list?.follow_ups ?? [],
    steerUnavailable: list?.steer_unavailable ?? null,
    failure,
    failureSeverity,
    busy,
    remove: (followUp) => {
      act(() => removeFollowUp(followUp.id, followUp.version), "The follow-up was not removed", false);
    },
    sendNow: (followUp) => {
      act(() => sendFollowUpNow(followUp.id, followUp.version), "The follow-up was not sent", true);
    },
    askNow: (followUp) => {
      act(() => askFollowUpNow(followUp.id, followUp.version), "The follow-up was not asked", true);
    },
    stopAsk: (ask) => {
      act(() => stopAgent(ask.run_id), "The answer was not stopped", false);
    },
    dismissFailure: () => {
      setFailure(null);
    },
  };
}
