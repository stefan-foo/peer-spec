import { describe, expect, it, vi } from "vitest";

import { messageText } from "./messageText";

const noReferences = () => Promise.resolve([]);

describe("messageText", () => {
  it("shows each # reference as its words and asks for references only when the text may hold one", async () => {
    const reference = "[#REQ-012](peer-ref:requirement/REQ-012)";
    const body = `Check ${reference} now`;
    const start = body.indexOf(reference);
    const references = vi.fn(() =>
      Promise.resolve([
        {
          kind: "requirement" as const,
          label: "#REQ-012",
          passage: null,
          start_utf8: start,
          end_utf8: start + reference.length,
          start_utf16: start,
          end_utf16: start + reference.length,
        },
      ]),
    );
    const peers = vi.fn(() => Promise.resolve([]));
    expect(await messageText(body, { skills: () => Promise.resolve([]), peers, references })).toBe(
      "Check #REQ-012 now",
    );
    expect(peers).not.toHaveBeenCalled();
    await messageText("No references", { skills: () => Promise.resolve([]), peers, references });
    expect(references).toHaveBeenCalledTimes(1);
  });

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
    const text = await messageText(body, {
      skills: () => Promise.resolve([]),
      peers,
      references: noReferences,
    });
    expect(text).toBe("Ask @Jana about **51**");
  });

  it("does not ask for tokens a body cannot hold, and fails when the core cannot locate mentions", async () => {
    const peers = vi.fn(() => Promise.resolve([]));
    expect(
      await messageText("Plain `code`", {
        skills: () => Promise.resolve([]),
        peers,
        references: noReferences,
      }),
    ).toBe("Plain `code`");
    expect(peers).not.toHaveBeenCalled();
    await expect(
      messageText("Text", {
        skills: () => Promise.reject(new Error("core unavailable")),
        peers,
        references: noReferences,
      }),
    ).rejects.toThrow("core unavailable");
  });
});
