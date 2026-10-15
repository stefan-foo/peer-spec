import { describe, expect, it } from "vitest";

import type { AgentRequestState, Message, PersonRef } from "../../generated/bindings";
import { canSteerWith, pendingApprovals, requestStatusText, steerableMessages } from "./agentRequestModel";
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
    recorded_at: "2026-10-15T10:00:00Z",
  };
}

describe("the line a request carries for each reader (REQ-115.3, .7)", () => {
  it("says who the answer waits for, to everyone but the owner, who decides instead", () => {
    // Alex asked Jana's agent: Alex and Mina read it, Jana sees Approve and Decline.
    const forJana = message(2, self, { owner: jana, state: "Waiting" });
    expect(requestStatusText(forJana)).toBe("Waiting for Jana");
    // Mina asked Alex's agent: the owner (this device) gets no line, only the actions.
    expect(requestStatusText(message(3, mina, { owner: self, state: "Waiting" }))).toBeNull();
  });

  it("says Declined, and nothing extra once approved", () => {
    expect(requestStatusText(message(2, self, { owner: jana, state: "Declined" }))).toBe("Declined");
    expect(requestStatusText(message(2, self, { owner: jana, state: "Approved" }))).toBeNull();
    expect(requestStatusText(message(2, self, null))).toBeNull();
  });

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

  it("is drawn quietly inside the message's bubble, after its text, for every reader", () => {
    const markup = transcriptMarkup([message(2, self, { owner: jana, state: "Waiting" })]);
    expect(markup).toContain('<span class="discussion-addressed">Asked Jana\'s agent</span></header>');
    expect(markup).toContain(
      '<p class="discussion-addressed discussion-request-status">Waiting for Jana</p></div>',
    );
    expect(markup.indexOf("REQ-012?")).toBeLessThan(markup.indexOf("Waiting for Jana"));
    expect(transcriptMarkup([message(2, self)])).not.toContain("discussion-request-status");
  });
});

describe("which messages the owner can act on", () => {
  it("offers Approve and Decline for requests for your agent that wait, from other people", () => {
    const messages = [
      message(1, mina, { owner: self, state: "Waiting" }),
      message(2, mina, { owner: self, state: "Approved" }),
      message(3, self, { owner: jana, state: "Waiting" }),
      message(4, jana, { owner: mina, state: "Waiting" }),
    ];
    expect(pendingApprovals(messages).map((entry) => entry.id)).toEqual(["m1"]);
  });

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
