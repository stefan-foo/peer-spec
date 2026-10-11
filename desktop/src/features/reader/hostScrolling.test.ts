import { describe, expect, it } from "vitest";

import { DocumentHeightOrder, parseDocumentHeight, revealScrollTop, trailingSpace } from "./hostScrolling";

function heightReport(sequence: number, height: number, scrollTo: number | null = null) {
  const report = parseDocumentHeight({ generation: "1", sequence, height, scrollTo, smooth: false });
  if (report === null) throw new Error("The payload is a height report.");
  return report;
}

describe("parseDocumentHeight", () => {
  it("reads a report with and without a scroll request", () => {
    expect(heightReport(3, 1200, 400)).toEqual({ sequence: 3, height: 1200, scrollTo: 400, smooth: false });
    expect(heightReport(4, 1200).scrollTo).toBeNull();
    expect(parseDocumentHeight({ sequence: 1, height: 10, scrollTo: "top", smooth: false })).toBeNull();
    expect(parseDocumentHeight({ sequence: 1, height: 10, scrollTo: null })).toBeNull();
  });
});

describe("DocumentHeightOrder", () => {
  it("restores a reading position that arrives after a newer height: the frame is sized first, then scrolled", () => {
    const order = new DocumentHeightOrder();
    // The render's restore asked for 3000 (sequence 5), but a later layout change (6) arrived first.
    expect(order.take(heightReport(6, 9000))).toEqual({ height: 9000, scrollTo: null });
    expect(order.take(heightReport(5, 8800, 3000))).toEqual({ height: null, scrollTo: 3000 });
  });

  it("tells when the reports a render's result names were applied, which they may not be yet", () => {
    const order = new DocumentHeightOrder();
    // The render restored the position (5) and reported its height (6); its result came first.
    expect(order.covers(6, 5)).toBe(false);
    order.take(heightReport(6, 9000));
    expect(order.covers(6, 5)).toBe(false);
    order.take(heightReport(5, 8800, 3000));
    expect(order.covers(6, 5)).toBe(true);
    expect(order.appliedScroll).toBe(5);
  });

  it("counts from the start again for a reloaded frame", () => {
    const order = new DocumentHeightOrder();
    order.take(heightReport(40, 9000, 100));
    order.reset();
    expect(order.take(heightReport(1, 500, 20))).toEqual({ height: 500, scrollTo: 20 });
  });

  it("drops a stale height and a stale scroll request", () => {
    const order = new DocumentHeightOrder();
    expect(order.take(heightReport(2, 500, 100))).toEqual({ height: 500, scrollTo: 100 });
    expect(order.take(heightReport(1, 400, 50))).toEqual({ height: null, scrollTo: null });
    expect(order.take(heightReport(3, 600))).toEqual({ height: 600, scrollTo: null });
  });
});

describe("trailingSpace", () => {
  it("keeps one view of room after the document while a card is wanted", () => {
    expect(trailingSpace(0, true, 0, 700, 3000)).toBe(700);
    expect(trailingSpace(700, true, 2900, 650, 3000)).toBe(650);
  });

  it("shrinks only as the reader scrolls out of the room once the card is gone, so the view does not jump", () => {
    // Scrolled to the end, 500 px into the room: closing keeps exactly that much.
    expect(trailingSpace(700, false, 2800, 700, 3000)).toBe(500);
    // Scrolling back up gives the rest back.
    expect(trailingSpace(500, false, 2500, 700, 3000)).toBe(200);
    expect(trailingSpace(200, false, 1000, 700, 3000)).toBe(0);
    // It never grows again without a card.
    expect(trailingSpace(100, false, 2900, 700, 3000)).toBe(100);
    expect(trailingSpace(0, false, 2900, 700, 3000)).toBe(0);
  });
});

describe("revealScrollTop", () => {
  it("leaves a card that is in view where it is", () => {
    expect(revealScrollTop(300, 500, 0, 700)).toBeNull();
  });

  it("scrolls a card that reaches below the view up to its bottom, where the composer is", () => {
    expect(revealScrollTop(600, 900, 0, 700)).toBe(208);
    // Taller than the view: its bottom still wins.
    expect(revealScrollTop(100, 1000, 0, 700)).toBe(308);
  });

  it("scrolls a card above the view down to its top", () => {
    expect(revealScrollTop(1000, 1200, 1100, 700)).toBe(992);
  });
});
