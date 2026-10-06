import { describe, expect, it } from "vitest";

import { PlacementFeed, cardFrame, parseBlockPlacement, resizedCardWidth } from "./blockPlacement";

/**
 * A `focusedDiscussionPlacement` payload as the renderer posts it: the block at (100, 550) of the
 * document in a 900 px wide frame that is sized to its document, so it does not scroll vertically.
 */
function payload(sequence: number, overrides: Record<string, unknown> = {}) {
  return {
    generation: "1",
    sequence,
    markerID: "a",
    markerIDs: ["a", "b"],
    geometry: null,
    inlineGeometry: {
      x: 0,
      y: 0,
      width: 0,
      height: 0,
      documentX: 100,
      documentY: 550,
      documentWidth: 600,
      documentHeight: 40,
      scrollX: 0,
      scrollY: 0,
      viewportWidth: 900,
      viewportHeight: 2400,
    },
    ...overrides,
  };
}

function placed(sequence = 1) {
  const placement = parseBlockPlacement(payload(sequence));
  if (placement === null) throw new Error("The payload is a placement.");
  return placement;
}

describe("parseBlockPlacement", () => {
  it("places the block at its document coordinates, which the surface scrolls with the card", () => {
    expect(placed().block).toEqual({ left: 100, top: 550, width: 600, height: 40 });
    expect(placed().frame).toEqual({ width: 900, height: 2400 });
    expect(placed().markerIds).toEqual(["a", "b"]);
  });

  it("moves the block left by the frame's horizontal scroll, for a document wider than the frame", () => {
    const scrolled = parseBlockPlacement(
      payload(2, { inlineGeometry: { ...payload(2).inlineGeometry, scrollX: 60 } }),
    );
    expect(scrolled?.block).toEqual({ left: 40, top: 550, width: 600, height: 40 });
  });

  it("keeps a report without geometry as a block that cannot be placed", () => {
    expect(parseBlockPlacement(payload(2, { inlineGeometry: null }))?.block).toBeNull();
    expect(parseBlockPlacement({ sequence: 1 })).toBeNull();
  });
});

describe("cardFrame", () => {
  it("hangs the card under the block at its left edge, in document coordinates", () => {
    expect(cardFrame(placed(), null)).toEqual({ left: 100, top: 598, width: 440, placed: true });
  });

  it("has no place without a block", () => {
    const unplaced = parseBlockPlacement(payload(2, { inlineGeometry: null }));
    expect(unplaced === null ? null : cardFrame(unplaced, 500)).toMatchObject({ width: 500, placed: false });
  });

  it("narrows to the room left at the right edge and limits a resize to it", () => {
    expect(cardFrame(placed(), 2000).width).toBe(900 - 100 - 8);
    expect(resizedCardWidth(placed(), 440, -100)).toBe(420);
    expect(resizedCardWidth(placed(), 440, 500)).toBe(792);
  });
});

describe("PlacementFeed", () => {
  it("drops a report older than one already seen and tells subscribers of the rest", () => {
    const feed = new PlacementFeed();
    const seen: Array<number | null> = [];
    feed.subscribe((placement) => seen.push(placement?.sequence ?? null));
    expect(feed.publish(placed(5))).toBe(true);
    expect(feed.publish(placed(4))).toBe(false);
    expect(feed.publish(placed(6))).toBe(true);
    feed.clear();
    expect(feed.publish(placed(1))).toBe(true);
    expect(seen).toEqual([5, 6, null, 1]);
  });
});
