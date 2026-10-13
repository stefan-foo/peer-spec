import type { DiscussionComposerMode } from "../../generated/bindings";

/** The sole agent mention selects Ask from Comment; Ask/Edit already address the sender's agent. */
export function addressedMode(mode: DiscussionComposerMode, text: string): DiscussionComposerMode {
  return mode === "comment" && /(?:^|[\s(])@agent(?=$|[\s.,!?:;)])/.test(text) ? "ask" : mode;
}
