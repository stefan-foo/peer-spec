import { describe, expect, it } from "vitest";

import { claudeCodeStateView } from "./claudeCodeState";

describe("claudeCodeStateView", () => {
  it("names each state and guides only the ones that block turns", () => {
    expect(claudeCodeStateView("Ready")).toEqual({ label: "Ready", unavailable: false, guidance: null });
    expect(claudeCodeStateView("Disabled").label).toBe("Off");
    expect(claudeCodeStateView("NotInstalled")).toMatchObject({ label: "Not installed", unavailable: true });
    expect(claudeCodeStateView("NotSignedIn").guidance).toContain("Sign in through Claude Code itself");
    expect(claudeCodeStateView({ TooOld: { minimum: "2.1.293" } })).toMatchObject({
      label: "Too old",
      guidance: "Update Claude Code to 2.1.293 or newer, then check again.",
    });
    expect(claudeCodeStateView({ Unavailable: { reason: "timed out" } }).guidance).toBe("timed out");
  });
});
