import { describe, expect, it } from "vitest";

import type { PersonAgent, PersonRef } from "../../generated/bindings";
import {
  chat,
  ownAgent,
  personAgent,
  recipientChoices,
  recipientName,
  recipientUnavailableText,
  sameRecipient,
} from "./recipient";

const anna: PersonRef = { id: "p-anna", label: "Anna", is_self: false, pin: "a".repeat(64) };
const mina: PersonRef = { id: "p-mina", label: "Mina", is_self: false, pin: "b".repeat(64) };
const agents: PersonAgent[] = [
  { person: anna, unavailable: null },
  { person: mina, unavailable: { Offline: { person: mina } } },
];

describe("the To menu (D1, REQ-128.5)", () => {
  it("offers Note and your agent alone, and lists every other person's agent the core offers", () => {
    expect(recipientChoices("Solo", [], false).map((choice) => choice.label)).toEqual(["Note", "Your agent"]);
    expect(recipientChoices("Shared", agents, false)).toEqual([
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

  it("lists a second agent by its name after yours, in a project discussion too", () => {
    const labels = (inProject: boolean) =>
      recipientChoices("Shared", agents, inProject, "Opus 5.6").map((choice) => choice.label);
    expect(labels(false)).toEqual(["Chat", "Your agent", "Opus 5.6", "Anna's agent", "Mina's agent"]);
    expect(labels(true)).toEqual(["Your agent", "Opus 5.6"]);
    expect(recipientName({ kind: "second_agent" }, agents, "Solo", "Opus 5.6")).toBe("Opus 5.6");
  });

  it("words the core's reason another person's agent cannot take a message now", () => {
    expect(recipientUnavailableText({ Offline: { person: mina } })).toBe("Mina is offline");
    expect(recipientUnavailableText({ NotIntroduced: { person: mina } })).toBe(
      "Mina has not brought an agent here yet",
    );
    expect(recipientUnavailableText("NotInDiscussion")).toBe("That person is not in this discussion");
  });

  it("names the recipient on the chip", () => {
    expect(recipientName(chat, agents, "Shared")).toBe("Chat");
    expect(recipientName(chat, agents, "Solo")).toBe("Note");
    expect(recipientName(ownAgent, agents, "Shared")).toBe("Your agent");
    expect(recipientName(personAgent(anna), agents, "Shared")).toBe("Anna's agent");
    expect(recipientName(personAgent({ id: "gone" }), agents, "Shared")).toBe("Another person's agent");
    expect(sameRecipient(personAgent(anna), personAgent(anna))).toBe(true);
    expect(sameRecipient(personAgent(anna), personAgent(mina))).toBe(false);
  });
});
