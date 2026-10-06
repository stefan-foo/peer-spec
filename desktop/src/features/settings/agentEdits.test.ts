import { describe, expect, it } from "vitest";

import type { AgentModel, EditingOptions } from "../../generated/bindings";
import {
  idleChoices,
  idleMinutes,
  idleValue,
  sameAsDiscussions,
  selectionForModel,
  withWorker,
  workerModelChoices,
  workerReasoningChoices,
} from "./agentEdits";
import { modelKey } from "./agentChoice";

const model: AgentModel = {
  provider: "Codex",
  id: "gpt-x",
  display_name: "GPT X",
  description: "",
  reasoning_efforts: ["low", "high"],
  default_reasoning_effort: "low",
};

const options: EditingOptions = {
  default_mode: "ParallelSessions",
  conflict_policy: "CurrentBehavior",
  fresh_context: false,
  worker_model: null,
  worker_reasoning: null,
  idle_context_minutes: null,
};

describe("worker defaults", () => {
  it("writes the worker's model and effort together, and clears both together", () => {
    const chosen = withWorker(options, selectionForModel(model));
    expect(chosen.worker_model).toEqual({ provider: "Codex", model_id: "gpt-x" });
    expect(chosen.worker_reasoning).toBe("low");
    const cleared = withWorker(chosen, selectionForModel(null));
    expect(cleared.worker_model).toBeNull();
    expect(cleared.worker_reasoning).toBeNull();
  });

  it("keeps a saved model that the provider does not offer, saying what is known about it", () => {
    const saved = { provider: "Codex", model_id: "old" } as const;
    expect(workerModelChoices(saved, null).map((choice) => choice.label)).toEqual([
      "Same as discussions",
      "old (saved)",
    ]);
    expect(workerModelChoices(saved, [model]).map((choice) => choice.label)).toEqual([
      "Same as discussions",
      "GPT X",
      "Unavailable: old",
    ]);
    expect(workerModelChoices(null, [model]).map((choice) => choice.value)).toEqual([
      sameAsDiscussions,
      modelKey({ provider: "Codex", model_id: "gpt-x" }),
    ]);
  });

  it("keeps a saved effort that the model does not offer", () => {
    expect(workerReasoningChoices(["low", "high"], "high").map((choice) => choice.label)).toEqual([
      "Low",
      "High",
    ]);
    expect(workerReasoningChoices(["low"], "max").map((choice) => choice.label)).toEqual([
      "Low",
      "Max (saved)",
    ]);
    expect(workerReasoningChoices(null, "high").map((choice) => choice.label)).toEqual(["High (saved)"]);
  });
});

describe("inactivity choices", () => {
  it("stores disabled as null and lists a custom saved value once", () => {
    expect(idleMinutes("0")).toBeNull();
    expect(idleMinutes("60")).toBe(60);
    expect(idleValue(null)).toBe("0");
    expect(idleChoices(null).map((choice) => choice.label)).toEqual(["Disabled", "10 minutes", "1 hour"]);
    expect(idleChoices(60).map((choice) => choice.label)).toEqual(["Disabled", "10 minutes", "1 hour"]);
    expect(idleChoices(45).map((choice) => choice.label)).toEqual([
      "Disabled",
      "10 minutes",
      "1 hour",
      "45 minutes",
    ]);
  });
});
