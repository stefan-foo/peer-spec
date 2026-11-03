import { describe, expect, it } from "vitest";

import type { DesignPictureClip, DesignPlaceComponent, DesignPlaceDetails, DesignPlaceTarget } from "../../generated/bindings";
import { closeUpClip } from "./designPictures";

describe("closeUpClip", () => {
  // The design (393 × 852) drawn at half size with its frame box at (100, 50) in the window; the screen's
  // clip is the part of it the stage shows.
  const screen: DesignPictureClip = { screen_path: "select.html", x: 100, y: 50, width: 196.5, height: 300, frame_scale: 0.5, place: null };
  const box = { left: 100, top: 50 } as DOMRect;
  const viewport = { width: 393, height: 852 };
  const details: DesignPlaceDetails = {
    bounds: { x: 60, y: 120, width: 40, height: 20 },
    viewport: { width: 393, height: 852, name: null },
    styles: {},
    role: "",
    name: "",
    component: null,
  };
  const table: DesignPlaceComponent = {
    offset: 80,
    reason: "Own",
    tag: "table",
    role: "table",
    name: "Plans",
    children: 3,
    bounds: { x: 20, y: 100, width: 300, height: 90 },
    item: null,
    cell: { row: 2, column: 2, row_header: "Pro", column_header: "Price" },
  };
  const element: DesignPlaceTarget = { Element: { offset: 120, stand_in: null } };
  const point = (x: number, y: number): DesignPlaceTarget => ({
    Point: { offset: 120, stand_in: null, point: { x, y, viewport_width: 393, viewport_height: 852 } },
  });

  it("crops the screen's clip around a point and names its place", () => {
    expect(closeUpClip(screen, box, viewport, { target: point(200, 300), details }, 2)).toEqual({
      ...screen,
      x: 100 + (200 - 48) * 0.5,
      y: 50 + (300 - 48) * 0.5,
      width: 48,
      height: 48,
      place: 2,
    });
  });

  it("keeps a close-up inside the part of the screen that is shown", () => {
    const corner = closeUpClip(screen, box, viewport, { target: point(10, 10), details }, 1);
    expect(corner).toMatchObject({ x: 100, y: 50, width: (10 + 48) * 0.5, height: (10 + 48) * 0.5, place: 1 });
  });

  it("crops around an area with a margin", () => {
    const area: DesignPlaceTarget = { Area: { region: { x: 40, y: 100, width: 120, height: 60, viewport_width: 393, viewport_height: 852 } } };
    expect(closeUpClip(screen, box, viewport, { target: area, details }, 3)).toMatchObject({
      x: 100 + 24 * 0.5,
      y: 50 + 84 * 0.5,
      width: 152 * 0.5,
      height: 92 * 0.5,
      place: 3,
    });
  });

  it("crops around a pointed element's whole component with a margin, or the element without one", () => {
    expect(closeUpClip(screen, box, viewport, { target: element, details: { ...details, component: table } }, 4)).toMatchObject({
      x: 100 + 4 * 0.5,
      y: 50 + 84 * 0.5,
      width: 332 * 0.5,
      height: 122 * 0.5,
      place: 4,
    });
    expect(closeUpClip(screen, box, viewport, { target: element, details }, 1)).toMatchObject({
      x: 100 + 44 * 0.5,
      y: 50 + 104 * 0.5,
      width: 72 * 0.5,
      height: 52 * 0.5,
    });
  });

  it("has an empty clip for a place that is not shown, and none for the screen", () => {
    expect(closeUpClip(screen, box, viewport, { target: point(200, 800), details }, 1)).toMatchObject({ width: 0, height: 0, place: 1 });
    expect(closeUpClip(screen, box, { width: 1280, height: 800 }, { target: point(200, 300), details }, 1)).toMatchObject({ width: 0, height: 0, place: 1 });
    expect(closeUpClip(screen, box, { width: 1280, height: 800 }, { target: element, details }, 1)).toMatchObject({ width: 0, height: 0 });
    expect(closeUpClip(screen, box, viewport, { target: "Screen", details }, 1)).toBeNull();
  });
});
