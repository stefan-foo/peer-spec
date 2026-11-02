// @vitest-environment happy-dom
import { act, createElement as h } from "react";
import { describe, expect, it, vi } from "vitest";

import { click, mount, query, queryOf } from "../../components/mountForTest";
import type { ModelPickerState, ProviderStatus } from "../../generated/bindings";
import { toggleModelVisibility } from "../../ipc/agentSettings";
import { ModelVisibilitySettings } from "./ModelVisibilitySettings";

vi.mock("../../app/useSettingsChanged", () => ({ useSettingsRevision: () => 0 }));
vi.mock("../../ipc/agentSettings", () => ({
  toggleModelVisibility: vi.fn().mockResolvedValue(null),
  setProviderModelsShown: vi.fn(),
}));

const noProviders = { providers: [] as ProviderStatus[], onOpenProvider: vi.fn(), onClose: vi.fn() };

const picker: ModelPickerState = {
  models: [],
  unavailable: false,
  groups: [{ provider: "codex", shown: 1, total: 2, can_hide_all: false }],
  rows: [
    {
      model: {
        provider: "codex",
        id: "a",
        display_name: "Astra",
        description: "",
        reasoning_efforts: ["low", "high"],
        default_reasoning_effort: "low",
        resolved_id: null,
        image_input: "Supported",
      },
      shown: true,
      can_toggle: false,
      reasoning: [
        { effort: "low", shown: true, can_toggle: false },
        { effort: "high", shown: false, can_toggle: true },
      ],
    },
    {
      model: {
        provider: "codex",
        id: "b",
        display_name: "Borealis",
        description: "",
        reasoning_efforts: ["medium"],
        default_reasoning_effort: "medium",
        resolved_id: null,
        image_input: "Supported",
      },
      shown: false,
      can_toggle: true,
      reasoning: [{ effort: "medium", shown: true, can_toggle: false }],
    },
  ],
};

describe("Models table", () => {
  it("shows no reasoning toggles or Default for an OpenCode model without variants", () => {
    const original = picker.rows[0];
    if (original === undefined) throw new Error("Expected model fixture");
    const view = mount(
      h(ModelVisibilitySettings, {
        picker: {
          ...picker,
          groups: [{ provider: "opencode", shown: 1, total: 1, can_hide_all: false }],
          rows: [
            {
              ...original,
              model: {
                ...original.model,
                provider: "opencode",
                reasoning_efforts: ["default"],
                default_reasoning_effort: "default",
                resolved_id: null,
              },
              reasoning: [{ effort: "default", shown: true, can_toggle: false }],
            },
          ],
        },
        onSaved: vi.fn().mockResolvedValue(undefined),
        ...noProviders,
      }),
    );
    const levels = query(view.container, '[aria-label="Astra reasoning levels"]');
    expect(levels.textContent).toBe("—");
    expect(levels.querySelector("button")).toBeNull();
    view.unmount();
  });

  it("renders each model's levels as chips with the core's eligibility, and sends a provider-qualified toggle", async () => {
    const onSaved = vi.fn().mockResolvedValue(undefined);
    const view = mount(h(ModelVisibilitySettings, { picker, onSaved, ...noProviders }));
    const rows = view.container.querySelectorAll('[role="table"] [role="row"].settings-table-row');
    expect(rows).toHaveLength(2);
    // The last shown model cannot be hidden: drawn disabled but focusable, with its reason as the tooltip.
    const shown = queryOf(rows.item(0), 'button[aria-label="Show Astra"]', HTMLButtonElement);
    expect(shown.getAttribute("aria-pressed")).toBe("true");
    expect(shown.getAttribute("aria-disabled")).toBe("true");
    expect(shown.disabled).toBe(false);
    const hidden = queryOf(rows.item(1), 'button[aria-label="Show Borealis"]', HTMLButtonElement);
    expect(hidden.getAttribute("aria-pressed")).toBe("false");
    expect(hidden.getAttribute("aria-disabled")).toBeNull();
    const levels = query(view.container, '[aria-label="Astra reasoning levels"]');
    expect(
      [...levels.querySelectorAll("button")].map((button) => [
        button.textContent,
        button.getAttribute("aria-pressed"),
        button.getAttribute("aria-disabled"),
      ]),
    ).toEqual([
      ["Low", "true", "true"],
      ["High", "false", null],
    ]);
    // The provider reports no context size, so the table has no such column.
    expect(view.container.textContent).not.toContain("Context size");
    click(query(levels, 'button[aria-pressed="false"]'));
    await act(async () => {
      await Promise.resolve();
    });
    expect(toggleModelVisibility).toHaveBeenCalledWith({ provider: "codex", model_id: "a" }, "high", true);
    expect(onSaved).toHaveBeenCalledOnce();
    view.unmount();
  });

  it("ignores a toggle the core refuses", async () => {
    vi.mocked(toggleModelVisibility).mockClear();
    const view = mount(
      h(ModelVisibilitySettings, { picker, onSaved: vi.fn().mockResolvedValue(undefined), ...noProviders }),
    );
    click(query(view.container, 'button[aria-label="Show Astra"]'));
    click(query(view.container, '[aria-label="Astra reasoning levels"] button[aria-pressed="true"]'));
    await act(async () => {
      await Promise.resolve();
    });
    expect(toggleModelVisibility).not.toHaveBeenCalled();
    view.unmount();
  });

  it("keeps a pressed toggle focusable while it saves, and says why a hidden model's levels are locked", async () => {
    vi.useFakeTimers();
    const view = mount(
      h(ModelVisibilitySettings, { picker, onSaved: vi.fn().mockResolvedValue(undefined), ...noProviders }),
    );
    const high = query(view.container, '[aria-label="Astra reasoning levels"] button[aria-pressed="false"]');
    high.focus();
    click(high);
    // Saving: unavailable but not `disabled`, so the focus stays on the toggle that was pressed.
    expect(high.getAttribute("aria-disabled")).toBe("true");
    expect(document.activeElement).toBe(high);
    await act(async () => {
      await Promise.resolve();
    });
    const borealisLevel = query(view.container, '[aria-label="Borealis reasoning levels"] button');
    act(() => {
      borealisLevel.dispatchEvent(new PointerEvent("pointerenter", { pointerType: "mouse" }));
      vi.advanceTimersByTime(5_000);
    });
    expect(document.querySelector('[role="tooltip"]')?.textContent).toBe(
      "Show this model to choose its reasoning levels",
    );
    view.unmount();
    vi.useRealTimers();
  });

  it("filters the table by the search text, by name or identifier", () => {
    const view = mount(h(ModelVisibilitySettings, { picker, onSaved: vi.fn(), ...noProviders }));
    const search = queryOf(view.container, 'input[aria-label="Search models"]', HTMLInputElement);
    act(() => {
      Object.getOwnPropertyDescriptor(HTMLInputElement.prototype, "value")?.set?.call(search, "boreal");
      search.dispatchEvent(new Event("input", { bubbles: true }));
    });
    const names = [...view.container.querySelectorAll(".settings-table-row .settings-table-label")].map(
      (name) => name.textContent,
    );
    expect(names).toEqual(["Borealis"]);
    view.unmount();
  });
});
