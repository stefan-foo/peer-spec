import { describe, expect, it } from "vitest";

import type { AgentModel } from "../../generated/bindings";
import { advertisedModel, describeChoice, reasoningLabel, updatedText } from "./agentChoice";

function model(id: string, efforts: string[], fallback: string): AgentModel {
  return {
    provider: "codex",
    id,
    display_name: `Model ${id}`,
    description: "",
    reasoning_efforts: efforts,
    default_reasoning_effort: fallback,
    resolved_id: null,
    image_input: "Supported",
  };
}

const advertised = [model("a", ["low", "high"], "low"), model("b", ["medium"], "medium")];
const saved = { model: { provider: "codex" as const, model_id: "a" }, reasoning_effort: "high" };

describe("the pop-ups of a model choice", () => {
  it("lists the advertised models and the efforts of the selected one", () => {
    const view = describeChoice(saved, advertised);
    expect(view.modelOptions.map((option) => option.label)).toEqual(["Model a", "Model b"]);
    expect(view.modelValue).toBe("codex:a");
    expect(view.effortOptions.map((option) => option.label)).toEqual(["Low", "High"]);
    expect(view.effortValue).toBe("high");
    expect(view.unavailable).toBe(false);
  });

  it("marks an unlisted saved model without offering it in a picker", () => {
    const gone = { model: { provider: "codex" as const, model_id: "old" }, reasoning_effort: "high" };
    const view = describeChoice(gone, advertised);
    expect(view.unavailable).toBe(true);
    expect(view.modelValue).toBe("");
    expect(view.modelOptions.some((option) => option.value === "codex:old")).toBe(false);
    expect(view.effortValue).toBe("");
  });

  it("takes a choice saved under the full identifier for the alias that resolves to it", () => {
    const sonnet: AgentModel = {
      ...model("sonnet", ["high"], "high"),
      provider: "claude",
      resolved_id: "claude-sonnet-5-5",
    };
    const full = {
      model: { provider: "claude" as const, model_id: "claude-sonnet-5-5" },
      reasoning_effort: "high",
    };
    const view = describeChoice(full, [sonnet]);
    expect(view.unavailable).toBe(false);
    expect(view.modelValue).toBe("claude:sonnet");
    expect(advertisedModel([sonnet], full.model)).toBe(sonnet);
    expect(advertisedModel([sonnet], { provider: "codex", model_id: "claude-sonnet-5-5" })).toBeUndefined();
  });

  it("does not call a saved model unavailable before any discovery", () => {
    const view = describeChoice(saved, null);
    expect(view.unavailable).toBe(false);
    expect(view.modelOptions).toEqual([{ value: "codex:a", label: "a" }]);
  });

  it("shows an unset choice as a placeholder with no reasoning to choose", () => {
    const view = describeChoice(null, advertised);
    expect(view.modelValue).toBe("");
    expect(view.modelOptions[0]).toMatchObject({ label: "Choose a model", disabled: true });
    expect(view.effortOptions).toHaveLength(1);
  });
});

describe("the update time", () => {
  it("says when the models were loaded", () => {
    expect(updatedText(new Date(2026, 9, 6, 14, 2), "en-GB")).toBe("Updated 14:02");
  });
});

describe("the reasoning labels", () => {
  it("words each effort the way every picker does", () => {
    expect(["low", "medium", "high", "xhigh"].map(reasoningLabel)).toEqual([
      "Low",
      "Medium",
      "High",
      "Very high",
    ]);
  });
});
