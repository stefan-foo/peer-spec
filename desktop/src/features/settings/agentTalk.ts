import type { AgentTalkPolicy, AgentTalkSettings } from "../../generated/bindings";

/**
 * "Let others talk to my agent" (SPEC-018 REQ-115.3, .4) as the interface presents it. The core
 * stores the global choice and the per-person overrides and applies them when a request arrives;
 * this only words the choices and says which one a person's card shows and saves.
 */

/** The global choice, in the order shown: the default first. */
export const talkPolicyChoices: ReadonlyArray<{ value: AgentTalkPolicy; label: string }> = [
  { value: "ask_each_time", label: "Ask me each time" },
  { value: "without_asking", label: "Without asking" },
];

/** The explanation behind the setting's info icon. */
export const talkPolicyInfo = {
  title: "About letting others talk to your agent",
  details:
    "Another person can tag your agent only in a discussion where you have already tagged it yourself. With Ask me each time, their message waits for you to approve or decline it and nothing runs until you approve. With Without asking, your agent answers as soon as the message arrives, on your computer and with your model choice. You can choose differently for one person.",
};

/** What applies to the person with device key `pin`: their own choice, else the global one. */
export function talkPolicyFor(settings: AgentTalkSettings, pin: string): AgentTalkPolicy {
  return settings.overrides.find((entry) => entry.pin === pin)?.policy ?? settings.policy;
}

/** Whether the person with device key `pin` has a choice of their own. */
export function hasTalkOverride(settings: AgentTalkSettings, pin: string): boolean {
  return settings.overrides.some((entry) => entry.pin === pin);
}

/**
 * The override to save when "Talk to my agent without asking" is switched `on` or off for a person:
 * the matching policy, or `null` (follow the global choice) when that is what the global choice
 * already is, so a later change of the global choice reaches this person too.
 */
export function overrideForToggle(settings: AgentTalkSettings, on: boolean): AgentTalkPolicy | null {
  const wanted: AgentTalkPolicy = on ? "without_asking" : "ask_each_time";
  return wanted === settings.policy ? null : wanted;
}
