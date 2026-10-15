/**
 * The agent tag of a message box (SPEC-018 design §4.1, ADR-002): who the next message is for and
 * what the agent should do. Tagged, the message goes to your agent with Ask or Edit; untagged, it
 * is a plain message. The tag is presentation of the persisted `DiscussionComposerMode` (plain ↔
 * `comment`, Ask ↔ `ask`, Edit ↔ `agent`), which the core submits as `Post`, `Ask` or `Agent`; the
 * core also gives a new draft its audience's default (REQ-114.4). This file holds no rule beyond
 * that mapping and what the loaded transcript shows.
 * Typed shortcuts that change the tag are in `agentAddressing.ts`.
 */
import type {
  AgentModeUnavailableReason,
  DiscussionAudience,
  DiscussionComposerMode,
  Message,
  PersonRef,
} from "../../generated/bindings";

/** What the tagged agent does: answer (Ask) or propose changes for review (Edit). */
export type AgentAction = "ask" | "edit";

/**
 * The tag of one draft. It names your own agent, or another person's when `owner` is set (REQ-115.2):
 * that message is a plain Post marked for the owner's agent, so it is stored as a plain draft (`comment`)
 * and runs nothing here. `action` is kept while untagged, so the greyed Ask / Edit control shows what
 * tagging again restores. `owner` is only ever set while `tagged`.
 */
export interface AgentTag {
  tagged: boolean;
  action: AgentAction;
  /** Whose agent is tagged when it is another person's; absent for your own. */
  owner?: PersonRef;
}

/** The tag a stored mode stands for; `untaggedAction` is what a plain draft shows greyed. */
export function tagOfMode(mode: DiscussionComposerMode, untaggedAction: AgentAction = "ask"): AgentTag {
  switch (mode) {
    case "comment":
      return { tagged: false, action: untaggedAction };
    case "ask":
      return { tagged: true, action: "ask" };
    case "agent":
      return { tagged: true, action: "edit" };
  }
}

/**
 * The tag of a draft: another person's agent when `requestOwner` names one (the composer session
 * holds it, as no stored mode can), otherwise the tag of the stored `mode`.
 */
export function tagOfDraft(
  mode: DiscussionComposerMode,
  untaggedAction: AgentAction,
  requestOwner: PersonRef | null,
): AgentTag {
  if (requestOwner !== null) return { tagged: true, action: untaggedAction, owner: requestOwner };
  return tagOfMode(mode, untaggedAction);
}

/** The stored mode of a tag; another person's agent is a plain post to the core. */
export function modeOfTag(tag: AgentTag): DiscussionComposerMode {
  if (!tag.tagged || tag.owner !== undefined) return "comment";
  return tag.action === "ask" ? "ask" : "agent";
}

/** The tooltip of the greyed Edit choice, from the core's reason; `null` while Edit is offered. */
export function editUnavailableWording(reason: AgentModeUnavailableReason | null): string | null {
  switch (reason) {
    case null:
      return null;
    case "SharedDiscussionRequired":
      return "Edits need a shared discussion";
  }
}

/** "‹Name›'s agent", as the transcript labels (D8) and the chip name another person's agent. */
export function agentOf(owner: PersonRef): string {
  return `${owner.label}'s agent`;
}

/**
 * The send button's words (REQ-114.7a); a dimmed tag reads the same. `starting` is a new discussion.
 * Another person's agent reads "Ask ‹Name›'s agent" or "Edit with ‹Name›'s agent" (a request can
 * only be sent into an existing discussion).
 */
export function sendLabel(tag: AgentTag, starting: boolean): string {
  if (!tag.tagged) return starting ? "Start" : "Send";
  if (tag.owner !== undefined) {
    return tag.action === "ask" ? `Ask ${agentOf(tag.owner)}` : `Edit with ${agentOf(tag.owner)}`;
  }
  if (starting) return "Start with agent";
  return tag.action === "ask" ? "Ask agent" : "Edit with agent";
}

/** The label of the Ask / Edit choice. */
export const actionLabels: Readonly<Record<AgentAction, string>> = { ask: "Ask", edit: "Edit" };

/** What the loaded transcript says about your agent's part in the discussion. */
export interface TranscriptEvidence {
  /** The ordinal of your newest message addressed to your agent; `null` when none is loaded. */
  lastAddressed: number | null;
  /** The ordinal of your newest message addressed to each other person's agent, by the owner's person id. */
  lastRequested: ReadonlyMap<string, number>;
  /** The ordinal of the newest message another person wrote. */
  newestFromOthers: number | null;
  /** The ordinal of the newest message. */
  newest: number | null;
}

/**
 * Reads the evidence from `messages` (in order). A message of yours was addressed to your agent
 * when the core marks it so (`Message.addressed`), or when your agent answered after it (an answer
 * only follows a tagged message; older messages carry no mark). A message marked for another
 * person's agent counts for that agent only.
 */
export function transcriptEvidence(messages: ReadonlyArray<Message>): TranscriptEvidence {
  let lastAddressed: number | null = null;
  const lastRequested = new Map<string, number>();
  let newestFromOthers: number | null = null;
  let lastOwn: number | null = null;
  for (const message of messages) {
    const human = message.author === "LocalHuman";
    if (!message.person.is_self) {
      if (human) newestFromOthers = message.ordinal;
      continue;
    }
    if (!human) {
      if (lastOwn !== null) lastAddressed = lastOwn;
      continue;
    }
    lastOwn = message.ordinal;
    const owner = message.addressed?.agent_owner;
    if (owner?.is_self === true) lastAddressed = message.ordinal;
    else if (owner !== undefined) lastRequested.set(owner.id, message.ordinal);
  }
  return { lastAddressed, lastRequested, newestFromOthers, newest: messages.at(-1)?.ordinal ?? null };
}

/**
 * Whether the tag is shown dimmed (REQ-114.4, `AgentTag.stale`): it is on in a shared discussion
 * and another person wrote after your last message to the tagged agent and after you last confirmed the
 * tag (`acknowledged`: the newest ordinal when you sent, removed or toggled it). Derived, never
 * stored; it never turns the tag off.
 */
export function isTagStale(
  tag: AgentTag,
  audience: DiscussionAudience,
  evidence: TranscriptEvidence,
  acknowledged: number | null,
): boolean {
  if (!tag.tagged || audience !== "Shared" || evidence.newestFromOthers === null) return false;
  const last =
    tag.owner === undefined ? evidence.lastAddressed : (evidence.lastRequested.get(tag.owner.id) ?? null);
  const since = Math.max(last ?? -1, acknowledged ?? -1);
  return since >= 0 && evidence.newestFromOthers > since;
}

/**
 * Whether the message about to be sent brings your agent into a shared discussion for the first
 * time, so it starts with your agent's token (REQ-114.3c). `hasAgentToken` is whether the text
 * already holds one.
 */
export function bringsAgentIn(
  tag: AgentTag,
  audience: DiscussionAudience,
  evidence: TranscriptEvidence,
  hasAgentToken: boolean,
): boolean {
  return (
    tag.tagged &&
    tag.owner === undefined &&
    audience === "Shared" &&
    !hasAgentToken &&
    evidence.lastAddressed === null
  );
}
