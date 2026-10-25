// @vitest-environment happy-dom
import { act, createElement as h } from "react";
import { describe, expect, it, vi } from "vitest";

import { fire, mount, queryOf } from "../../components/mountForTest";
import type { AgentModel } from "../../generated/bindings";
import type { ModelPair } from "./agentChoice";
import { ModelDefaultRow } from "./ModelDefaultRow";

const models: AgentModel[] = [
  {
    provider: "codex",
    id: "a",
    display_name: "Model a",
    description: "",
    reasoning_efforts: ["low", "high"],
    default_reasoning_effort: "low",
    resolved_id: null,
    image_input: "Supported",
  },
  {
    provider: "codex",
    id: "b",
    display_name: "Model b",
    description: "",
    reasoning_efforts: ["medium"],
    default_reasoning_effort: "medium",
    resolved_id: null,
    image_input: "Supported",
  },
];
const savedPair: ModelPair = { model: { provider: "codex", model_id: "a" }, reasoning_effort: "high" };

function row(saved: ModelPair | null, write: (pair: ModelPair | null) => Promise<void>, inherit = false) {
  return h(ModelDefaultRow, { label: "Diagram repair", saved, models, discovering: false, write, inherit });
}

describe("a model default row", () => {
  it("shows no reasoning picker or Default for an OpenCode model without variants", () => {
    const original = models[0];
    if (original === undefined) throw new Error("Expected model fixture");
    const model: AgentModel = {
      ...original,
      provider: "opencode",
      reasoning_efforts: ["default"],
      default_reasoning_effort: "default",
      resolved_id: null,
    };
    const view = mount(
      h(ModelDefaultRow, {
        label: "Discussions",
        saved: { model: { provider: "opencode", model_id: model.id }, reasoning_effort: "default" },
        models: [model],
        discovering: false,
        write: vi.fn(),
      }),
    );
    expect(view.container.textContent).toContain("—");
    expect(view.container.textContent).not.toContain("Default");
    expect(view.container.querySelector('select[aria-label="Discussions reasoning"]')).toBeNull();
    view.unmount();
  });

  it("saves the new model with its own default effort at once", async () => {
    const write = vi.fn<(pair: ModelPair | null) => Promise<void>>().mockResolvedValue(undefined);
    const view = mount(row(savedPair, write));
    const select = queryOf(view.container, "select[aria-label='Diagram repair model']", HTMLSelectElement);
    select.value = "codex:b";
    fire(select, "change");
    await act(async () => {
      await Promise.resolve();
    });
    expect(write).toHaveBeenCalledExactlyOnceWith({
      model: { provider: "codex", model_id: "b" },
      reasoning_effort: "medium",
    });
    view.unmount();
  });

  it("excludes a hidden saved model from options and locks its effort", () => {
    const gone: ModelPair = { model: { provider: "codex", model_id: "old" }, reasoning_effort: "high" };
    const view = mount(row(gone, () => Promise.resolve()));
    const select = queryOf(view.container, "select[aria-label='Diagram repair model']", HTMLSelectElement);
    expect([...select.options].some((option) => option.value === "codex:old")).toBe(false);
    expect(
      queryOf(view.container, "select[aria-label='Diagram repair reasoning']", HTMLSelectElement).disabled,
    ).toBe(true);
    view.unmount();
  });

  it("offers inheritance first, disables independent reasoning, and can switch explicit choices back", async () => {
    const write = vi.fn<(pair: ModelPair | null) => Promise<void>>().mockResolvedValue(undefined);
    const unset = mount(row(null, write, true));
    const inherited = queryOf(
      unset.container,
      "select[aria-label='Diagram repair model']",
      HTMLSelectElement,
    );
    expect(inherited.options[0]?.textContent).toBe("Same as Discussions");
    expect(inherited.value).toBe("inherit");
    expect(
      queryOf(unset.container, "select[aria-label='Diagram repair reasoning']", HTMLSelectElement).disabled,
    ).toBe(true);
    inherited.value = "codex:b";
    fire(inherited, "change");
    await act(async () => {
      await Promise.resolve();
    });
    expect(write).toHaveBeenCalledExactlyOnceWith({
      model: { provider: "codex", model_id: "b" },
      reasoning_effort: "medium",
    });
    unset.unmount();

    write.mockClear();
    const set = mount(row(savedPair, write, true));
    const select = queryOf(set.container, "select[aria-label='Diagram repair model']", HTMLSelectElement);
    select.value = "inherit";
    fire(select, "change");
    await act(async () => {
      await Promise.resolve();
    });
    expect(write).toHaveBeenCalledExactlyOnceWith(null);
    set.unmount();
  });

  it("shows the sole model and level as plain text for Discussions", () => {
    const model = models[0];
    if (model === undefined) throw new Error("Expected model fixture");
    const view = mount(
      h(ModelDefaultRow, {
        label: "Discussions",
        saved: { ...savedPair, reasoning_effort: "low" },
        models: [{ ...model, reasoning_efforts: ["low"] }],
        discovering: false,
        write: vi.fn(),
      }),
    );
    expect(view.container.textContent).toContain("Model a");
    expect(view.container.textContent).toContain("Low");
    expect(view.container.querySelector("select")).toBeNull();
    view.unmount();
  });

  it("shows a sole selected model as text while keeping its reasoning choices", () => {
    const model = models[0];
    if (model === undefined) throw new Error("Expected model fixture");
    const view = mount(
      h(ModelDefaultRow, {
        label: "Discussions",
        saved: savedPair,
        models: [model],
        discovering: false,
        write: vi.fn(),
      }),
    );
    expect(view.container.querySelector("select[aria-label='Discussions model']")).toBeNull();
    expect(view.container.textContent).toContain("Model a");
    expect(
      queryOf(view.container, "select[aria-label='Discussions reasoning']", HTMLSelectElement).options,
    ).toHaveLength(2);
    view.unmount();
  });

  it("shows a sole selected level as text while retaining model and inheritance choices", () => {
    const view = mount(
      row({ model: { provider: "codex", model_id: "b" }, reasoning_effort: "medium" }, vi.fn(), true),
    );
    expect(view.container.querySelector("select[aria-label='Diagram repair reasoning']")).toBeNull();
    expect(view.container.textContent).toContain("Medium");
    expect(
      queryOf(view.container, "select[aria-label='Diagram repair model']", HTMLSelectElement).options[0]
        ?.value,
    ).toBe("inherit");
    view.unmount();
  });

  it("keeps the setup picker for unset Discussions even with one available pair", () => {
    const model = models[1];
    if (model === undefined) throw new Error("Expected model fixture");
    const view = mount(
      h(ModelDefaultRow, {
        label: "Discussions",
        saved: null,
        models: [model],
        discovering: false,
        write: vi.fn(),
      }),
    );
    const select = queryOf(view.container, "select[aria-label='Discussions model']", HTMLSelectElement);
    expect(select.value).toBe("");
    expect(select.disabled).toBe(false);
    expect(select.options[1]?.value).toBe("codex:b");
    view.unmount();
  });
});
