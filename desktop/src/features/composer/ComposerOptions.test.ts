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
    continuing: false,
    model: { model: { provider: "codex", model_id: "astra" }, reasoning_effort: "low" },
    // The core's answer for the shown choices; only its selection is read here.
    state: null as null | {
      selection: { model: { provider: string; model_id: string }; reasoning_effort: string };
      unsandboxed_commands?: boolean;
    },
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
  resolved_id: null,
  image_input: "Supported",
};
const borealis: AgentModel = { ...astra, id: "borealis", display_name: "Borealis" };
const setModel = vi.fn();
const session = { setModel, refine: vi.fn() } as unknown as ComposerSession;
let view: Mounted | undefined;
beforeEach(() => {
  state.snapshot.model = { model: { provider: "codex", model_id: "astra" }, reasoning_effort: "low" };
  state.snapshot.state = null;
  state.models.pickable.models = [astra, borealis];
});
afterEach(() => {
  view?.unmount();
  view = undefined;
  setModel.mockReset();
  vi.clearAllMocks();
});

function render() {
  view = mount(h(ComposerOptions, { session }));
  return view.container;
}

describe("composer model control", () => {
  it("keeps approvals and prompt actions out of the model menu", () => {
    const container = render();
    click(query(container, "button.composer-chip"));
    const menu = query(document.body, '[role="menu"]').textContent;
    expect(menu).toContain("Refresh models");
    expect(menu).not.toContain("Approvals");
    expect(menu).not.toContain("Refine prompt");
  });

  it.each([
    [
      "anthropic/claude-opus-5-5-fast",
      "Anthropic/Claude Opus 5.5 Fast",
      "Claude Opus 5.5 Fast",
      "Opus 5.5 Fast",
    ],
    ["google/gemini-2.5-flash", "Google/Gemini 2.5 Flash", "Gemini 2.5 Flash", "Gemini 2.5 Flash"],
  ])("shows the backend in the menu and selects the qualified ID %s", (id, displayName, full, short) => {
    const model: AgentModel = {
      ...astra,
      provider: "opencode",
      id,
      display_name: displayName,
    };
    state.snapshot.model = { model: { provider: "opencode", model_id: model.id }, reasoning_effort: "high" };
    state.models.pickable.models = [astra, model];
    const container = render();
    const chip = query(container, "button.composer-chip");
    expect(query(chip, ".composer-chip-name").textContent).toBe(full);
    if (short !== full) expect(query(chip, '[data-name="short"]').textContent).toBe(short);
    expect(query(chip, ".composer-chip-level").textContent).toBe("· High");
    expect(chip.getAttribute("aria-label")).toContain(model.display_name);
    click(chip);
    const option = [...document.querySelectorAll<HTMLElement>('[role="menuitemradio"]')].find(
      (option) => option.textContent === model.display_name,
    );
    if (option === undefined) throw new Error("The full model name is missing");
    click(option);
    expect(setModel).toHaveBeenCalledExactlyOnceWith({
      model: { provider: "opencode", model_id: model.id },
      reasoning_effort: "high",
    });
  });

  it.each(["claude", "opencode"])("shows no persistent sandbox badge for %s", (provider) => {
    const model = { ...astra, provider, id: "model", display_name: "Selected model" } as AgentModel;
    state.snapshot.model = { model: { provider, model_id: model.id }, reasoning_effort: "low" };
    state.snapshot.state = { selection: state.snapshot.model, unsandboxed_commands: true };
    for (const levels of [["low", "high"], ["low"]]) {
      state.models.pickable.models = [{ ...model, reasoning_efforts: levels }];
      const container = render();
      expect(query(container, ".composer-chip").textContent).toBe("Selected model · Low");
      expect(container.textContent).not.toContain("Not sandboxed");
      expect(container.querySelector(".composer-tag")).toBeNull();
      view?.unmount();
      view = undefined;
    }
  });

  it("omits reasoning controls and Default for an OpenCode model without reasoning variants", () => {
    state.snapshot.model = {
      model: { provider: "opencode", model_id: "plain" },
      reasoning_effort: "default",
    };
    state.models.pickable.models = [
      {
        ...astra,
        provider: "opencode",
        id: "plain",
        display_name: "Plain model",
        reasoning_efforts: ["default"],
        default_reasoning_effort: "default",
        resolved_id: null,
      },
      borealis,
    ];
    const container = render();
    const chip = query(container, "button.composer-chip");
    expect(chip.textContent).toBe("Plain model");
    click(chip);
    expect(document.querySelector('[aria-label="Reasoning"]')).toBeNull();
    expect(document.body.textContent).not.toContain("Default");
  });

  it("renders one visible model at one level as plain text with no menu or tab stop (SCN-303)", () => {
    state.snapshot.model.reasoning_effort = "low";
    state.models.pickable.models = [
      { ...astra, reasoning_efforts: ["low"], default_reasoning_effort: "low" },
    ];
    const container = render();
    const chip = query(container, ".composer-chip");
    expect(chip.textContent).toBe("Astra · Low");
    expect(chip.matches("button, [aria-haspopup], [tabindex]")).toBe(false);
    expect(chip.querySelector("button, [aria-haspopup], [tabindex]")).toBeNull();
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
    view?.rerender(h(ComposerOptions, { session }));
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

  it("does not add a hidden saved model back to the model menu", () => {
    state.snapshot.model.model.model_id = "borealis";
    state.models.pickable.models = [astra];
    const container = render();
    click(query(container, "button.composer-chip"));
    const menu = query(document.body, '[role="menu"]');
    expect(menu.textContent).not.toContain("Borealis");
    expect(menu.textContent).toContain("Astra");
  });

  it("shows a model's only level as the selected, quiet choice over a saved level it does not offer", () => {
    state.snapshot.model.reasoning_effort = "high";
    state.snapshot.state = {
      selection: { model: { provider: "codex", model_id: "astra" }, reasoning_effort: "low" },
    };
    state.models.pickable.models = [
      { ...astra, reasoning_efforts: ["low"], default_reasoning_effort: "low" },
      borealis,
    ];
    const container = render();
    expect(query(container, "button.composer-chip").textContent).toBe("Astra · Low");
    click(query(container, "button.composer-chip"));
    const level = query(document.body, '.ps-menu-control [role="radio"]');
    expect(level.textContent).toBe("Low");
    expect(level.getAttribute("aria-checked")).toBe("true");
    // A read-only radio group, not a control that screen readers announce as unavailable.
    expect((level as HTMLButtonElement).disabled).toBe(false);
    expect(query(document.body, '.ps-menu-control [role="radiogroup"]').getAttribute("aria-readonly")).toBe(
      "true",
    );
    click(level);
    expect(setModel).not.toHaveBeenCalled();
    expect(document.body.textContent).toContain("Reasoning");
    expect(setModel).not.toHaveBeenCalled();
  });

  it("shows the level the core reports in place of a saved level the model does not offer (SCN-405)", () => {
    state.snapshot.model.reasoning_effort = "xhigh";
    state.snapshot.state = {
      selection: { model: { provider: "codex", model_id: "astra" }, reasoning_effort: "medium" },
    };
    const container = render();
    expect(query(container, "button.composer-chip").textContent).toBe("Astra · Medium");
    // Displayed only: the core replaces the level when it resolves the turn's choice.
    expect(setModel).not.toHaveBeenCalled();
    click(query(container, "button.composer-chip"));
    expect(query(document.body, '.ps-menu-control [role="radio"][aria-checked="true"]').textContent).toBe(
      "Medium",
    );
  });

  it("reserves every distinct level set in invisible copies so the menu does not resize with the model", () => {
    const wide: AgentModel = {
      ...borealis,
      reasoning_efforts: ["low", "medium", "high", "xhigh", "max"],
      default_reasoning_effort: "high",
      resolved_id: null,
    };
    const lone: AgentModel = {
      ...astra,
      id: "lone",
      reasoning_efforts: ["low"],
      default_reasoning_effort: "low",
      resolved_id: null,
    };
    state.models.pickable.models = [astra, wide, lone, { ...astra, id: "twin" }];
    const container = render();
    click(query(container, "button.composer-chip"));
    const real = [...document.querySelectorAll('.ps-menu-control [role="radio"]')].map((n) => n.textContent);
    const reserved = [...document.querySelectorAll('.ps-menu-reserve > [aria-hidden="true"]')].map((copy) =>
      [...copy.querySelectorAll(".ps-segment")].map((n) => n.textContent),
    );
    expect(real).toEqual(["Low", "Medium", "High"]);
    expect(reserved).toEqual([
      ["Low", "Medium", "High"],
      ["Low", "Medium", "High", "Very high", "Max"],
      ["Low"],
    ]);
    expect(
      document.querySelector(
        '.ps-menu-reserve [aria-hidden="true"] [role], .ps-menu-reserve [aria-hidden="true"] button',
      ),
    ).toBeNull();
  });

  it("names provider groups only when models of two or more providers are shown (D6)", () => {
    const sonata: AgentModel = { ...astra, provider: "claude", id: "sonata", display_name: "Sonata" };
    state.models.pickable.models = [astra, borealis, sonata];
    const container = render();
    click(query(container, "button.composer-chip"));
    const groups = [...document.querySelectorAll<HTMLElement>('li[role="group"]')];
    expect(
      groups.map(
        (group) => document.getElementById(group.getAttribute("aria-labelledby") ?? "")?.textContent,
      ),
    ).toEqual(["ChatGPT", "Claude Code"]);
    expect(
      [...(groups[0]?.querySelectorAll('[role="menuitemradio"]') ?? [])].map((n) => n.textContent),
    ).toEqual(["Astra", "Borealis"]);
    expect(document.body.textContent).not.toContain("Model");
    view?.unmount();
    state.models.pickable.models = [astra, borealis];
    click(query(render(), "button.composer-chip"));
    expect(document.querySelector('li[role="group"]')).toBeNull();
    expect(query(document.body, ".ps-menu-header").textContent).toBe("Model");
  });
});
