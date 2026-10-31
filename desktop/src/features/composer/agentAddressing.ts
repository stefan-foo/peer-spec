/**
 * The one place that maps what the person types or chooses to the To chip (SPEC-020 D2, REQ-128.4):
 * typed `/ask`, `/chat` and `/agent` at the start, `/ask` anywhere as a word of its own, a typed
 * `@agent`, the `@` and `/` suggestions, Alt+1 and Shift+Tab. `/chat`, `/agent` and `@agent` set
 * To and remove the command text; `/design` stays visible and requests edits from your agent. No
 * agent token is written. `/ask` stays visible too: a message whose text holds it is answer only
 * ({@link answersOnly}), and typing or choosing it sends the message to your agent when To was
 * Chat; Shift+Tab and the To menu add or remove it. `@person` only mentions. Every function returns the new text and choice together; the composer session applies
 * both. Tokens of people come encoded by the core (`encode_peer_token`).
 */
import type { EncodedPeerToken, PersonRef } from "../../generated/bindings";
import { isCompactCommand } from "./compactCommand";
import { type ComposerRecipient, chat, ownAgent, personAgent } from "./recipient";
import { type Projection, insertionForPeer, mentionAt, replaceRange } from "./mentionProjection";

/** A draft's text, who it goes to and whether it asks for an answer only. */
export interface Addressed {
  projection: Projection;
  to: ComposerRecipient;
  /** `/ask`: the next message is answered, never turned into a change (D2); see {@link answersOnly}. */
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
const typedCommand = /^\/(chat|agent|design)\s/;
/** `/design` at the very start, ended by whitespace. */
const typedDesign = /^\/design(?=\s)/;
const askWord = "/ask";
/** `/ask` as a word of its own: at the start or after a space and ended by one (`/asks` stays text). */
const typedAsk = /(?:^|\s)\/ask(?=\s)/g;

/** `start..end` removed, with one space after it when it stood at the start or after a space. */
function removeTyped(projection: Projection, start: number, end: number): Projection {
  const before = start === 0 || /\s/u.test(projection.text.charAt(start - 1));
  const through = before && projection.text.charAt(end) === " " ? end + 1 : end;
  return replaceRange(projection, start, through, { text: "", mentions: [] });
}

/** Where `/ask` stands as a word of its own in `projection`, outside a person's token. */
function askWords(projection: Projection): number[] {
  if (!projection.text.includes(askWord)) return [];
  return [...projection.text.matchAll(typedAsk)]
    .map((match) => match.index + match[0].length - askWord.length)
    .filter((start) => mentionAt(projection, start) === undefined);
}

/** Whether the text asks for an answer only: it holds `/ask` as a word of its own. */
export function answersOnly(projection: Projection): boolean {
  return askWords(projection).length > 0;
}

/** A run `start..end` of the displayed text. */
export interface TextSpan {
  start: number;
  end: number;
}

/**
 * The words of the text that act as commands, in order, for the composer to highlight like an
 * extension command's mention: `/ask` anywhere as a word of its own, a leading `/design` when
 * `designs` keeps it, and the draft that is `/compact` alone when `compacts` lets it act. `/chat` and
 * `/agent` leave no text, so they have no span. A mention's own text never counts.
 */
export function commandSpans(
  projection: Projection,
  options: { designs: boolean; compacts: boolean },
): TextSpan[] {
  const spans = askWords(projection).map((start) => ({ start, end: start + askWord.length }));
  const design = options.designs && projection.text.startsWith("/") ? typedDesign.exec(projection.text) : null;
  if (design !== null && mentionAt(projection, 0) === undefined) {
    spans.push({ start: 0, end: design[0].length });
  }
  const compact = options.compacts && isCompactCommand(projection.text);
  if (compact) {
    const start = projection.text.indexOf("/");
    spans.push({ start, end: start + projection.text.trim().length });
  }
  return spans.sort((first, second) => first.start - second.start);
}

/** `projection` without its `/ask` words (each with the space after it). */
export function withoutAsk(projection: Projection): Projection {
  return askWords(projection)
    .reverse()
    .reduce((text, start) => removeTyped(text, start, start + askWord.length), projection);
}

/**
 * The draft after the person edited its text to `next`: a typed `/chat ` or `/agent ` at the start
 * becomes its command. `/design` stays in the text and requests editing when designs are
 * available. A typed `/ask` stays where it is; when it first appears it sends the message to your
 * agent if To was Chat. A typed `@agent` sets To to your agent. Runs on every keystroke, so the
 * patterns are tried only when their first characters are there.
 */
export function addressEdit(previous: Addressed, next: Projection, designs = true): Addressed {
  const answerOnly = answersOnly(next);
  const state = {
    projection: next,
    answerOnly,
    to: answerOnly && !previous.answerOnly && previous.to.kind === "chat" ? ownAgent : previous.to,
  };
  const command = next.text.startsWith("/") ? typedCommand.exec(next.text) : null;
  if (
    command !== null &&
    (command[1] !== "design" || (designs && !/^\/design\s/u.test(previous.projection.text))) &&
    mentionAt(next, 0) === undefined
  ) {
    return chooseCommand(state, command[1] as AgentCommand, 0, command[0].length);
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
 * A command chosen (or typed) for `start..end` at the start. `/chat` and `/agent` set To and leave
 * the text; `/chat` also drops `/ask`. `/ask` stays in the text and asks for an answer only, from
 * your agent unless another agent is To. `/design` stays in the text and requests editing from your
 * own agent, so it drops `/ask`.
 */
export function chooseCommand(
  state: Addressed,
  command: AgentCommand,
  start: number,
  end: number,
): Addressed {
  if (command === "design") {
    return {
      projection: withoutAsk(replaceRange(state.projection, start, end, { text: "/design ", mentions: [] })),
      to: ownAgent,
      answerOnly: false,
    };
  }
  if (command === "ask") {
    const projection = replaceRange(state.projection, start, end, { text: `${askWord} `, mentions: [] });
    return { projection, to: state.to.kind === "chat" ? ownAgent : state.to, answerOnly: true };
  }
  const projection = replaceRange(state.projection, start, end, { text: "", mentions: [] });
  return command === "chat"
    ? { projection: withoutAsk(projection), to: chat, answerOnly: false }
    : { projection, to: ownAgent, answerOnly: state.answerOnly };
}

/**
 * Shift+Tab and the To menu's Answer only: a message to an agent switches between continuing with the
 * agent (it may change things) and asking it for an answer only, by adding `/ask ` at the start or
 * removing every `/ask`. Chat has no mode.
 */
export function toggleAnswerOnly(state: Addressed): Addressed {
  if (state.to.kind === "chat") return state;
  return state.answerOnly
    ? { ...state, projection: withoutAsk(state.projection), answerOnly: false }
    : chooseCommand(state, "ask", 0, 0);
}

/** Alt+1: Chat goes to your agent; anything else goes to Chat, without `/ask`. */
export function toggleChat(state: Addressed): Addressed {
  return state.to.kind === "chat"
    ? { ...state, to: ownAgent }
    : { projection: withoutAsk(state.projection), to: chat, answerOnly: false };
}
