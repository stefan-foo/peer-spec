import { describe, expect, it } from "vitest";

import type {
  AgentRequestState,
  CodeContextStatus,
  Message,
  PersonContext,
  PersonRef,
} from "../../generated/bindings";
import {
  alwaysAllowLabel,
  canSteerWith,
  ownerCheckout,
  placeRequestCards,
  requestCards,
  steerStatusText,
  steerableMessages,
} from "./agentRequestModel";
import { transcriptMarkup } from "./transcriptMarkup";

const self: PersonRef = { id: "self", label: "", is_self: true, pin: null };
const jana: PersonRef = { id: "p-jana", label: "Jana", is_self: false, pin: "b".repeat(64) };
const mina: PersonRef = { id: "p-mina", label: "Mina", is_self: false, pin: "c".repeat(64) };

function message(
  ordinal: number,
  person: PersonRef,
  request: { owner: PersonRef; state: AgentRequestState } | null = null,
  agent = false,
): Message {
  return {
    id: `m${String(ordinal)}`,
    conversation_id: "c1",
    ordinal,
    version: 1,
    body: "Can you check REQ-012?",
    html: "<p>Can you check REQ-012?</p>",
    actor: agent ? "codex:m" : "local-human",
    author: agent ? { Provider: { provider: "codex", model: "m" } } : "LocalHuman",
    person,
    sync: "Committed",
    addressed: request === null ? null : { action: "ask", agent_owner: request.owner },
    agent_request: request === null ? null : { agent_owner: request.owner, state: request.state },
    replies_to: null,
    recorded_at: "2026-10-15T10:00:00Z",
  };
}

const kinds = (messages: Message[]) =>
  requestCards(messages).map(({ message, card }) => [message.id, card.kind]);

describe("the request card under a request to another person's agent (SPEC-020 D6, REQ-130.1)", () => {
  it("lets the owner decide, and tells everyone else that it requires the owner's approval", () => {
    // Mina asked this device's agent; Alex (this device) asked Jana's; Jana asked Mina's.
    const messages = [
      message(1, mina, { owner: self, state: "Waiting" }),
      message(2, self, { owner: jana, state: "Waiting" }),
      message(3, jana, { owner: mina, state: "Waiting" }),
    ];
    expect(kinds(messages)).toEqual([
      ["m1", "decide"],
      ["m2", "waiting"],
      ["m3", "waiting"],
    ]);
    expect(requestCards(messages)[1]?.card).toEqual({ kind: "waiting", owner: jana });
  });

  it("shows Cooking until the answer replying to it arrives, and only to the requester's side", () => {
    const asked = message(2, self, { owner: jana, state: "Approved" });
    expect(kinds([asked])).toEqual([["m2", "cooking"]]);
    const answer = { ...message(3, jana, null, true), replies_to: "m2" };
    expect(kinds([asked, answer])).toEqual([]);
    // The owner's own agent shows its own Cooking line in the transcript.
    expect(kinds([message(4, mina, { owner: self, state: "Approved" })])).toEqual([]);
  });

  it("says that an approved run did not finish to everyone but the owner, who sees the failed run itself", () => {
    expect(kinds([message(2, self, { owner: jana, state: "Unfinished" })])).toEqual([["m2", "unfinished"]]);
    expect(kinds([message(2, mina, { owner: jana, state: "Unfinished" })])).toEqual([["m2", "unfinished"]]);
    expect(kinds([message(2, mina, { owner: self, state: "Unfinished" })])).toEqual([]);
  });

  it("says Declined to everyone, and has no card for a steer or a plain message", () => {
    expect(kinds([message(2, self, { owner: jana, state: "Declined" })])).toEqual([["m2", "declined"]]);
    expect(kinds([message(2, mina, { owner: self, state: "Declined" })])).toEqual([["m2", "declined"]]);
    expect(kinds([message(2, jana, { owner: self, state: "Steered" }), message(3, jana)])).toEqual([]);
  });

  it("names what always allowing a person also allows", () => {
    expect(alwaysAllowLabel(jana)).toEqual({
      label: "Always allow Jana",
      description: "Also lets your agent read Jana's messages",
    });
  });

  it("is placed after its request, next to the suggestions' spans, and outside the transcript beyond its bounds", () => {
    const cards = requestCards([
      message(1, mina, { owner: self, state: "Waiting" }),
      message(2, self, { owner: jana, state: "Waiting" }),
    ]);
    const placement = placeRequestCards(cards, new Map([["m2", 7]]), 5, 0);
    expect(placement.placed.map((entry) => [entry.message.id, entry.spanIndex])).toEqual([
      ["m1", 8],
      ["m2", 7],
    ]);
    expect(placement.spans).toEqual(
      new Map([
        ["m2", 7],
        ["m1", 8],
      ]),
    );
    expect(placeRequestCards(cards, new Map(), 3, 0).placed.map((entry) => entry.spanIndex)).toEqual([3, 4]);
    const full = placeRequestCards(cards, new Map(), 0, Number.MAX_SAFE_INTEGER / 4);
    expect(full.placed).toEqual([]);
    expect(full.unplaced.map((entry) => entry.message.id)).toEqual(["m1", "m2"]);
  });
});

