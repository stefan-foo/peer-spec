import { describe, expect, it } from "vitest";

import { ReadingPositions, steppedZoom, zoomLabel, zoomLimits } from "./readerState";

describe("steppedZoom", () => {
  it("multiplies and divides by one step and stops at the limits", () => {
    expect(steppedZoom(1, 1)).toBeCloseTo(1.2);
    expect(steppedZoom(1, -1)).toBeCloseTo(1 / 1.2);
    let zoom: number = zoomLimits.actual;
    for (let step = 0; step < 20; step++) zoom = steppedZoom(zoom, 1);
    expect(zoom).toBe(zoomLimits.maximum);
    for (let step = 0; step < 20; step++) zoom = steppedZoom(zoom, -1);
    expect(zoom).toBe(zoomLimits.minimum);
  });

  it("names a magnification as a whole percentage", () => {
    expect(zoomLabel(1)).toBe("100%");
    expect(zoomLabel(1.44)).toBe("144%");
    expect(zoomLabel(0.5)).toBe("50%");
  });
});

describe("ReadingPositions", () => {
  const design = { specificationId: "spec-1", path: "design.md" };

  it("keeps one position per document and mode", () => {
    const positions = new ReadingPositions();
    expect(positions.get(design, "read")).toBeNull();
    positions.set(design, "read", { x: 0, y: 420 });
    positions.set(design, "source", { x: 0, y: 12 });
    positions.set({ specificationId: "spec-2", path: "design.md" }, "read", { x: 0, y: 7 });
    expect(positions.get(design, "read")).toEqual({ x: 0, y: 420 });
    expect(positions.get(design, "source")).toEqual({ x: 0, y: 12 });
    expect(positions.get({ specificationId: "spec-1", path: "tasks.md" }, "read")).toBeNull();
  });
});
