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
  DiscussionComposerMode,
  DiscussionVisibility,
  Message,
} from "../../generated/bindings";

/** What the tagged agent does: answer (Ask) or propose changes for review (Edit). */
export type AgentAction = "ask" | "edit";

/**
 * The tag of one draft. It names your own agent; a later task adds a target (another person's agent
 * by person identity, SPEC-018 T9) as a further field. `action` is kept while untagged, so the
 * greyed Ask / Edit control shows what tagging again restores.
 */
export interface AgentTag {
  tagged: boolean;
  action: AgentAction;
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

/** The stored mode of a tag. */
export function modeOfTag(tag: AgentTag): DiscussionComposerMode {
  if (!tag.tagged) return "comment";
  return tag.action === "ask" ? "ask" : "agent";
}

/**
 * Who can read the discussion the box writes in: only you (a specification that is not shared, or
 * a discussion only you can see, SPEC-018 REQ-116.2) or other people too.
 */
export type ComposerAudience = "solo" | "shared";

/**
 * The audience of a discussion with `visibility` in a specification that is shared now or joined
 * (`collaborating`); `null` while the sharing is not known yet.
 */
export function composerAudience(
  visibility: DiscussionVisibility,
  collaborating: boolean | null,
): ComposerAudience | null {
  if (visibility === "OnlyMe") return "solo";
  if (collaborating === null) return null;
  return collaborating ? "shared" : "solo";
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

/** The send button's words (REQ-114.7a); a dimmed tag reads the same. `starting` is a new discussion. */
export function sendLabel(tag: AgentTag, starting: boolean): string {
  if (!tag.tagged) return starting ? "Start" : "Send";
  if (starting) return "Start with agent";
  return tag.action === "ask" ? "Ask agent" : "Edit with agent";
}

/** The label of the Ask / Edit choice. */
export const actionLabels: Readonly<Record<AgentAction, string>> = { ask: "Ask", edit: "Edit" };

/** What the loaded transcript says about your agent's part in the discussion. */
export interface TranscriptEvidence {
  /** The ordinal of your newest message addressed to your agent; `null` when none is loaded. */
  lastAddressed: number | null;
  /** The ordinal of the newest message another person wrote. */
  newestFromOthers: number | null;
  /** The ordinal of the newest message. */
  newest: number | null;
}

/**
 * Reads the evidence from `messages` (in order). A message of yours was addressed to your agent
 * when the core marks it so (`Message.addressed`), or when your agent answered after it (an answer
 * only follows a tagged message; older messages carry no mark).
 */
export function transcriptEvidence(messages: ReadonlyArray<Message>): TranscriptEvidence {
  let lastAddressed: number | null = null;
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
    if (message.addressed?.agent_owner.is_self === true) lastAddressed = message.ordinal;
  }
  return { lastAddressed, newestFromOthers, newest: messages.at(-1)?.ordinal ?? null };
}

/**
 * Whether the tag is shown dimmed (REQ-114.4, `AgentTag.stale`): it is on in a shared discussion
 * and another person wrote after your last message to your agent and after you last confirmed the
 * tag (`acknowledged`: the newest ordinal when you sent, removed or toggled it). Derived, never
 * stored; it never turns the tag off.
 */
export function isTagStale(
  tag: AgentTag,
  audience: ComposerAudience,
  evidence: TranscriptEvidence,
  acknowledged: number | null,
): boolean {
  if (!tag.tagged || audience !== "shared" || evidence.newestFromOthers === null) return false;
  const since = Math.max(evidence.lastAddressed ?? -1, acknowledged ?? -1);
  return since >= 0 && evidence.newestFromOthers > since;
}

/**
 * Whether the message about to be sent brings your agent into a shared discussion for the first
 * time, so it starts with your agent's token (REQ-114.3c). `hasAgentToken` is whether the text
 * already holds one.
 */
export function bringsAgentIn(
  tag: AgentTag,
  audience: ComposerAudience,
  evidence: TranscriptEvidence,
  hasAgentToken: boolean,
): boolean {
  return tag.tagged && audience === "shared" && !hasAgentToken && evidence.lastAddressed === null;
}
