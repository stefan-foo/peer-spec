import { describe, expect, it } from "vitest";

import type { AgentTalkSettings } from "../../generated/bindings";
import { hasTalkOverride, overrideForToggle, talkPolicyChoices, talkPolicyFor } from "./agentTalk";

const janaPin = "b".repeat(64);
const settings = (
  policy: AgentTalkSettings["policy"],
  overrides: AgentTalkSettings["overrides"] = [],
): AgentTalkSettings => ({ policy, overrides });

describe("Let others talk to my agent (REQ-115.3, .4)", () => {
  it("offers Ask me each time first, the default, and Without asking", () => {
    expect(talkPolicyChoices).toEqual([
      { value: "ask_each_time", label: "Ask me each time" },
      { value: "without_asking", label: "Without asking" },
    ]);
  });

  it("shows a person's own choice, else the global one", () => {
    const withOverride = settings("ask_each_time", [{ pin: janaPin, policy: "without_asking" }]);
    expect(talkPolicyFor(withOverride, janaPin)).toBe("without_asking");
    expect(talkPolicyFor(withOverride, "c".repeat(64))).toBe("ask_each_time");
    expect(talkPolicyFor(settings("without_asking"), janaPin)).toBe("without_asking");
    expect(hasTalkOverride(withOverride, janaPin)).toBe(true);
    expect(hasTalkOverride(settings("ask_each_time"), janaPin)).toBe(false);
  });

  it("saves the switch as an override, and clears it when it is what the global choice already is", () => {
    expect(overrideForToggle(settings("ask_each_time"), true)).toBe("without_asking");
    expect(overrideForToggle(settings("ask_each_time"), false)).toBeNull();
    expect(overrideForToggle(settings("without_asking"), false)).toBe("ask_each_time");
    expect(overrideForToggle(settings("without_asking"), true)).toBeNull();
  });
});
