import { describe, expect, it } from "vitest";
import { documentShare, minimumThumbHeight, scrollTopForThumbTop, thumbOf } from "./overviewTrack";

const metrics = { track: 400, viewport: 400, content: 2000 };

describe("overview track geometry", () => {
  it("sizes the visible part by the share of the content in view and moves it with the scroll offset", () => {
    expect(thumbOf(metrics, 0)).toEqual({ top: 0, height: 80 });
    expect(thumbOf(metrics, 800)).toEqual({ top: 160, height: 80 });
    expect(thumbOf(metrics, 1600)).toEqual({ top: 320, height: 80 });
    expect(thumbOf(metrics, 9999)).toEqual({ top: 320, height: 80 });
  });

  it("keeps a minimum part on long documents and none when the content fits", () => {
    expect(thumbOf({ track: 400, viewport: 400, content: 100_000 }, 0)?.height).toBe(minimumThumbHeight);
    expect(thumbOf({ track: 400, viewport: 400, content: 400 }, 0)).toBeNull();
    expect(thumbOf({ track: 0, viewport: 400, content: 2000 }, 0)).toBeNull();
  });

  it("maps a position on the track back to the scroll offset the part would have there", () => {
    expect(scrollTopForThumbTop(metrics, 0)).toBe(0);
    expect(scrollTopForThumbTop(metrics, 160)).toBe(800);
    expect(scrollTopForThumbTop(metrics, 320)).toBe(1600);
    expect(scrollTopForThumbTop(metrics, -50)).toBe(0);
    expect(scrollTopForThumbTop(metrics, 5000)).toBe(1600);
    const scrolled = 1234;
    const thumb = thumbOf(metrics, scrolled);
    expect(scrollTopForThumbTop(metrics, thumb?.top ?? Number.NaN)).toBeCloseTo(scrolled);
  });

  it("takes the document's share of taller scroll content", () => {
    expect(documentShare(1000, 1000)).toBe(1);
    expect(documentShare(1000, 2000)).toBe(0.5);
    expect(documentShare(1000, 500)).toBe(1);
    expect(documentShare(1000, 0)).toBe(1);
  });
});
