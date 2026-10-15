import type { Message } from "../../generated/bindings";

/**
 * Requests to another person's agent and steering with another person's message, as the transcript
 * presents them (SPEC-018 REQ-115.3, .7). The core decides the outcome of a request and who may
 * steer (`Message.agent_request`, `ConversationSnapshot.steerable_after_ordinal`); this only words
 * what each reader sees and picks the messages that offer an action.
 */

/** Whether `message` was written by a person (not by an agent). */
function written(message: Message): boolean {
  return message.author === "LocalHuman";
}

/**
 * The quiet line a request or steered message carries for every reader, or `null` when it has
 * none: "Waiting for ‹Owner›" where the answer will appear, "Declined", and what the owner's steer
 * says to the message's author, to the owner and to everyone else. An approved request needs no
 * line: its label and the cooking line say it.
 */
export function requestStatusText(message: Message): string | null {
  const request = message.agent_request;
  if (request === null) return null;
  const { agent_owner: owner, state } = request;
  switch (state) {
    case "Waiting":
      // The owner decides with Approve and Decline instead.
      return owner.is_self ? null : `Waiting for ${owner.label}`;
    case "Approved":
      return null;
    case "Declined":
      return "Declined";
    case "Steered":
      if (owner.is_self) return "You steered your agent with this message";
      return message.person.is_self
        ? `${owner.label} steered their agent with your message`
        : `${owner.label} steered their agent with this message`;
  }
}

/** The requests for this device's agent that wait for Approve or Decline, oldest first. */
export function pendingApprovals(messages: ReadonlyArray<Message>): Message[] {
  return messages.filter(
    (message) =>
      message.agent_request?.state === "Waiting" &&
      message.agent_request.agent_owner.is_self &&
      !message.person.is_self,
  );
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
