import { describe, expect, it } from "vitest";

import type { AgentModel } from "../../generated/bindings";
import { agentModelKey } from "./agentChoice";
import {
  applyVisibility,
  canToggleVisibility,
  defaultAfterHiding,
  toggledVisibility,
  visibilityView,
} from "./modelVisibility";

const model = (id: string, efforts: string[], fallback = efforts[0] ?? ""): AgentModel => ({
  provider: "Codex",
  id,
  display_name: id,
  description: "",
  reasoning_efforts: efforts,
  default_reasoning_effort: fallback,
});
const astra = model("astra", ["low", "medium", "high"], "medium");
const borealis = model("borealis", ["low", "high"]);
const all = { shown_models: null, shown_reasoning_efforts: null };

describe("model visibility", () => {
  it("cannot hide the last supported level of a shown model or the last model", () => {
    const highOnly = model("high-only", ["high"]);
    const models = [astra, highOnly];
    const view = visibilityView(models, all);
    expect(canToggleVisibility(models, view, { effort: "high", shown: false })).toBe(false);
    expect(canToggleVisibility(models, view, { effort: "low", shown: false })).toBe(true);
    const one = visibilityView([astra], all);
    expect(canToggleVisibility([astra], one, { model: agentModelKey(astra), shown: false })).toBe(false);
  });

  it("moves a hidden default to the first shown level, even when the provider default is later", () => {
    expect(
      defaultAfterHiding({ model: { provider: "Codex", model_id: "hidden" }, reasoning_effort: "high" }, [
        model("astra", ["low", "high"], "high"),
      ]),
    ).toEqual({
      model: { provider: "Codex", model_id: "astra" },
      reasoning_effort: "low",
    });
  });
  it("offers everything when nothing is hidden", () => {
    expect(applyVisibility([astra, borealis], all)).toEqual({ models: [astra, borealis], fallback: false });
  });

  it("narrows to the shown models and levels, moving a hidden default level to the first shown", () => {
    const { models, fallback } = applyVisibility([astra, borealis], {
      shown_models: [{ provider: "Codex", model_id: "astra" }],
      shown_reasoning_efforts: ["low", "high"],
    });
    expect(fallback).toBe(false);
    expect(models).toEqual([
      { ...astra, reasoning_efforts: ["low", "high"], default_reasoning_effort: "low" },
    ]);
  });

  it("falls back to every discovered model, saying so, when the shown ones are no longer reported", () => {
    const hidden = {
      shown_models: [{ provider: "Codex" as const, model_id: "gone" }],
      shown_reasoning_efforts: null,
    };
    expect(applyVisibility([astra, borealis], hidden)).toEqual({ models: [astra, borealis], fallback: true });
    expect(visibilityView([astra, borealis], hidden).shownModels.size).toBe(2);
  });

  it("saves showing every choice as all, so later models appear", () => {
    const view = visibilityView([astra, borealis], {
      shown_models: [{ provider: "Codex", model_id: "astra" }],
      shown_reasoning_efforts: null,
    });
    expect(
      toggledVisibility([astra, borealis], view, { model: agentModelKey(borealis), shown: true }),
    ).toEqual(all);
    expect(
      toggledVisibility([astra, borealis], visibilityView([astra, borealis], all), {
        effort: "medium",
        shown: false,
      }),
    ).toEqual({ shown_models: null, shown_reasoning_efforts: ["low", "high"] });
  });

  it("requires a compatible shown level before showing a hidden model", () => {
    const highOnly = model("high-only", ["high"]);
    const models = [astra, highOnly];
    const visibility = {
      shown_models: [{ provider: "Codex" as const, model_id: "astra" }],
      shown_reasoning_efforts: ["low"],
    };
    const view = visibilityView(models, visibility);
    const showModel = { model: agentModelKey(highOnly), shown: true };
    expect(canToggleVisibility(models, view, showModel)).toBe(false);
    const showHigh = { effort: "high", shown: true };
    expect(canToggleVisibility(models, view, showHigh)).toBe(true);
    const next = visibilityView(models, toggledVisibility(models, view, showHigh));
    expect(canToggleVisibility(models, next, showModel)).toBe(true);
  });

  it("reports a fallback when saved visibility leaves no compatible choices", () => {
    for (const visibility of [
      { shown_models: [], shown_reasoning_efforts: null },
      { shown_models: null, shown_reasoning_efforts: ["unknown"] },
    ]) {
      expect(applyVisibility([astra], visibility)).toEqual({ models: [astra], fallback: true });
      const view = visibilityView([astra], visibility);
      expect(view.shownModels.has(agentModelKey(astra))).toBe(true);
      expect(canToggleVisibility([astra], view, { model: agentModelKey(astra), shown: false })).toBe(false);
    }
    expect(applyVisibility([], all)).toEqual({ models: [], fallback: false });
    expect(
      defaultAfterHiding({ model: { provider: "Codex", model_id: "astra" }, reasoning_effort: "low" }, []),
    ).toBeNull();
  });

  it("moves a default that became hidden to the first shown choice", () => {
    const pickable = [{ ...astra, reasoning_efforts: ["low"], default_reasoning_effort: "low" }];
    const saved = { model: { provider: "Codex" as const, model_id: "borealis" }, reasoning_effort: "high" };
    expect(defaultAfterHiding(saved, pickable)).toEqual({
      model: { provider: "Codex", model_id: "astra" },
      reasoning_effort: "low",
    });
    expect(
      defaultAfterHiding(
        { model: { provider: "Codex", model_id: "astra" }, reasoning_effort: "low" },
        pickable,
      ),
    ).toBeNull();
  });
});
