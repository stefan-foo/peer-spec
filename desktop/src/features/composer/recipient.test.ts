import { describe, expect, it } from "vitest";

import type { PersonRef } from "../../generated/bindings";
import {
  type AgentOwner,
  chat,
  ownAgent,
  personAgent,
  recipientChoices,
  recipientName,
  recipientUnavailable,
  sameRecipient,
  submissionOf,
  switchToChatOffer,
} from "./recipient";

const anna: PersonRef = { id: "p-anna", label: "Anna", is_self: false, pin: "a".repeat(64) };
const mina: PersonRef = { id: "p-mina", label: "Mina", is_self: false, pin: "b".repeat(64) };
const owners: AgentOwner[] = [
  { person: anna, introduced: true, offline: false },
  { person: mina, introduced: false, offline: true },
];

describe("the To menu (D1, REQ-128.5)", () => {
  it("offers Note and your agent alone, and lists every other person's agent in a shared discussion", () => {
    expect(recipientChoices("Solo", owners, false).map((choice) => choice.label)).toEqual([
      "Note",
      "Your agent",
    ]);
    expect(recipientChoices("Shared", owners, false)).toEqual([
      { to: chat, label: "Chat", unavailable: null },
      { to: ownAgent, label: "Your agent", unavailable: null },
      { to: personAgent(anna), label: "Anna's agent", unavailable: null, owner: anna },
      { to: personAgent(mina), label: "Mina's agent", unavailable: "Mina is offline", owner: mina },
    ]);
  });

  it("offers only your agent in a project discussion", () => {
    expect(recipientChoices("Solo", [], true)).toEqual([
      { to: ownAgent, label: "Your agent", unavailable: null },
    ]);
  });

  it("says why another person's agent cannot take a message now", () => {
    expect(recipientUnavailable(personAgent(anna), owners, "Shared")).toBeNull();
    expect(recipientUnavailable(personAgent(mina), owners, "Shared")).toBe("Mina is offline");
    const away = [{ person: mina, introduced: false, offline: false }];
    expect(recipientUnavailable(personAgent(mina), away, "Shared")).toBe(
      "Mina has not brought an agent here yet",
    );
    expect(recipientUnavailable(personAgent({ id: "gone" }), owners, "Shared")).toBe(
      "That person is not in this discussion",
    );
    expect(recipientUnavailable(personAgent(anna), owners, "Solo")).not.toBeNull();
    expect(recipientUnavailable(chat, [], "Solo")).toBeNull();
    expect(recipientUnavailable(ownAgent, [], "Shared")).toBeNull();
  });

  it("names the recipient on the chip", () => {
    expect(recipientName(chat, owners, "Shared")).toBe("Chat");
    expect(recipientName(chat, owners, "Solo")).toBe("Note");
    expect(recipientName(ownAgent, owners, "Shared")).toBe("Your agent");
    expect(recipientName(personAgent(anna), owners, "Shared")).toBe("Anna's agent");
    expect(sameRecipient(personAgent(anna), personAgent(anna))).toBe(true);
    expect(sameRecipient(personAgent(anna), personAgent(mina))).toBe(false);
  });
});

describe("what a message to each recipient asks of the core (D2, REQ-128.2)", () => {
  it("runs no agent for Chat", () => {
    expect(submissionOf(chat, false)).toEqual({ mode: "Post", followUp: null, requestFor: null });
    expect(submissionOf(chat, true)).toEqual({ mode: "Post", followUp: null, requestFor: null });
  });

  it("sends your agent a Request edit turn, and an Answer turn under /ask", () => {
    expect(submissionOf(ownAgent, false)).toEqual({ mode: "Agent", followUp: "Agent", requestFor: null });
    expect(submissionOf(ownAgent, true)).toEqual({ mode: "Ask", followUp: "Ask", requestFor: null });
  });

  it("posts a request for another person's agent with the same action, running nothing here", () => {
    expect(submissionOf(personAgent(anna), false)).toEqual({
      mode: "Post",
      followUp: null,
      requestFor: { person_id: "p-anna", action: "edit" },
    });
    expect(submissionOf(personAgent(anna), true).requestFor).toEqual({ person_id: "p-anna", action: "ask" });
  });
});

describe("Switch to Chat after another person writes (SCN-393)", () => {
  const alex: PersonRef = { id: "self", label: "Alex", is_self: true, pin: null };
  type Line = Parameters<typeof switchToChatOffer>[2][number];
  const toChat = (id: string): Line => ({ id, author: "LocalHuman", person: alex, addressed: null });
  const toAgent = (id: string): Line => ({
    id,
    author: "LocalHuman",
    person: alex,
    addressed: { action: "edit", agent_owner: alex },
  });
  const byAnna = (id: string): Line => ({ id, author: "LocalHuman", person: anna, addressed: null });

  it("offers Chat for Anna's message after Alex's last message to his agent, keeping To", () => {
    const transcript = [toChat("m1"), toAgent("m2"), byAnna("m3")];
    expect(switchToChatOffer(ownAgent, "Shared", transcript)).toBe("m3");
    // Anna writing before Alex ever sent to his agent offers nothing.
    expect(switchToChatOffer(ownAgent, "Shared", [toChat("m1"), byAnna("m2")])).toBeNull();
  });

  it("goes once Alex sends to his agent again, or To is no longer his agent", () => {
    const transcript = [toAgent("m1"), byAnna("m2"), toAgent("m3")];
    expect(switchToChatOffer(ownAgent, "Shared", transcript)).toBeNull();
    expect(switchToChatOffer(chat, "Shared", [toAgent("m1"), byAnna("m2")])).toBeNull();
  });

  it("keys the offer by Anna's newest message, so a dismissal holds until she writes again", () => {
    expect(switchToChatOffer(ownAgent, "Shared", [toAgent("m1"), byAnna("m2"), byAnna("m3")])).toBe("m3");
  });

  it("is never offered while only you read the discussion", () => {
    expect(switchToChatOffer(ownAgent, "Solo", [toAgent("m1"), byAnna("m2")])).toBeNull();
  });
});
