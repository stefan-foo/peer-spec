/**
 * The one place that maps what the person types or chooses to the To chip (SPEC-020 D2, REQ-128.4):
 * typed `/ask`, `/chat` and `/agent` at the start, `/ask` anywhere as a word of its own, a typed
 * `@agent`, the `@` and `/` suggestions, Alt+1 and Shift+Tab. A command or `@agent` sets To and
 * removes the command text; `/design` stays visible and requests edits from your agent. No agent
 * token is written. `/ask` makes
 * the next message answer only (and sends it to your agent when To was Chat); `@person` only
 * mentions. Every function returns the new text and choice together; the composer session applies
 * both. Tokens of people come encoded by the core (`encode_peer_token`).
 */
import type { EncodedPeerToken, PersonRef } from "../../generated/bindings";
import { type ComposerRecipient, chat, ownAgent, personAgent } from "./recipient";
import { type Projection, insertionForPeer, mentionAt, replaceRange } from "./mentionProjection";

/** A draft's text, who it goes to and whether it asks for an answer only. */
export interface Addressed {
  projection: Projection;
  to: ComposerRecipient;
  /** `/ask`: the next message is answered, never turned into a change (D2). */
  answerOnly: boolean;
}

/** The `/` commands at the start of a message. */
export type AgentCommand = "ask" | "chat" | "agent" | "design";

/** The `/` commands, with their one-line description. */
export const agentCommands: ReadonlyArray<{ command: AgentCommand; name: string; description: string }> = [
  { command: "ask", name: "/ask", description: "Answer only, never change" },
  { command: "chat", name: "/chat", description: "Send to the people here" },
  { command: "agent", name: "/agent", description: "Send to your agent" },
  { command: "design", name: "/design", description: "Design screens and flows on a canvas" },
];

const agentWord = "@agent";
/** A typed `@agent` ended by a space or punctuation (so `@agents` and `@agent-x` stay text). */
const typedAgent = /(?:^|[\s(])@agent(?=[\s.,!?:;)])/g;
/** A typed command at the very start, ended by a space. */
const typedCommand = /^\/(ask|chat|agent|design)\s/;
const askWord = "/ask";
/** A typed `/ask` anywhere as a word of its own: after a space and ended by one (`/asks` stays text). */
const typedAsk = /(?:^|\s)\/ask(?=\s)/g;

/** `start..end` removed, with one space after it when it stood at the start or after a space. */
function removeTyped(projection: Projection, start: number, end: number): Projection {
  const before = start === 0 || /\s/u.test(projection.text.charAt(start - 1));
  const through = before && projection.text.charAt(end) === " " ? end + 1 : end;
  return replaceRange(projection, start, through, { text: "", mentions: [] });
}

/**
 * The draft after the person edited its text to `next`: a typed `/ask `, `/chat ` or `/agent ` at
 * the start becomes its command. `/design` stays in the text and requests editing when designs
 * are available. `/ask ` typed anywhere else is also a command; a
 * typed `@agent` sets To to your agent. Runs on every keystroke, so the patterns are tried only when
 * their first characters are there.
 */
export function addressEdit(previous: Addressed, next: Projection, designs = true): Addressed {
  const state = { ...previous, projection: next };
  const command = next.text.startsWith("/") ? typedCommand.exec(next.text) : null;
  if (
    command !== null &&
    (command[1] !== "design" || (designs && !/^\/design\s/u.test(previous.projection.text))) &&
    mentionAt(next, 0) === undefined
  ) {
    return chooseCommand(state, command[1] as AgentCommand, 0, command[0].length);
  }
  if (next.text.includes(askWord)) {
    for (const match of next.text.matchAll(typedAsk)) {
      const start = match.index + match[0].length - askWord.length;
      if (mentionAt(next, start) !== undefined) continue;
      return {
        ...chooseCommand(state, "ask", start, start),
        projection: removeTyped(next, start, start + askWord.length),
      };
    }
  }
  if (next.text.includes(agentWord)) {
    for (const match of next.text.matchAll(typedAgent)) {
      const start = match.index + match[0].length - agentWord.length;
      if (mentionAt(next, start) !== undefined) continue;
      return chooseAgent(state, start, start + agentWord.length);
    }
  }
  return state;
}

/** Your agent chosen from the `@` list (or typed `@agent`) for `start..end`: To is your agent and the text goes. */
export function chooseAgent(state: Addressed, start: number, end: number): Addressed {
  return { ...state, projection: removeTyped(state.projection, start, end), to: ownAgent };
}

/** Another person's agent chosen from the `@` list for `start..end`: To is that agent and the text goes. */
export function chooseOtherAgent(state: Addressed, start: number, end: number, owner: PersonRef): Addressed {
  return { ...state, projection: removeTyped(state.projection, start, end), to: personAgent(owner) };
}

/** A person chosen from the `@` list for `start..end`: their token as the core encoded it, which only mentions. */
export function choosePerson(
  state: Addressed,
  start: number,
  end: number,
  token: EncodedPeerToken,
): Addressed {
  const insertion = insertionForPeer(token);
  const spaced = /^\s/u.test(state.projection.text.slice(end, end + 1));
  const text = spaced ? insertion.text.trimEnd() : insertion.text;
  return {
    ...state,
    projection: replaceRange(state.projection, start, end, { text, mentions: insertion.mentions }),
  };
}

/**
 * A command chosen (or typed) for `start..end` at the start; it leaves the text. `/chat` and
 * `/agent` set To; `/ask` asks for an answer only, from your agent unless another agent is To.
 * `/design` keeps the command visible and requests editing from your own agent.
 */
export function chooseCommand(
  state: Addressed,
  command: AgentCommand,
  start: number,
  end: number,
): Addressed {
  if (command === "design") {
    return {
      projection: replaceRange(state.projection, start, end, { text: "/design ", mentions: [] }),
      to: ownAgent,
      answerOnly: false,
    };
  }
  const projection = replaceRange(state.projection, start, end, { text: "", mentions: [] });
  switch (command) {
    case "chat":
      return { projection, to: chat, answerOnly: false };
    case "agent":
      return { projection, to: ownAgent, answerOnly: state.answerOnly };
    case "ask":
      return { projection, to: state.to.kind === "chat" ? ownAgent : state.to, answerOnly: true };
  }
}

/**
 * Shift+Tab and the To menu's Answer only: a message to an agent switches between continuing with the
 * agent (it may change things) and asking it for an answer only. Chat has no mode.
 */
export function toggleAnswerOnly(state: Addressed): Addressed {
  return state.to.kind === "chat" ? state : { ...state, answerOnly: !state.answerOnly };
}

/** Alt+1: Chat goes to your agent; anything else goes to Chat. */
export function toggleChat(state: Addressed): Addressed {
  return state.to.kind === "chat" ? { ...state, to: ownAgent } : { ...state, to: chat, answerOnly: false };
}
