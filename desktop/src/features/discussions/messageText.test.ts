import { describe, expect, it, vi } from "vitest";

import { messageText } from "./messageText";

describe("messageText", () => {
  it("keeps the Markdown and shows each token as its label for this reader", async () => {
    const pin = "ab".repeat(32);
    const token = `[@Jana](peer-person:${pin})`;
    const body = `Ask ${token} about **51**`;
    const start = body.indexOf(token);
    const peers = vi.fn(() =>
      Promise.resolve([
        {
          kind: "person" as const,
          pin,
          label: "@Jana",
          names_reader: false,
          person: null,
          start_utf8: start,
          end_utf8: start + token.length,
          start_utf16: start,
          end_utf16: start + token.length,
        },
      ]),
    );
    const text = await messageText(body, { skills: () => Promise.resolve([]), peers });
    expect(text).toBe("Ask @Jana about **51**");
  });

  it("does not ask for tokens a body cannot hold, and fails when the core cannot locate mentions", async () => {
    const peers = vi.fn(() => Promise.resolve([]));
    expect(await messageText("Plain `code`", { skills: () => Promise.resolve([]), peers })).toBe(
      "Plain `code`",
    );
    expect(peers).not.toHaveBeenCalled();
    await expect(
      messageText("Text", { skills: () => Promise.reject(new Error("core unavailable")), peers }),
    ).rejects.toThrow("core unavailable");
  });
});
