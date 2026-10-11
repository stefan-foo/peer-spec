import { describe, expect, it } from "vitest";
import { activity, job } from "./editingFixtures";
import { ordinal, sessionDestination, sessionJobLabel } from "./oneSessionModel";

describe("One session destination", () => {
  it("uses the core position including the active request, and routes by origin discussion", () => {
    const running = job("edit", { state: "Running", session_position: 1 });
    const queued = job("ask", { session_position: 2 });
    const state = activity([running, queued], { effective_mode: "SingleWorker" });
    expect(sessionJobLabel(queued)).toBe("In session · 2nd in line");
    expect(sessionDestination(state, queued.conversation_id)).toBe("One session · 2nd in line");
    expect(sessionDestination(state, queued.conversation_id, true)).toBe("One session · 3rd in line");
    expect(sessionDestination(state, "new")).toBe("One session · 3rd in line");
    expect(sessionDestination(activity([]), "new")).toBeNull();
    expect(sessionDestination(activity([], { effective_mode: "SingleWorker" }), "new")).toBe("One session");
  });
  it("words ordinals correctly across teens", () => {
    expect([1, 2, 3, 4, 11, 12, 13, 21].map(ordinal)).toEqual([
      "1st",
      "2nd",
      "3rd",
      "4th",
      "11th",
      "12th",
      "13th",
      "21st",
    ]);
  });
});
