import { describe, expect, it } from "vitest";

import { isViewerReady, viewerLoadMessage } from "./pluginViewerMessages";

describe("extension viewer messages", () => {
  it("accepts only the ready message", () => {
    expect(isViewerReady({ type: "peer-spec/ready" })).toBe(true);
    expect(isViewerReady({ type: "peer-spec/load" })).toBe(false);
    expect(isViewerReady({ type: "ready" })).toBe(false);
    expect(isViewerReady("peer-spec/ready")).toBe(false);
    expect(isViewerReady(null)).toBe(false);
    expect(isViewerReady(undefined)).toBe(false);
  });

  it("builds the version 1 load message", () => {
    const document = { path: "a.hello.json", source: "{}", revision: "r1" };
    expect(viewerLoadMessage(document, "dark")).toEqual({
      type: "peer-spec/load",
      version: 1,
      document,
      appearance: "dark",
    });
  });
});
