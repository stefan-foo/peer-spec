/**
 * Who the next message goes to: the composer's To chip (SPEC-020 D1, REQ-128). The choice is the
 * core's stored `ComposerRecipient` (Chat, your agent or another person's agent), kept per discussion
 * until changed. What a message to each does, which other people's agents a discussion offers and
 * why one cannot take a message now are the core's answers (`composer_state`); this file only
 * words them and builds the To menu from them.
 */
import type {
  ComposerRecipient,
  DiscussionAudience,
  PersonAgent,
  PersonRef,
  RecipientUnavailable,
} from "../../generated/bindings";
import { personAgentLabel } from "../discussions/discussionModel";

export type { ComposerRecipient };

export const chat: ComposerRecipient = { kind: "chat" };
export const ownAgent: ComposerRecipient = { kind: "own_agent" };

/** Another person's agent as a recipient. */
export function personAgent(person: Pick<PersonRef, "id">): ComposerRecipient {
  return { kind: "person_agent", person_id: person.id };
}

export function sameRecipient(left: ComposerRecipient, right: ComposerRecipient): boolean {
  if (left.kind === "person_agent" && right.kind === "person_agent")
    return left.person_id === right.person_id;
  return left.kind === right.kind;
}

/** What the To chip calls Chat: "Note" while only you read the discussion (D1). */
export function chatName(audience: DiscussionAudience): string {
  return audience === "Shared" ? "Chat" : "Note";
}

/** Whether a message to `to` can ask for an answer only; Chat runs no agent, and the second agent only answers. */
export function offersAnswerOnly(to: ComposerRecipient): boolean {
  return to.kind === "own_agent" || to.kind === "person_agent";
}

/** Why another person's agent cannot take a message now, as the composer says it (REQ-128.5). */
export function recipientUnavailableText(reason: RecipientUnavailable): string {
  if (reason === "NotInDiscussion") return "That person is not in this discussion";
  if (reason === "NoSecondAgent") return "The second agent is no longer in this discussion";
  if ("Offline" in reason) return `${reason.Offline.person.label} is offline`;
  return `${reason.NotIntroduced.person.label} has not brought an agent here yet`;
}

/** One entry of the To menu. */
export interface RecipientChoice {
  to: ComposerRecipient;
  label: string;
  /** Why it cannot be chosen now; the entry stays listed (REQ-128.5). */
  unavailable: string | null;
  /** The owner whose colour tints the entry; absent for Chat and your agent. */
  owner?: PersonRef;
}

/**
 * The To menu (D1): Chat, your agent, the discussion's second agent by its model's name
 * (`secondAgent`) and every other person's agent the core offers, always listed and disabled with
 * the reason while it cannot be reached. A project discussion always goes to an agent of yours, so
 * it offers nothing else.
 */
export function recipientChoices(
  audience: DiscussionAudience,
  agents: ReadonlyArray<PersonAgent>,
  inProject: boolean,
  secondAgent: string | null = null,
): RecipientChoice[] {
  const own: RecipientChoice[] = [{ to: ownAgent, label: "Your agent", unavailable: null }];
  if (secondAgent !== null) own.push({ to: { kind: "second_agent" }, label: secondAgent, unavailable: null });
  if (inProject) return own;
  return [
    { to: chat, label: chatName(audience), unavailable: null },
    ...own,
    ...agents.map((agent) => ({
      to: personAgent(agent.person),
      label: personAgentLabel(agent.person),
      unavailable: agent.unavailable === null ? null : recipientUnavailableText(agent.unavailable),
      owner: agent.person,
    })),
  ];
}

/** The agent's owner a recipient names among `agents`; `null` for Chat, your agent or a person not offered. */
export function ownerOf(to: ComposerRecipient, agents: ReadonlyArray<PersonAgent>): PersonRef | null {
  if (to.kind !== "person_agent") return null;
  return agents.find((agent) => agent.person.id === to.person_id)?.person ?? null;
}

/** The chip's text for a recipient. */
export function recipientName(
  to: ComposerRecipient,
  agents: ReadonlyArray<PersonAgent>,
  audience: DiscussionAudience,
  secondAgent: string | null = null,
): string {
  switch (to.kind) {
    case "chat":
      return chatName(audience);
    case "own_agent":
      return "Your agent";
    case "second_agent":
      return secondAgent ?? "Second agent";
    case "person_agent": {
      const owner = ownerOf(to, agents);
      return owner === null ? "Another person's agent" : personAgentLabel(owner);
    }
  }
}
