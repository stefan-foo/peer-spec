import { describe, expect, it, vi } from "vitest";

// The core's saved value: `prompt_refinement_settings` reads it, the save replaces it whole.
let saved: Record<string, unknown> = {};
vi.mock("./host", () => ({
  call: async (command: string, args?: { settings: Record<string, unknown> }) => {
    await new Promise((resolve) => setTimeout(resolve, 5));
    if (command === "prompt_refinement_settings") return { ...saved };
    if (command === "save_prompt_refinement_settings" && args !== undefined) saved = args.settings;
    return null;
  },
}));

const { updatePromptRefinementModel } = await import("./prompts");

describe("updatePromptRefinementModel", () => {
  it("replaces the model and keeps the saved instructions, also when updates overlap", async () => {
    saved = { instructions: "Be brief.", model: { kind: "inherit" } };
    const first = {
      kind: "explicit",
      selection: { model: { provider: "Codex", model_id: "a" }, reasoning_effort: "low" },
    } as const;
    const second = {
      kind: "explicit",
      selection: { model: { provider: "Codex", model_id: "b" }, reasoning_effort: "high" },
    } as const;
    await Promise.all([updatePromptRefinementModel(first), updatePromptRefinementModel(second)]);
    expect(saved).toEqual({ instructions: "Be brief.", model: second });
  });
});
