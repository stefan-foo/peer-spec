import { describe, expect, it } from "vitest";

import type { PersonRef } from "../../generated/bindings";
import { projectBody, sourceOf } from "./mentionProjection";
import { encodePeerToken, locatePeerTokens, namesReader, peerTokenLabel } from "./peerTokens";

const savedDraft = "Can [@agent](peer-agent:self) check REQ-012, and [@Jana](peer-person:p-jana) confirm 57?";

describe("the token codec", () => {
  it("round-trips identities through the stored links", () => {
    const agent = encodePeerToken({ kind: "agent", personId: "p-alex" });
    const person = encodePeerToken({ kind: "person", personId: "p-jana" }, "Jana [admin]");
    expect(agent).toBe("[@agent](peer-agent:p-alex)");
    expect(person).toBe("[@Jana admin](peer-person:p-jana)");
    const located = locatePeerTokens(`${agent} and ${person}`);
    expect(located.map(({ token }) => token)).toEqual([
      { kind: "agent", personId: "p-alex" },
      { kind: "person", personId: "p-jana" },
    ]);
    expect(located[1]).toMatchObject({ start: agent.length + 5, stored: "@Jana admin" });
  });

  it("projects a saved draft and serializes it back unchanged", () => {
    const shown = projectBody(savedDraft, []);
    expect(shown.text).toBe("Can @agent check REQ-012, and @Jana confirm 57?");
    expect(sourceOf(shown)).toBe(savedDraft);
  });

  it("leaves other links and skill-like text alone", () => {
    expect(locatePeerTokens("[@agent](https://example.com) and [x](peer-agent:)")).toEqual([]);
  });
});

describe("labels per reader (SCN-368)", () => {
  it("reads your own agent as @agent and another person's as @‹Name›'s agent", () => {
    // On Alex's device his own person is `self`.
    const peopleOnAlexDevice = new Map<string, PersonRef>([
      ["p-jana", { id: "p-jana", label: "Jana", is_self: false, pin: "pin-p-jana" }],
    ]);
    expect(peerTokenLabel({ kind: "agent", personId: "self" }, peopleOnAlexDevice)).toBe("@agent");
    expect(peerTokenLabel({ kind: "person", personId: "p-jana" }, peopleOnAlexDevice)).toBe("@Jana");

    // On Jana's device Alex is a remote person and she is `self`.
    const janas = new Map<string, PersonRef>([
      ["p-alex", { id: "p-alex", label: "Alex", is_self: false, pin: "pin-p-alex" }],
      ["self", { id: "self", label: "", is_self: true, pin: null }],
    ]);
    expect(peerTokenLabel({ kind: "agent", personId: "p-alex" }, janas)).toBe("@Alex's agent");
    // Her own person has no stored name: the words she was tagged with stand, highlighted for her.
    expect(peerTokenLabel({ kind: "person", personId: "self" }, janas)).toBeNull();
    expect(namesReader({ kind: "person", personId: "self" }, janas)).toBe(true);
    expect(namesReader({ kind: "person", personId: "p-alex" }, janas)).toBe(false);
  });

  it("never reads someone else's agent as yours when the reader does not know them", () => {
    expect(peerTokenLabel({ kind: "agent", personId: "p-unknown" }, new Map())).toBe(
      "@another person's agent",
    );
    expect(projectBody("[@agent](peer-agent:p-unknown)", []).text).toBe("@another person's agent");
    expect(projectBody("[@Ana](peer-person:p-unknown)", []).text).toBe("@Ana");
  });
});
