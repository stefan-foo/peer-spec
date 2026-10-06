// @vitest-environment happy-dom
import { act, createElement as h } from "react";
import { describe, expect, it, vi } from "vitest";

import { click, fire, mount, query, queryOf } from "../../components/mountForTest";
import type { AgentModel } from "../../generated/bindings";
import type { ModelPair } from "./agentChoice";
import { ModelDefaultRow } from "./ModelDefaultRow";

const models: AgentModel[] = [
  {
    provider: "Codex",
    id: "a",
    display_name: "Model a",
    description: "",
    reasoning_efforts: ["low", "high"],
    default_reasoning_effort: "low",
  },
  {
    provider: "Codex",
    id: "b",
    display_name: "Model b",
    description: "",
    reasoning_efforts: ["medium"],
    default_reasoning_effort: "medium",
  },
];
const savedPair: ModelPair = { model: { provider: "Codex", model_id: "a" }, reasoning_effort: "high" };

function row(saved: ModelPair | null, write: (pair: ModelPair) => Promise<void>, copyFrom?: ModelPair) {
  return h(ModelDefaultRow, { label: "Diagram repair", saved, models, discovering: false, write, copyFrom });
}

describe("a model default row", () => {
  it("saves the new model with its own default effort at once", async () => {
    const write = vi.fn<(pair: ModelPair) => Promise<void>>().mockResolvedValue(undefined);
    const view = mount(row(savedPair, write));
    const select = queryOf(view.container, "select[aria-label='Diagram repair model']", HTMLSelectElement);
    select.value = "Codex:b";
    fire(select, "change");
    await act(async () => {
      await Promise.resolve();
    });
    expect(write).toHaveBeenCalledExactlyOnceWith({
      model: { provider: "Codex", model_id: "b" },
      reasoning_effort: "medium",
    });
    view.unmount();
  });

  it("shows a saved model the provider no longer lists as saved and unavailable, and locks its effort", () => {
    const gone: ModelPair = { model: { provider: "Codex", model_id: "old" }, reasoning_effort: "high" };
    const view = mount(row(gone, () => Promise.resolve()));
    const select = queryOf(view.container, "select[aria-label='Diagram repair model']", HTMLSelectElement);
    expect(select.selectedOptions[0]?.textContent).toBe("old (saved, unavailable)");
    expect(
      queryOf(view.container, "select[aria-label='Diagram repair reasoning']", HTMLSelectElement).disabled,
    ).toBe(true);
    view.unmount();
  });

  it("copies the discussion default into an unset row, and only then offers it", async () => {
    const write = vi.fn<(pair: ModelPair) => Promise<void>>().mockResolvedValue(undefined);
    const unset = mount(row(null, write, savedPair));
    const copy = [...unset.container.querySelectorAll("button")].find(
      (button) => button.textContent === "Copy discussion default",
    );
    expect(copy).toBeDefined();
    click(copy ?? query(unset.container, "button"));
    await act(async () => {
      await Promise.resolve();
    });
    expect(write).toHaveBeenCalledExactlyOnceWith(savedPair);
    unset.unmount();

    const set = mount(row(savedPair, write, savedPair));
    expect(set.container.textContent).not.toContain("Copy discussion default");
    set.unmount();
  });
});
