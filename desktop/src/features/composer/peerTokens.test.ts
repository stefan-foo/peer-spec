import { describe, expect, it } from "vitest";

import type { LocatedPeerToken } from "../../generated/bindings";
import { projectBody, sourceOf } from "./mentionProjection";
import { mayHoldPeerToken } from "./peerTokens";

const janaPin = "b".repeat(64);
const janaLink = `[@Jana](peer-person:${janaPin})`;
const body = `Can ${janaLink} confirm REQ-012?`;

/** The token of `body` as the core locates it for Alex's device. */
const located: LocatedPeerToken[] = [
  {
    pin: janaPin,
    label: "@Jana",
    names_reader: false,
    person: { id: "p-jana", label: "Jana", is_self: false, pin: janaPin },
    start_utf8: 4,
    end_utf8: 4 + janaLink.length,
    start_utf16: 4,
    end_utf16: 4 + janaLink.length,
  },
];

describe("tokens in the composer", () => {
  it("shows a saved draft with the core's labels and serializes it back unchanged", () => {
    const shown = projectBody(body, [], located);
    expect(shown.text).toBe("Can @Jana confirm REQ-012?");
    expect(shown.mentions.map((mention) => [mention.peer, mention.path])).toEqual([
      [{ pin: janaPin, person: located[0]?.person }, "Jana"],
    ]);
    expect(sourceOf(shown)).toBe(body);
  });

  it("asks the core only for text that may hold a token", () => {
    expect(mayHoldPeerToken(body)).toBe(true);
    expect(mayHoldPeerToken("ask @agent about [docs](https://example.com)")).toBe(false);
  });
});
