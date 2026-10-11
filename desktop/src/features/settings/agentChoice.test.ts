import { describe, expect, it } from "vitest";

import type { AgentConfiguration, AgentModel, AgentSetup, AgentSwitches } from "../../generated/bindings";
import {
  describeChoice,
  discussionChoice,
  pairForModel,
  selectionWithDefault,
  updatedText,
  withSwitch,
} from "./agentChoice";

function model(id: string, efforts: string[], fallback: string): AgentModel {
  return {
    provider: "Codex",
    id,
    display_name: `Model ${id}`,
    description: "",
    reasoning_efforts: efforts,
    default_reasoning_effort: fallback,
  };
}

const advertised = [model("a", ["low", "high"], "low"), model("b", ["medium"], "medium")];
const saved = { model: { provider: "Codex" as const, model_id: "a" }, reasoning_effort: "high" };

describe("the pop-ups of a model choice", () => {
  it("lists the advertised models and the efforts of the selected one", () => {
    const view = describeChoice(saved, advertised);
    expect(view.modelOptions.map((option) => option.label)).toEqual(["Model a", "Model b"]);
    expect(view.modelValue).toBe("Codex:a");
    expect(view.effortOptions.map((option) => option.label)).toEqual(["Low", "High"]);
    expect(view.effortValue).toBe("high");
    expect(view.unavailable).toBe(false);
  });

  it("keeps a saved model that is no longer advertised, marked, instead of replacing it", () => {
    const gone = { model: { provider: "Codex" as const, model_id: "old" }, reasoning_effort: "high" };
    const view = describeChoice(gone, advertised);
    expect(view.unavailable).toBe(true);
    expect(view.modelValue).toBe("Codex:old");
    expect(view.modelOptions[0]?.label).toBe("old (saved, unavailable)");
    expect(view.effortValue).toBe("high");
  });

  it("does not call a saved model unavailable before any discovery", () => {
    const view = describeChoice(saved, null);
    expect(view.unavailable).toBe(false);
    expect(view.modelOptions).toEqual([{ value: "Codex:a", label: "a" }]);
  });

  it("shows an unset choice as a placeholder with no reasoning to choose", () => {
    const view = describeChoice(null, advertised);
    expect(view.modelValue).toBe("");
    expect(view.modelOptions[0]).toMatchObject({ label: "Choose a model", disabled: true });
    expect(view.effortOptions).toHaveLength(1);
  });

  it("resets the effort to the model's default when the model changes", () => {
    expect(pairForModel(advertised, "Codex:b")).toEqual({
      model: { provider: "Codex", model_id: "b" },
      reasoning_effort: "medium",
    });
    expect(pairForModel(advertised, "Codex:missing")).toBeUndefined();
  });
});

describe("the default model of discussions", () => {
  const configuration: AgentConfiguration = {
    executable_path: "codex",
    model: { provider: "Codex", model_id: "c" },
    reasoning_effort: "low",
  };

  it("prefers the saved discussion defaults, then the provider selection", () => {
    expect(discussionChoice(saved, undefined)).toBe(saved);
    expect(discussionChoice(null, configuration)).toEqual({
      model: configuration.model,
      reasoning_effort: "low",
    });
    expect(discussionChoice(null, null)).toBeNull();
    expect(discussionChoice(undefined, configuration)).toBeUndefined();
    expect(discussionChoice(null, undefined)).toBeUndefined();
  });
});

describe("saving a default model", () => {
  const switches: AgentSwitches = {
    mcp_servers_enabled: true,
    plugins_enabled: false,
    skills_enabled: true,
    debug_diagnostics: false,
  };
  const setup: AgentSetup = {
    executable_path: "C:/codex.exe",
    available: true,
    diagnostic: null,
    models: advertised,
    configuration: null,
    providers: [],
  };

  it("starts the first selection from the resolved executable and the saved switches", () => {
    expect(selectionWithDefault(null, switches, setup, saved)).toEqual({
      executable_path: "C:/codex.exe",
      model: saved.model,
      reasoning_effort: "high",
      ...switches,
    });
  });

  it("keeps an existing selection's executable and never resets the switches", () => {
    const existing: AgentConfiguration = {
      executable_path: "D:/codex.exe",
      model: { provider: "Codex", model_id: "a" },
      reasoning_effort: "low",
    };
    expect(selectionWithDefault(existing, switches, setup, saved)).toEqual({
      executable_path: "D:/codex.exe",
      model: saved.model,
      reasoning_effort: "high",
      ...switches,
    });
    expect(withSwitch(switches, "skills_enabled", false)).toEqual({ ...switches, skills_enabled: false });
  });
});

describe("the update time", () => {
  it("says when the models were loaded", () => {
    expect(updatedText(new Date(2026, 9, 6, 14, 2), "en-GB")).toBe("Updated 14:02");
  });
});
