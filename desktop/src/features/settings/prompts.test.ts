import { describe, expect, it } from "vitest";

import type { AgentPromptTemplates } from "../../generated/bindings";
import { refinementToSave, refinerModelRequired, templatesEqual, withTemplate } from "./prompts";

const templates: AgentPromptTemplates = {
  ask: "a {{comment}}",
  request_edit: "r {{comment}}",
  steer: "{{comment}}",
};

describe("comment prompt drafts", () => {
  it("changes one action's wording and compares by content", () => {
    const edited = withTemplate(templates, "request_edit", "x {{comment}}");
    expect(edited.request_edit).toBe("x {{comment}}");
    expect(edited.ask).toBe(templates.ask);
    expect(templatesEqual(edited, templates)).toBe(false);
    expect(templatesEqual(withTemplate(edited, "request_edit", templates.request_edit), templates)).toBe(
      true,
    );
  });
});

describe("refiner instructions", () => {
  it("are saved with the model read just before, and refused with the reason while none is set", () => {
    const model = { model: { provider: "Codex", model_id: "m" }, reasoning_effort: "high" } as const;
    expect(refinementToSave({ instructions: "old", model }, "new")).toEqual({ instructions: "new", model });
    expect(() => refinementToSave({ instructions: "old", model: null }, "new")).toThrow(refinerModelRequired);
  });
});
