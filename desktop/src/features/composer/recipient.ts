/**
 * Who the next message goes to: the composer's To chip (SPEC-020 D1, REQ-128). The choice is the
 * core's stored `ComposerRecipient` (Chat, your agent or another person's agent), kept per discussion
 * until changed. Only your own agent runs on this device: Chat posts and runs nothing, and a message
 * for another person's agent is posted marked for it (SPEC-018 REQ-115.2). Whether that agent can be
 * reached now (its owner present, the agent brought in) is judged here from the discussion's
 * introduced agents and presence; this file holds no other rule.
 */
import type {
  AgentRequestFor,
  ComposerRecipient,
  DiscussionAudience,
  FollowUpMode,
  Message,
  PersonRef,
  SubmitMode,
} from "../../generated/bindings";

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

/** "‹Name›'s agent", as the transcript labels and the To chip name another person's agent. */
export function agentOf(owner: Pick<PersonRef, "label">): string {
  return `${owner.label}'s agent`;
}

/** What the To chip calls Chat: "Note" while only you read the discussion (D1). */
export function chatName(audience: DiscussionAudience): string {
  return audience === "Shared" ? "Chat" : "Note";
}

/** Another person the To chip can offer, with what keeps their agent out of reach now. */
export interface AgentOwner {
  person: PersonRef;
  /** The owner brought their agent into this discussion (SPEC-018 REQ-115.1). */
  introduced: boolean;
  /** The owner is not present (REQ-115.6). */
  offline: boolean;
}

/** Why `owner`'s agent cannot take a message now, or `null` when it can (REQ-128.5). */
export function agentUnavailable(owner: AgentOwner): string | null {
  if (owner.offline) return `${owner.person.label} is offline`;
  if (!owner.introduced) return `${owner.person.label} has not brought an agent here yet`;
  return null;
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
 * The To menu (D1): Chat, your agent and, in a shared discussion, every other person's agent,
 * always listed and disabled with the reason while it cannot be reached. A project discussion
 * always goes to your agent, so it offers nothing else.
 */
export function recipientChoices(
  audience: DiscussionAudience,
  owners: ReadonlyArray<AgentOwner>,
  inProject: boolean,
): RecipientChoice[] {
  const own: RecipientChoice = { to: ownAgent, label: "Your agent", unavailable: null };
  if (inProject) return [own];
  return [
    { to: chat, label: chatName(audience), unavailable: null },
    own,
    ...(audience === "Shared" ? owners : []).map((owner) => ({
      to: personAgent(owner.person),
      label: agentOf(owner.person),
      unavailable: agentUnavailable(owner),
      owner: owner.person,
    })),
  ];
}

/** The owner named by a recipient among `owners`; `null` for Chat, your agent or a person not known here. */
export function ownerOf(to: ComposerRecipient, owners: ReadonlyArray<AgentOwner>): AgentOwner | null {
  if (to.kind !== "person_agent") return null;
  return owners.find((owner) => owner.person.id === to.person_id) ?? null;
}

/**
 * Why the stored recipient cannot take the next message, or `null` when it can: another person's
 * agent whose owner is offline, has not brought it in, or is not a person of this discussion.
 */
export function recipientUnavailable(
  to: ComposerRecipient,
  owners: ReadonlyArray<AgentOwner>,
  audience: DiscussionAudience,
): string | null {
  if (to.kind !== "person_agent") return null;
  const owner = ownerOf(to, owners);
  if (owner === null || audience !== "Shared") return "That person is not in this discussion";
  return agentUnavailable(owner);
}

/** The chip's text for a recipient. */
export function recipientName(
  to: ComposerRecipient,
  owners: ReadonlyArray<AgentOwner>,
  audience: DiscussionAudience,
): string {
  switch (to.kind) {
    case "chat":
      return chatName(audience);
    case "own_agent":
      return "Your agent";
    case "person_agent": {
      const owner = ownerOf(to, owners);
      return owner === null ? "Another person's agent" : agentOf(owner.person);
    }
  }
}

/**
 * The message that makes the To chip offer "Switch to Chat" (SCN-393), or `null`: in a shared
 * discussion with To on your agent, the newest message another person wrote after your last
 * message to your agent. To itself stays on your agent; the offer is keyed by that message, so it
 * goes when you send to your agent again and a dismissal holds until someone writes again.
 */
export function switchToChatOffer(
  to: ComposerRecipient,
  audience: DiscussionAudience,
  messages: ReadonlyArray<Pick<Message, "id" | "author" | "person" | "addressed">>,
): string | null {
  if (to.kind !== "own_agent" || audience !== "Shared") return null;
  let sentToAgent = false;
  let offer: string | null = null;
  for (const message of messages) {
    if (message.author !== "LocalHuman") continue;
    if (message.person.is_self) {
      if (message.addressed?.agent_owner.is_self === true) {
        sentToAgent = true;
        offer = null;
      }
    } else if (sentToAgent) {
      offer = message.id;
    }
  }
  return offer;
}

/** What the core is asked to do with one message (frozen at the send). */
export interface Submission {
  mode: SubmitMode;
  /** The follow-up mode while the discussion's own turn runs; `null` when nothing here runs. */
  followUp: FollowUpMode | null;
  /** The message is posted for another person's agent. */
  requestFor: AgentRequestFor | null;
}

/**
 * How a message to `to` is submitted (D2): your agent gets a Request edit turn (`Agent`), or an
 * Answer turn (`Ask`) under `/ask` or where the core offers no edits (`answerOnly`); another
 * person's agent gets a plain post marked with the same action; Chat is a plain post.
 */
export function submissionOf(to: ComposerRecipient, answerOnly: boolean): Submission {
  switch (to.kind) {
    case "chat":
      return { mode: "Post", followUp: null, requestFor: null };
    case "own_agent":
      return answerOnly
        ? { mode: "Ask", followUp: "Ask", requestFor: null }
        : { mode: "Agent", followUp: "Agent", requestFor: null };
    case "person_agent":
      return {
        mode: "Post",
        followUp: null,
        requestFor: { person_id: to.person_id, action: answerOnly ? "ask" : "edit" },
      };
  }
}
