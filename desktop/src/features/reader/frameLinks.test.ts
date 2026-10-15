import { describe, expect, it, vi } from "vitest";

import { type FrameLink, linkMenuActions, parseLinkMenu } from "./frameLinks";

const bounds = { left: 100, top: 40, width: 800, height: 2000 };

describe("a link menu request", () => {
  it("places the menu at the frame's fractions in window coordinates", () => {
    expect(
      parseLinkMenu(
        { kind: "document", target: "design.md", fragment: "md-goals", line: null, x: 0.25, y: 0.5 },
        bounds,
      ),
    ).toEqual({
      link: { kind: "document", path: "design.md", fragment: "md-goals" },
      left: 300,
      top: 1040,
    });
  });

  it("reads each kind of link and refuses a payload that is not one", () => {
    const place = { fragment: null, x: 0, y: 0 };
    expect(
      parseLinkMenu({ ...place, kind: "citation", target: "../src/A.java", line: 1 }, bounds)?.link,
    ).toEqual({
      kind: "citation",
      path: "../src/A.java",
      line: 1,
    });
    expect(
      parseLinkMenu({ ...place, kind: "external", target: "https://example.com", line: null }, bounds)?.link,
    ).toEqual({ kind: "external", url: "https://example.com" });
    for (const payload of [
      null,
      { ...place, kind: "citation", target: "a.rs", line: null },
      { ...place, kind: "other", target: "a.rs", line: null },
      { ...place, kind: "document", target: 7, line: null },
      { kind: "document", target: "a.md", fragment: null, line: null, x: "0", y: 0 },
    ]) {
      expect(parseLinkMenu(payload, bounds)).toBeNull();
    }
  });
});

describe("the menu of a link", () => {
  const labels = (link: FrameLink, actions: Parameters<typeof linkMenuActions>[1]) =>
    linkMenuActions(link, actions).map((entry) => entry.label);
  const everything = { open: vi.fn(), openExternally: vi.fn() };

  it("offers Open and Open in external app for a document or file", () => {
    for (const link of [
      { kind: "document", path: "design.md", fragment: null },
      { kind: "citation", path: "../src/A.java", line: 1 },
    ] satisfies FrameLink[]) {
      expect(labels(link, everything)).toEqual(["Open", "Open in external app"]);
    }
  });

  it("offers one entry that opens a web or mail link in the application that handles it", () => {
    expect(labels({ kind: "external", url: "https://example.com" }, everything)).toEqual(["Open in browser"]);
    expect(labels({ kind: "external", url: "MAILTO:team@example.com" }, everything)).toEqual([
      "Open in mail app",
    ]);
  });

  it("leaves out what the owner cannot do and runs the entry that was chosen", () => {
    const document: FrameLink = { kind: "document", path: "design.md", fragment: "md-goals" };
    expect(labels(document, { openExternally: everything.openExternally })).toEqual(["Open in external app"]);
    const entries = linkMenuActions(document, everything);
    for (const entry of entries) {
      if ("onSelect" in entry) entry.onSelect();
    }
    expect(everything.open).toHaveBeenCalledWith(document);
    expect(everything.openExternally).toHaveBeenCalledWith(document);
  });
});
