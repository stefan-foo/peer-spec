import { describe, expect, it } from "vitest";

import { windowRouteFrom } from "./windowRoute";

describe("windowRouteFrom", () => {
  it("shows the application in a window without a query", () => {
    expect(windowRouteFrom("")).toEqual({ kind: "main" });
    expect(windowRouteFrom("?other=1")).toEqual({ kind: "main" });
    expect(windowRouteFrom("?discussion=")).toEqual({ kind: "main" });
  });

  it("shows one discussion in a window opened for it", () => {
    expect(windowRouteFrom("?discussion=0b9e9f0e-2a39-4f43-8d52-3f1d4f7f2c11")).toEqual({
      kind: "discussion",
      conversationId: "0b9e9f0e-2a39-4f43-8d52-3f1d4f7f2c11",
    });
  });
});
