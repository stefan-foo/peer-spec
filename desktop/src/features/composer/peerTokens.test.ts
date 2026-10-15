import { describe, expect, it } from "vitest";

import type { LocatedPeerToken } from "../../generated/bindings";
import { projectBody, sourceOf } from "./mentionProjection";
import { isOwnAgentToken, mayHoldPeerToken } from "./peerTokens";

const selfPin = "a".repeat(64);
const janaPin = "b".repeat(64);
const agentLink = `[@agent](peer-agent:${selfPin})`;
const janaLink = `[@Jana](peer-person:${janaPin})`;
const body = `Can ${agentLink} check REQ-012, and ${janaLink} confirm 57?`;

/** The tokens of `body` as the core locates them for Alex's device. */
const located: LocatedPeerToken[] = [
  {
    kind: "agent",
    pin: selfPin,
    label: "@agent",
    names_reader: false,
    person: { id: "self", label: "Alex", is_self: true, pin: selfPin },
    start_utf8: 4,
    end_utf8: 4 + agentLink.length,
    start_utf16: 4,
    end_utf16: 4 + agentLink.length,
  },
  {
    kind: "person",
    pin: janaPin,
    label: "@Jana",
    names_reader: false,
    person: { id: "p-jana", label: "Jana", is_self: false, pin: janaPin },
    start_utf8: body.indexOf(janaLink),
    end_utf8: body.indexOf(janaLink) + janaLink.length,
    start_utf16: body.indexOf(janaLink),
    end_utf16: body.indexOf(janaLink) + janaLink.length,
  },
];

describe("tokens in the composer", () => {
  it("shows a saved draft with the core's labels and serializes it back unchanged", () => {
    const shown = projectBody(body, [], located);
    expect(shown.text).toBe("Can @agent check REQ-012, and @Jana confirm 57?");
    expect(shown.mentions.map((mention) => [mention.peer, mention.path])).toEqual([
      [{ kind: "agent", pin: selfPin, person: located[0]?.person }, "Your agent"],
      [{ kind: "person", pin: janaPin, person: located[1]?.person }, "Jana"],
    ]);
    expect(sourceOf(shown)).toBe(body);
  });

  it("asks the core only for text that may hold a token", () => {
    expect(mayHoldPeerToken(body)).toBe(true);
    expect(mayHoldPeerToken("ask @agent about [docs](https://example.com)")).toBe(false);
  });

  it("names your own agent only for your agent's token", () => {
    expect(located.map(isOwnAgentToken)).toEqual([true, false]);
    expect(isOwnAgentToken({ kind: "agent", person: null })).toBe(false);
  });
});
