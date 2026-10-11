// @vitest-environment happy-dom
import { createElement as h } from "react";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

import { click, mount, query, type Mounted } from "../../components/mountForTest";
import type { AgentModel } from "../../generated/bindings";
import { applyVisibility } from "../settings/modelVisibility";
import { ComposerOptions } from "./ComposerOptions";
import type { ComposerSession } from "./composerSession";

const state = vi.hoisted(() => ({
  snapshot: {
    posting: false,
    activeRunId: null,
    pendingAction: null,
    model: { model: { provider: "Codex", model_id: "astra" }, reasoning_effort: "low" },
    state: null,
    refinement: { kind: "idle" },
  },
  models: { discovering: false, pickable: { models: [] as AgentModel[] }, configuration: null },
}));
vi.mock("./AgentModels", () => ({ useAgentModels: () => state.models }));
vi.mock("./ComposerSessions", () => ({ useComposerSnapshot: () => state.snapshot }));

const astra: AgentModel = {
  provider: "Codex",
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
  state.snapshot.model = { model: { provider: "Codex", model_id: "astra" }, reasoning_effort: "low" };
  state.models.pickable.models = [astra, borealis];
});
afterEach(() => {
  view?.unmount();
  view = undefined;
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
      ...applyVisibility([astra, borealis], {
        shown_models: [{ provider: "Codex", model_id: "astra" }],
        shown_reasoning_efforts: ["low"],
      }).models,
    ];
    const container = render();
    const chip = query(container, ".composer-chip");
    expect(chip.textContent).toBe("Astra · low");
    expect(container.querySelector("button, [aria-haspopup], [tabindex]")).toBeNull();
  });

  it("offers only shown models and reasoning even when the saved level has become hidden", () => {
    state.snapshot.model.reasoning_effort = "high";
    state.models.pickable.models = [
      ...applyVisibility([astra, borealis], {
        shown_models: [{ provider: "Codex", model_id: "astra" }],
        shown_reasoning_efforts: ["low", "medium"],
      }).models,
    ];
    const container = render();
    click(query(container, "button.composer-chip"));
    expect(document.body.textContent).not.toContain("Borealis");
    click(query(document.body, '[role="menuitem"][aria-haspopup="menu"]'));
    const levels = [...document.querySelectorAll('[role="menuitemradio"]')].map((entry) => entry.textContent);
    expect(levels).toEqual(["Low", "Medium"]);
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
    click(query(document.body, '[role="menuitem"][aria-haspopup="menu"]'));
    const level = query(document.body, '[role="menuitemradio"]');
    expect(level.textContent).toBe("Low");
    click(level);
    expect(setModel).toHaveBeenCalledWith({
      model: { provider: "Codex", model_id: "astra" },
      reasoning_effort: "low",
    });
  });
});
