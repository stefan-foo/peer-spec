import { describe, expect, it } from "vitest";

import { dialogPosition } from "./designSelection";

describe("dialogPosition", () => {
  const placement = {
    anchor: { left: 40, top: 300, right: 240, bottom: 340 },
    stage: { width: 1000, height: 600 },
    reservedBottom: 0,
  };

  it("goes under the element when it fits and above it when it does not", () => {
    expect(dialogPosition(placement, { width: 420, height: 80 })).toEqual({ left: 40, top: 348, side: "below" });
    expect(dialogPosition(placement, { width: 420, height: 250 })).toEqual({ left: 40, top: 42, side: "above" });
  });

  it("keeps its side when it grows, rising only as far as the stage needs", () => {
    const closed = dialogPosition(placement, { width: 420, height: 80 });
    const opened = dialogPosition(placement, { width: 640, height: 300 }, closed.side);
    expect(opened).toEqual({ left: 40, top: 600 - 300 - 8, side: "below" });
  });

  it("stays inside the stage when the element is scrolled out of it", () => {
    const size = { width: 420, height: 80 };
    const above = { ...placement, anchor: { left: 40, top: -300, right: 240, bottom: -260 } };
    expect(dialogPosition(above, size, "below").top).toBe(8);
    const beneath = { ...placement, anchor: { left: 40, top: 900, right: 240, bottom: 940 } };
    expect(dialogPosition(beneath, size, "above").top).toBe(600 - 80 - 8);
    expect(dialogPosition(beneath, size).top).toBe(600 - 80 - 8);
  });
});