describe("the owner's checkout on the requester's Cooking line", () => {
  const person = (overrides: Partial<PersonContext>): PersonContext => ({
    person: "",
    pin: null,
    is_self: true,
    is_host: false,
    branch: "main",
    head_short: "abc1234",
    outside_spec_changes: false,
    state: "Matches",
    ...overrides,
  });
  const context = (theirs: Partial<PersonContext>): CodeContextStatus => {
    const you = person({});
    return {
      you,
      people: [you, person({ person: "Jana", pin: jana.pin, is_self: false, ...theirs })],
      aligned: true,
    };
  };

  it("names it only when it differs from the reader's", () => {
    expect(ownerCheckout(jana, context({}))).toBeNull();
    expect(ownerCheckout(jana, context({ branch: "feature/x", head_short: "def5678" }))).toBe(
      "on feature/x @def5678",
    );
    expect(ownerCheckout(jana, context({ head_short: null }))).toBeNull();
    expect(ownerCheckout(jana, null)).toBeNull();
  });
});

describe("the line a steered message carries for each reader (REQ-115.7)", () => {
  it("tells the author their message steered, and everyone else which message", () => {
    expect(steerStatusText(message(2, self, { owner: jana, state: "Steered" }))).toBe(
      "Jana steered their agent with your message",
    );
    expect(steerStatusText(message(2, mina, { owner: jana, state: "Steered" }))).toBe(
      "Jana steered their agent with this message",
    );
    expect(steerStatusText(message(2, jana, { owner: self, state: "Steered" }))).toBe(
      "You steered your agent with this message",
    );
    expect(steerStatusText(message(2, self, { owner: jana, state: "Waiting" }))).toBeNull();
  });

  it("is drawn quietly inside the steered message's bubble; a request carries no line, its card says it", () => {
    const steered = transcriptMarkup([message(2, self, { owner: jana, state: "Steered" })]);
    expect(steered).toContain(
      '<p class="discussion-addressed discussion-request-status">Jana steered their agent with your message</p></div>',
    );
    expect(transcriptMarkup([message(2, self, { owner: jana, state: "Waiting" })])).not.toContain(
      "discussion-request-status",
    );
  });
});

describe("which messages the owner can steer with", () => {
  it("offers Steer my agent only while the agent cooks, for later messages of other people with no outcome", () => {
    const later = message(5, jana);
    expect(canSteerWith(later, null)).toBe(false);
    expect(canSteerWith(later, 4)).toBe(true);
    // The message that started the turn and earlier ones cannot steer it.
    expect(canSteerWith(message(4, jana), 4)).toBe(false);
    expect(canSteerWith(message(3, jana), 4)).toBe(false);
    // Your own messages and agents' answers are not steered with.
    expect(canSteerWith(message(5, self), 4)).toBe(false);
    expect(canSteerWith(message(5, jana, null, true), 4)).toBe(false);
  });

  it("offers it for a request waiting for your approval, and not once decided or aimed at someone else's agent", () => {
    expect(canSteerWith(message(5, jana, { owner: self, state: "Waiting" }), 4)).toBe(true);
    for (const state of ["Approved", "Declined", "Steered"] as const) {
      expect(canSteerWith(message(5, jana, { owner: self, state }), 4)).toBe(false);
    }
    expect(canSteerWith(message(5, mina, { owner: jana, state: "Waiting" }), 4)).toBe(false);
    expect(
      steerableMessages([message(5, jana), message(6, self), message(7, mina)], 4).map((entry) => entry.id),
    ).toEqual(["m5", "m7"]);
    expect(steerableMessages([message(5, jana)], null)).toEqual([]);
  });
});
