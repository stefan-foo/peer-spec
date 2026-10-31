import type { CodeContextStatus, Message, PersonRef } from "../../generated/bindings";
import { describeFailure } from "../../ipc/host";
import { codeLocation, personFor } from "../collaboration/codeContextModel";
import { personAgentLabel } from "./discussionModel";

/**
 * Requests to another person's agent and steering with another person's message, as the transcript
 * presents them (SPEC-018 REQ-115.3, .7; SPEC-020 D6, REQ-130.1). The core decides the outcome of a
 * request, what each reader sees about it, whom an answer replies to and who may steer
 * (`Message.agent_request`, `Message.replies_to`, `ConversationSnapshot.steerable_after_ordinal`);
 * this only words what each reader sees and picks the messages that offer an action.
 */

/** Whether `message` was written by a person (not by an agent). */
function written(message: Message): boolean {
  return message.author === "LocalHuman";
}

/** What the thread shows about an action's outcome: a failure, or a notice that nothing went wrong. */
export interface AgentRequestOutcome {
  failure: string | null;
  notice: string | null;
}

/**
 * Runs an action on a request or a steer: clears the outcome shown, then reports what the core
 * answered and reads the discussion again (`onChanged`), or reports why it failed after `failed`.
 * Resolves once it has settled.
 */
export function runRequestAction(
  failed: string,
  action: () => Promise<AgentRequestOutcome>,
  report: { onOutcome: (outcome: AgentRequestOutcome) => void; onChanged: () => void },
): Promise<void> {
  report.onOutcome({ failure: null, notice: null });
  return action().then(
    (outcome) => {
      report.onOutcome(outcome);
      report.onChanged();
    },
    (error: unknown) => {
      report.onOutcome({ failure: `${failed} ${describeFailure(error)}`, notice: null });
    },
  );
}

/**
 * The quiet line a message to another person's agent carries inside its bubble for every reader
 * (REQ-115.7, SPEC-020 D6), or `null` when it carries none: where a request stands with the owner
 * (the core's `agent_request.card`, except the owner's own Decide card) or what a steer did. The
 * name line already says whose agent was asked, so the line names the owner as the one who
 * decides. While the owner's agent cooks, the line says it was approved, with `checkout` (where
 * it cooks, {@link ownerCheckout}) when known; the agent's live cooking line under the transcript
 * (presence) counts its time.
 */
export function requestStatusText(message: Message, checkout: string | null = null): string | null {
  const request = message.agent_request;
  if (request === null) return null;
  const owner = request.agent_owner;
  if (request.state === "Steered") {
    if (owner.is_self) return "You steered your agent with this message";
    return message.person.is_self
      ? `${owner.label} steered their agent with your message`
      : `${owner.label} steered their agent with this message`;
  }
  const decider = owner.is_self ? "You" : owner.label;
  switch (request.card) {
    case "Waiting":
      return `Waiting for ${owner.label} to approve`;
    case "Cooking":
      return checkout === null ? `${decider} approved` : `${decider} approved · ${checkout}`;
    case "Declined":
      return `${decider} declined`;
    case "Unfinished":
      return `${personAgentLabel(owner)} didn’t finish`;
    case "Decide":
    case null:
      return null;
  }
}

/**
 * Whether "Steer my agent" is offered beside `message` (REQ-115.7): while this device's agent
 * cooks in the discussion (`steerableAfter` is the ordinal of the message that started the turn),
 * another person's later message that has no outcome yet, or that waits for Approve.
 */
export function canSteerWith(message: Message, steerableAfter: number | null): boolean {
  if (steerableAfter === null || message.ordinal <= steerableAfter) return false;
  if (message.person.is_self || !written(message)) return false;
  const request = message.agent_request;
  return request === null || (request.state === "Waiting" && request.agent_owner.is_self);
}

/** The messages that offer "Steer my agent", in order. */
export function steerableMessages(
  messages: ReadonlyArray<Message>,
  steerableAfter: number | null,
): Message[] {
  return steerableAfter === null ? [] : messages.filter((message) => canSteerWith(message, steerableAfter));
}

/** What the owner is told when approving puts the message in the follow-ups instead of starting the agent. */
export const approvedAsFollowUp =
  "Your agent is cooking in this discussion, so the message was added to your follow-ups.";

/**
 * The menu entry of the split Approve that also lets this person ask without approval from now on
 * (the per-person "Talk to my agent without asking", SPEC-018), naming what that allows (D6).
 */
export function alwaysAllowLabel(person: PersonRef): { label: string; description: string } {
  return {
    label: `Always allow ${person.label}`,
    description: `Also lets your agent read ${person.label}’s messages`,
  };
}

/**
 * Where the owner's agent cooks, for an approved request's line, when it differs from the reader's own
 * checkout: "on feature/x @abc1234". `null` when the same, or when either checkout is not known.
 */
export function ownerCheckout(owner: PersonRef, context: CodeContextStatus | null): string | null {
  if (context === null) return null;
  const theirs = personFor(context, { isSelf: owner.is_self, pin: owner.pin });
  const location = theirs === null ? null : codeLocation(theirs);
  if (theirs === null || location === null || context.you.head_short === null) return null;
  if (theirs.head_short === context.you.head_short && theirs.branch === context.you.branch) return null;
  return `on ${location}`;
}
