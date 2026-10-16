import protocol from "../../../../renderer/protocol.json";
import type { CodeContextStatus, Message, PersonRef } from "../../generated/bindings";
import { codeLocation } from "../collaboration/codeContextModel";

/**
 * Requests to another person's agent and steering with another person's message, as the transcript
 * presents them (SPEC-018 REQ-115.3, .7; SPEC-020 D6, REQ-130.1). The core decides the outcome of a
 * request, whom an answer replies to and who may steer (`Message.agent_request`, `Message.replies_to`,
 * `ConversationSnapshot.steerable_after_ordinal`); this only words what each reader sees and picks
 * the messages that offer an action.
 */

/** Whether `message` was written by a person (not by an agent). */
function written(message: Message): boolean {
  return message.author === "LocalHuman";
}

/**
 * The request card under a request to another person's agent, as this reader sees it: the owner
 * decides (`decide`: Decline and Approve); everyone else sees that it waits for the owner
 * (`waiting`), that the owner's agent is cooking on it (`cooking`), that the owner declined it, or
 * that the approved run ended without an answer (`unfinished`).
 */
export type RequestCard =
  | { kind: "decide" }
  | { kind: "waiting"; owner: PersonRef }
  | { kind: "cooking"; owner: PersonRef }
  | { kind: "declined" }
  | { kind: "unfinished" };

/** A request in the transcript and the card shown directly under it. */
export interface PlacedRequestCard {
  message: Message;
  card: RequestCard;
}

/**
 * The card of each request in `messages` that has one now, in transcript order. A request has no card
 * once its answer is in the transcript (the answer replies to it), nor on the owner's own screen once
 * approved or unfinished: the owner's agent shows its own "Cooking…" line or its failure. A steer has
 * a status line instead.
 */
export function requestCards(messages: ReadonlyArray<Message>): PlacedRequestCard[] {
  const answered = new Set(
    messages.flatMap((message) => (message.replies_to === null ? [] : [message.replies_to])),
  );
  return messages.flatMap((message): PlacedRequestCard[] => {
    const request = message.agent_request;
    if (request === null || !written(message)) return [];
    const owner = request.agent_owner;
    switch (request.state) {
      case "Waiting":
        if (!owner.is_self) return [{ message, card: { kind: "waiting", owner } }];
        return message.person.is_self ? [] : [{ message, card: { kind: "decide" } }];
      case "Approved":
        return owner.is_self || answered.has(message.id)
          ? []
          : [{ message, card: { kind: "cooking", owner } }];
      case "Declined":
        return [{ message, card: { kind: "declined" } }];
      case "Unfinished":
        return owner.is_self ? [] : [{ message, card: { kind: "unfinished" } }];
      case "Steered":
        return [];
    }
  });
}

/**
 * The quiet line a steered message carries for every reader, or `null` for any other message: what
 * the owner's steer says to the message's author, to the owner and to everyone else.
 */
export function steerStatusText(message: Message): string | null {
  const request = message.agent_request;
  if (request?.state !== "Steered") return null;
  const owner = request.agent_owner;
  if (owner.is_self) return "You steered your agent with this message";
  return message.person.is_self
    ? `${owner.label} steered their agent with your message`
    : `${owner.label} steered their agent with this message`;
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
    description: `Also lets your agent read ${person.label}'s messages`,
  };
}

/**
 * Where the request cards go in the transcript: each directly after its request (a host slot after the
 * message's span). A message that already has a span (`taken`, the suggestions' placement) keeps it;
 * others get the next free span from `firstSpan`. `usedSlots` slots are already placed; a card beyond
 * the renderer's bounds is `unplaced` and shown under the transcript instead.
 */
export function placeRequestCards(
  cards: ReadonlyArray<PlacedRequestCard>,
  taken: ReadonlyMap<string, number>,
  firstSpan: number,
  usedSlots: number,
): {
  spans: Map<string, number>;
  placed: Array<PlacedRequestCard & { spanIndex: number }>;
  unplaced: PlacedRequestCard[];
} {
  const spans = new Map(taken);
  let nextSpan = Math.max(firstSpan, ...Array.from(taken.values(), (span) => span + 1));
  const placed: Array<PlacedRequestCard & { spanIndex: number }> = [];
  const unplaced: PlacedRequestCard[] = [];
  for (const entry of cards) {
    const span = spans.get(entry.message.id) ?? nextSpan;
    // Each card uses a markup slot and a host-control slot, as a suggestion does.
    if (
      span > protocol.limits.maximumSpanIndex ||
      (usedSlots + placed.length + 1) * 2 > protocol.limits.maximumInlineSlots
    ) {
      unplaced.push(entry);
      continue;
    }
    if (!spans.has(entry.message.id)) {
      spans.set(entry.message.id, span);
      nextSpan += 1;
    }
    placed.push({ ...entry, spanIndex: span });
  }
  return { spans, placed, unplaced };
}

/**
 * Where the owner's agent cooks, for the requester's "Cooking…" line, when it differs from the reader's
 * own checkout: "on feature/x @abc1234". `null` when the same, or when either checkout is not known.
 */
export function ownerCheckout(owner: PersonRef, context: CodeContextStatus | null): string | null {
  if (context === null || owner.pin === null) return null;
  const theirs = context.people.find((person) => person.pin === owner.pin);
  const location = theirs === undefined ? null : codeLocation(theirs);
  if (theirs === undefined || location === null || context.you.head_short === null) return null;
  if (theirs.head_short === context.you.head_short && theirs.branch === context.you.branch) return null;
  return `on ${location}`;
}
