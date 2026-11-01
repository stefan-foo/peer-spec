import { describe, expect, it } from "vitest";

import { selectionOffers, tooLongReason } from "./messageSelectionModel";

const reader = { canWrite: true, canStartSideChat: true, inSideChat: false, tooLong: false, chips: 0 };

describe("what the bar over a selection in a message offers", () => {
  it("offers Reply and Start a side chat", () => {
    expect(selectionOffers(reader)).toEqual({ reply: { enabled: true }, sideChat: { enabled: true } });
  });

  it("offers nothing to a reader who may not write, and Reply alone to one who may not start discussions", () => {
    expect(selectionOffers({ ...reader, canWrite: false, canStartSideChat: false })).toBeNull();
    expect(selectionOffers({ ...reader, canStartSideChat: false })).toEqual({
      reply: { enabled: true },
      sideChat: null,
    });
  });

  it("offers Reply alone inside a side chat (one level only)", () => {
    expect(selectionOffers({ ...reader, inSideChat: true })?.sideChat).toBeNull();
  });

  it("disables both actions with the reason for a selection that is too long", () => {
    const reason = { enabled: false, reason: tooLongReason };
    expect(selectionOffers({ ...reader, tooLong: true })).toEqual({ reply: reason, sideChat: reason });
  });

  it("disables Reply alone once the message holds twenty excerpts", () => {
    const offers = selectionOffers({ ...reader, chips: 20 });
    expect(offers?.reply).toMatchObject({ enabled: false });
    expect(offers?.sideChat).toEqual({ enabled: true });
  });
});
