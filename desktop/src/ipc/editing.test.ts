import { describe, expect, it, vi } from "vitest";

// The core's saved value: `editing_options` reads it after a delay, `save_editing_options` replaces it.
let saved: Record<string, unknown> = {};
vi.mock("./host", () => ({
  call: async (command: string, args?: { options: Record<string, unknown> }) => {
    await new Promise((resolve) => setTimeout(resolve, 5));
    if (command === "editing_options") return { ...saved };
    if (command === "save_editing_options" && args !== undefined) saved = args.options;
    return null;
  },
}));

const { updateEditingOptions } = await import("./editing");

describe("updateEditingOptions", () => {
  it("keeps both changes when two updates overlap", async () => {
    saved = { fresh_context: false, idle_context_minutes: 10 };
    await Promise.all([
      updateEditingOptions((current) => ({ ...current, fresh_context: true })),
      updateEditingOptions((current) => ({ ...current, idle_context_minutes: 30 })),
    ]);
    expect(saved).toEqual({ fresh_context: true, idle_context_minutes: 30 });
  });

  it("runs the next update after one that failed", async () => {
    saved = { fresh_context: false };
    const failed = updateEditingOptions(() => {
      throw new Error("refused");
    });
    const next = updateEditingOptions((current) => ({ ...current, fresh_context: true }));
    await expect(failed).rejects.toThrow("refused");
    await next;
    expect(saved).toEqual({ fresh_context: true });
  });
});
