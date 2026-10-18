// @vitest-environment happy-dom
import { createElement as h } from "react";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

import { click, fire, mount, pressKey, query, type Mounted } from "../../components/mountForTest";
import type { AgentModel } from "../../generated/bindings";
import { ComposerOptions } from "./ComposerOptions";
import type { ComposerSession } from "./composerSession";

const state = vi.hoisted(() => ({
  snapshot: {
    posting: false,
    activeRunId: null,
    pendingAction: null,
    model: { model: { provider: "codex", model_id: "astra" }, reasoning_effort: "low" },
    state: null,
    refinement: { kind: "idle" },
  },
  models: { discovering: false, pickable: { models: [] as AgentModel[] }, configuration: null },
}));
vi.mock("./AgentModels", () => ({ useAgentModels: () => state.models }));
vi.mock("./ComposerSessions", () => ({ useComposerSnapshot: () => state.snapshot }));

const astra: AgentModel = {
  provider: "codex",
  id: "astra",
  display_name: "Astra",
  description: "",
  reasoning_efforts: ["low", "medium", "high"],
  default_reasoning_effort: "medium",
};
const borealis: AgentModel = { ...astra, id: "borealis", display_name: "Borealis" };
const setModel = vi.fn();
const session = { setModel, refine: vi.fn() } as unknown as ComposerSession;
let view: Mounted | undefined;
beforeEach(() => {
  state.snapshot.model = { model: { provider: "codex", model_id: "astra" }, reasoning_effort: "low" };
  state.models.pickable.models = [astra, borealis];
});
afterEach(() => {
  view?.unmount();
  view = undefined;
  setModel.mockReset();
  vi.clearAllMocks();
});

function render(agentControls = true) {
  view = mount(h(ComposerOptions, { session, agentControls, hasText: false, busy: false }));
  return view.container;
}

describe("composer model control", () => {
  it("renders one visible model at one level as plain text with no menu or tab stop (SCN-303)", () => {
    state.snapshot.model.reasoning_effort = "low";
    state.models.pickable.models = [
      { ...astra, reasoning_efforts: ["low"], default_reasoning_effort: "low" },
    ];
    const container = render();
    const chip = query(container, ".composer-chip");
    expect(chip.textContent).toBe("Astra · Low");
    expect(container.querySelector("button, [aria-haspopup], [tabindex]")).toBeNull();
  });

  it("reads the provider's display name and the capitalised level, the level apart from the shrinking name", () => {
    state.snapshot.model.reasoning_effort = "medium";
    const container = render();
    const chip = query(container, "button.composer-chip");
    expect(chip.textContent).toBe("Astra · Medium");
    expect(query(chip, ".composer-chip-name").textContent).toBe("Astra");
    expect(query(chip, ".composer-chip-level").textContent).toBe("· Medium");
  });

  it("offers only shown models and reasoning even when the saved level has become hidden", () => {
    state.snapshot.model.reasoning_effort = "high";
    state.models.pickable.models = [{ ...astra, reasoning_efforts: ["low", "medium"] }];
    const container = render();
    click(query(container, "button.composer-chip"));
    expect(document.body.textContent).not.toContain("Borealis");
    // Reasoning is an inline segmented control under its header, not a submenu.
    expect(document.querySelector('[role="menuitem"][aria-haspopup="menu"]')).toBeNull();
    const levels = [...document.querySelectorAll('.ps-menu-control [role="radio"]')].map(
      (entry) => entry.textContent,
    );
    expect(levels).toEqual(["Low", "Medium"]);
  });

  it("keeps model selection open for reasoning, then closes and restores focus after choosing a level", () => {
    setModel.mockImplementation((choice: typeof state.snapshot.model) => {
      state.snapshot.model = choice;
    });
    const container = render();
    const chip = query(container, "button.composer-chip");
    pressKey(chip, "ArrowDown");
    const model = [...document.querySelectorAll<HTMLElement>('[role="menuitemradio"]')].find(
      (item) => item.textContent === "Borealis",
    );
    expect(model).toBeDefined();
    if (model === undefined) throw new Error("Borealis model is missing");
    click(model);
    expect(document.querySelector('[role="menu"]')).not.toBeNull();
    view?.rerender(h(ComposerOptions, { session, agentControls: true, hasText: false, busy: false }));
    expect(query(container, "button.composer-chip").textContent).toBe("Borealis · Low");
    const high = [...document.querySelectorAll<HTMLElement>('.ps-menu-control [role="radio"]')].find(
      (item) => item.textContent === "High",
    );
    if (high === undefined) throw new Error("High reasoning level is missing");
    click(high);
    expect(setModel).toHaveBeenLastCalledWith({
      model: { provider: "codex", model_id: "borealis" },
      reasoning_effort: "high",
    });
    expect(document.querySelector('[role="menu"]')).toBeNull();
    expect(document.activeElement).toBe(chip);
  });

  it("returns keyboard focus after choosing reasoning with an arrow key", () => {
    const container = render();
    const chip = query(container, "button.composer-chip");
    click(chip);
    const low = query(document.body, '.ps-menu-control [role="radio"][aria-checked="true"]');
    low.focus();
    pressKey(low, "ArrowRight");
    expect(setModel).toHaveBeenCalledWith({
      model: { provider: "codex", model_id: "astra" },
      reasoning_effort: "medium",
    });
    expect(document.querySelector('[role="menu"]')).toBeNull();
    expect(document.activeElement).toBe(chip);
  });

  it("dismisses the open model menu on an outside press or Escape", () => {
    const container = render();
    const chip = query(container, "button.composer-chip");
    click(chip);
    fire(document.body, "pointerdown");
    expect(document.querySelector('[role="menu"]')).toBeNull();
    click(chip);
    pressKey(query(document.body, '[role="menu"]'), "Escape");
    expect(document.querySelector('[role="menu"]')).toBeNull();
    expect(document.activeElement).toBe(chip);
  });

  it("shows no stray options button in Comment mode", () => {
    expect(render(false).querySelector(".composer-options, button")).toBeNull();
  });

  it("does not add a hidden saved model back to the model menu", () => {
    state.snapshot.model.model.model_id = "borealis";
    state.models.pickable.models = [astra];
    const container = render();
    click(query(container, "button.composer-chip"));
    const menu = query(document.body, '[role="menu"]');
    expect(menu.textContent).not.toContain("Borealis");
    expect(menu.textContent).toContain("Astra");
  });

  it("can select the sole shown level when the saved level is hidden", () => {
    state.snapshot.model.reasoning_effort = "high";
    state.models.pickable.models = [
      { ...astra, reasoning_efforts: ["low"], default_reasoning_effort: "low" },
    ];
    const container = render();
    click(query(container, "button.composer-chip"));
    const level = query(document.body, '.ps-menu-control [role="radio"]');
    expect(level.textContent).toBe("Low");
    click(level);
    expect(setModel).toHaveBeenCalledWith({
      model: { provider: "codex", model_id: "astra" },
      reasoning_effort: "low",
    });
  });
});
