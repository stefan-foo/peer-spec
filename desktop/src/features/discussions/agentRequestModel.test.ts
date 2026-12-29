import { describe, expect, it } from "vitest";

import type {
  AgentRequestCard,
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
  requestStatusText,
  steerableMessages,
} from "./agentRequestModel";
import { transcriptMarkup } from "./transcriptMarkup";

const self: PersonRef = { id: "self", label: "", is_self: true, pin: null };
const jana: PersonRef = { id: "p-jana", label: "Jana", is_self: false, pin: "b".repeat(64) };
const mina: PersonRef = { id: "p-mina", label: "Mina", is_self: false, pin: "c".repeat(64) };

function message(
  ordinal: number,
  person: PersonRef,
  request: { owner: PersonRef; state: AgentRequestState; card?: AgentRequestCard | undefined } | null = null,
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
    // The card is the core's; a test that does not name one reads only the state.
    agent_request:
      request === null
        ? null
        : { agent_owner: request.owner, state: request.state, card: request.card ?? null },
    replies_to: null,
    suggested_replies: [],
    attachments: [],
    design_pictures: [],
    second_agent: false,
    excerpt_replies: [],
    viewer_contexts: [],
    side_chats: [],
    recorded_at: "2026-10-15T10:00:00Z",
  };
}

describe("the split Approve of a request (SPEC-020 D6)", () => {
  it("names what always allowing a person also allows", () => {
    expect(alwaysAllowLabel(jana)).toEqual({
      label: "Always allow Jana",
      description: "Also lets your agent read Jana’s messages",
    });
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
    head: null,
    outside_spec_changes: false,
    state: "Matches",
    distance: null,
    commit: "Present",
    remote_branch: "Pushed",
    ...overrides,
  });
  const context = (theirs: Partial<PersonContext>): CodeContextStatus => {
    const you = person({});
    return {
      you,
      people: [you, person({ person: "Jana", pin: jana.pin, is_self: false, ...theirs })],
      aligned: true,
      local: {
        checkout: { Missing: { reason: "NotRead" } },
        worktrees: [],
        has_remote: false,
        candidates: [],
      },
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

describe("the line a request or steer carries in its bubble (REQ-115.7, SPEC-020 D6)", () => {
  it("tells the author their message steered, and everyone else which message", () => {
    expect(requestStatusText(message(2, self, { owner: jana, state: "Steered" }))).toBe(
      "Jana steered their agent with your message",
    );
    expect(requestStatusText(message(2, mina, { owner: jana, state: "Steered" }))).toBe(
      "Jana steered their agent with this message",
    );
    expect(requestStatusText(message(2, jana, { owner: self, state: "Steered" }))).toBe(
      "You steered your agent with this message",
    );
  });

  it("says where a request stands with the owner, as the core's card for this reader says", () => {
    const status = (state: AgentRequestState, card: AgentRequestCard | undefined, owner = jana) =>
      requestStatusText(message(2, self, { owner, state, card }), null);
    expect(status("Waiting", "Waiting")).toBe("Waiting for Jana to approve");
    expect(status("Approved", "Cooking")).toBe("Jana approved");
    expect(
      requestStatusText(
        message(2, self, { owner: jana, state: "Approved", card: "Cooking" }),
        "on feature/x @def5678",
      ),
    ).toBe("Jana approved · on feature/x @def5678");
    expect(status("Declined", "Declined")).toBe("Jana declined");
    expect(status("Declined", "Declined", self)).toBe("You declined");
    expect(status("Unfinished", "Unfinished")).toBe("Jana's agent didn’t finish");
    // The owner decides on a card; an answered request says nothing more.
    expect(status("Waiting", "Decide", self)).toBeNull();
    expect(status("Approved", undefined)).toBeNull();
    expect(requestStatusText(message(2, self))).toBeNull();
  });

  it("is drawn quietly inside the message's bubble, with the owner's checkout when it differs", () => {
    const steered = transcriptMarkup([message(2, self, { owner: jana, state: "Steered" })]);
    expect(steered).toContain(
      '<p class="discussion-addressed discussion-request-status">Jana steered their agent with your message</p></div>',
    );
    const cooking = transcriptMarkup(
      [message(2, self, { owner: jana, state: "Approved", card: "Cooking" })],
      undefined,
      undefined,
      true,
      { working: null, checkouts: new Map([[jana.id, "on feature/x @def5678"]]) },
    );
    expect(cooking).toContain(
      '<p class="discussion-addressed discussion-request-status">Jana approved · on feature/x @def5678</p></div>',
    );
    expect(
      transcriptMarkup([message(2, jana, { owner: self, state: "Waiting", card: "Decide" })]),
    ).not.toContain("discussion-request-status");
  });
});

describe("another person's agent cooking in the transcript", () => {
  it("is one line where its answer will appear, in the style of your agent's running line, without a toggle", () => {
    const markup = transcriptMarkup(
      [message(2, self, { owner: jana, state: "Approved", card: "Cooking" })],
      undefined,
      undefined,
      true,
      {
        working: null,
        peerTurns: [{ key: "pin", name: "Jana's agent", startedAt: Date.UTC(2026, 9, 16, 10, 0, 0) }],
      },
    );
    expect(markup).toContain(
      `<div class="discussion-work is-running" id="work-peer-pin"><p class="discussion-work-summary"><span class="discussion-work-status" aria-hidden="true">Jana's agent · <span class="discussion-work-label">Cooking</span> · <time class="discussion-work-clock" datetime="2026-10-16T10:00:00.000Z" aria-hidden="true"></time></span><span class="visually-hidden" role="status">Jana's agent is cooking</span></p><ol class="discussion-work-steps"></ol></div>`,
    );
    // It follows the messages, where the answer will be added.
    expect(markup.indexOf("work-peer-pin")).toBeGreaterThan(markup.indexOf("message-m2"));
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
