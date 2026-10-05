import { describe, expect, it } from "vitest";

import { PlacementFeed, cardFrame, parseBlockPlacement, resizedCardWidth } from "./blockPlacement";

/** A `focusedDiscussionPlacement` payload as the renderer posts it, the block at (100, 300) in a 900x600 frame scrolled by 250. */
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
      scrollY: 250,
      viewportWidth: 900,
      viewportHeight: 600,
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
  it("turns document coordinates and the scroll offset into the block's place in the frame", () => {
    expect(placed().block).toEqual({ left: 100, top: 300, width: 600, height: 40 });
    expect(placed().markerIds).toEqual(["a", "b"]);
  });

  it("keeps a report without geometry as a block that cannot be placed", () => {
    expect(parseBlockPlacement(payload(2, { inlineGeometry: null }))?.block).toBeNull();
    expect(parseBlockPlacement({ sequence: 1 })).toBeNull();
  });
});

describe("cardFrame", () => {
  it("hangs the card under the block at its left edge and follows it out of the frame without clamping", () => {
    const card = cardFrame(placed(), null, 200);
    expect(card).toEqual({ left: 100, top: 348, width: 440, visible: true });
    const scrolledAway = parseBlockPlacement(
      payload(2, { inlineGeometry: { ...payload(2).inlineGeometry, scrollY: 1100 } }),
    );
    expect(scrolledAway === null ? null : cardFrame(scrolledAway, null, 200)).toMatchObject({
      top: -502,
      visible: false,
    });
  });

  it("stays visible while a corner of the card is still inside the frame", () => {
    const partly = parseBlockPlacement(
      payload(2, { inlineGeometry: { ...payload(2).inlineGeometry, scrollY: 640 } }),
    );
    expect(partly === null ? null : cardFrame(partly, null, 200)).toMatchObject({ top: -42, visible: true });
  });

  it("narrows to the room left at the right edge and limits a resize to it", () => {
    expect(cardFrame(placed(), 2000, 200).width).toBe(900 - 100 - 8);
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
