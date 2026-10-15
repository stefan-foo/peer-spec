/**
 * The one place that maps what the person types or chooses to the agent tag (SPEC-018 design §4.1,
 * REQ-114.3, 3a): typed `@agent`, `/ask` and `/edit`, the `@` and `/` suggestions, the chip, its ✕
 * and Alt+1–3. It keeps the agent token in the text and the chip in sync: at most one agent token,
 * deleting it turns the tag off, ✕ removes it, and tagging from the chip or a shortcut adds none.
 * Ask / Edit is set only here, never by the token's position. Every function returns the new text
 * and tag together; the composer session applies both. Tokens come encoded by the core
 * (`encode_peer_token`); until your agent's token is known (`agentToken` is `null`) nothing inserts
 * one and a typed `@agent` stays text.
 */
import type { EncodedPeerToken } from "../../generated/bindings";
import type { AgentAction, AgentTag } from "./agentTag";
import {
  type Insertion,
  type Projection,
  insertionForPeer,
  mentionAt,
  replaceRange,
} from "./mentionProjection";

/** A draft's text and tag, and your agent's token as the core encoded it (`null` until known). */
export interface Addressed {
  projection: Projection;
  tag: AgentTag;
  agentToken: EncodedPeerToken | null;
}

/** The `/` commands at the start of a message, with their one-line description (REQ-114.3). */
export const agentCommands: ReadonlyArray<{ command: AgentAction; name: string; description: string }> = [
  { command: "ask", name: "/ask", description: "Ask your agent about this" },
  { command: "edit", name: "/edit", description: "Ask your agent to propose changes for review" },
];

/** Whether the text holds the agent token. */
export function hasAgentToken(projection: Projection): boolean {
  return projection.mentions.some((mention) => mention.peer?.kind === "agent");
}

/** Tagging by the token: Ask, unless Edit is already selected (REQ-114.3). */
function taggedByToken(tag: AgentTag): AgentTag {
  return { tagged: true, action: tag.tagged ? tag.action : "ask" };
}

/**
 * `start..end` replaced by a token. Its trailing space is left out when `trim` asks (a typed
 * `@agent` keeps what ended it) or a space already follows.
 */
function insertToken(
  projection: Projection,
  start: number,
  end: number,
  insertion: Insertion,
  trim = false,
): Projection {
  const spaced = trim || /^\s/u.test(projection.text.slice(end, end + 1));
  const text = spaced ? insertion.text.trimEnd() : insertion.text;
  return replaceRange(projection, start, end, { text, mentions: insertion.mentions });
}

/** `start..end` replaced by your agent's token, or by nothing when the text holds one or it is unknown. */
function withAgentToken(state: Addressed, start: number, end: number): Projection {
  const { projection, agentToken } = state;
  if (hasAgentToken(projection) || agentToken === null) {
    return replaceRange(projection, start, end, { text: "", mentions: [] });
  }
  return insertToken(projection, start, end, insertionForPeer(agentToken, true));
}

/** The text without its agent token (and the space after it). */
function withoutAgentToken(projection: Projection): Projection {
  const token = projection.mentions.find((mention) => mention.peer?.kind === "agent");
  if (token === undefined) return projection;
  const end = projection.text.charAt(token.end) === " " ? token.end + 1 : token.end;
  return replaceRange(projection, token.start, end, { text: "", mentions: [] });
}

const agentWord = "@agent";
/** A typed `@agent` ended by a space or punctuation (so `@agents` and `@agent-x` stay text). */
const typedAgent = /(?:^|[\s(])@agent(?=[\s.,!?:;)])/g;
/** A typed `/ask` or `/edit` at the very start, ended by a space. */
const typedCommand = /^\/(ask|edit)\s/;

/**
 * The draft after the person edited its text from `previous.projection` to `next`: a deleted agent
 * token turns the tag off; a typed `/ask ` or `/edit ` at the start becomes the command; a typed
 * `@agent` becomes the agent token and tags your agent. Runs on every keystroke, so the patterns
 * are tried only when their first characters are there.
 */
export function addressEdit(previous: Addressed, next: Projection): Addressed {
  const { tag, agentToken } = previous;
  if (hasAgentToken(previous.projection) && !hasAgentToken(next)) {
    return { projection: next, tag: { ...tag, tagged: false }, agentToken };
  }
  const command = next.text.startsWith("/") ? typedCommand.exec(next.text) : null;
  if (command !== null && mentionAt(next, 0) === undefined) {
    const action = command[1] === "edit" ? "edit" : "ask";
    return chooseCommand({ projection: next, tag, agentToken }, action, 0, command[0].length);
  }
  if (agentToken !== null && next.text.includes(agentWord) && !hasAgentToken(next)) {
    for (const match of next.text.matchAll(typedAgent)) {
      const start = match.index + match[0].length - agentWord.length;
      if (mentionAt(next, start) !== undefined) continue;
      return chooseAgent({ projection: next, tag, agentToken }, start, start + agentWord.length, true);
    }
  }
  return { projection: next, tag, agentToken };
}

/**
 * "Agent" chosen from the `@` list for the typed `start..end`: your agent's token where it was
 * typed, and your agent tagged. A typed `@agent` passes the word alone (`typed`), so the space or
 * punctuation that ended it stays as it is.
 */
export function chooseAgent(state: Addressed, start: number, end: number, typed = false): Addressed {
  const { agentToken } = state;
  const projection =
    typed && agentToken !== null && !hasAgentToken(state.projection)
      ? insertToken(state.projection, start, end, insertionForPeer(agentToken, true), true)
      : typed
        ? state.projection
        : withAgentToken(state, start, end);
  return { projection, tag: taggedByToken(state.tag), agentToken };
}

/**
 * A person chosen from the `@` list for the typed `start..end`: their token as the core encoded it,
 * which runs nothing.
 */
export function choosePerson(
  state: Addressed,
  start: number,
  end: number,
  token: EncodedPeerToken,
): Addressed {
  return { ...state, projection: insertToken(state.projection, start, end, insertionForPeer(token, false)) };
}

/**
 * `/ask` or `/edit` chosen (or typed) for `start..end` at the start: the command leaves the text and
 * tags your agent with that action. `/edit` puts the agent token at the start unless one is in the
 * text; `/ask` adds none.
 */
export function chooseCommand(state: Addressed, action: AgentAction, start: number, end: number): Addressed {
  const tag: AgentTag = { tagged: true, action };
  const projection =
    action === "ask"
      ? replaceRange(state.projection, start, end, { text: "", mentions: [] })
      : withAgentToken(state, start, end);
  return { projection, tag, agentToken: state.agentToken };
}

/** The chip pressed or Alt+1: tags your agent without a token, or (like ✕) removes the tag and its token. */
export function toggleTag(state: Addressed): Addressed {
  if (state.tag.tagged) {
    return {
      ...state,
      projection: withoutAgentToken(state.projection),
      tag: { ...state.tag, tagged: false },
    };
  }
  return { ...state, tag: { ...state.tag, tagged: true } };
}

/** Ask or Edit chosen in the bar, or Alt+2 / Alt+3: tags your agent if needed, adds no token. */
export function selectAction(state: Addressed, action: AgentAction): Addressed {
  return { ...state, tag: { tagged: true, action } };
}

/** The text with your agent's token at its start, for the message that brings your agent in (REQ-114.3c). */
export function leadWithAgentToken(projection: Projection, agentToken: EncodedPeerToken): Projection {
  if (hasAgentToken(projection)) return projection;
  return replaceRange(projection, 0, 0, insertionForPeer(agentToken, true));
}
