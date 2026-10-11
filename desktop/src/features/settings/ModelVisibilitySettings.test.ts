// @vitest-environment happy-dom
import { act, createElement as h } from "react";
import { describe, expect, it, vi } from "vitest";

import { click, mount, query, queryOf } from "../../components/mountForTest";
import type { ModelPickerState } from "../../generated/bindings";
import { toggleModelVisibility } from "../../ipc/agentSettings";
import { ModelVisibilitySettings } from "./ModelVisibilitySettings";

vi.mock("../../ipc/agentSettings", () => ({ toggleModelVisibility: vi.fn().mockResolvedValue(null) }));

const picker: ModelPickerState = {
  models: [],
  unavailable: false,
  rows: [
    {
      model: {
        provider: "Codex",
        id: "a",
        display_name: "Astra",
        description: "",
        reasoning_efforts: ["low", "high"],
        default_reasoning_effort: "low",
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
        provider: "Codex",
        id: "b",
        display_name: "Borealis",
        description: "",
        reasoning_efforts: ["medium"],
        default_reasoning_effort: "medium",
      },
      shown: false,
      can_toggle: true,
      reasoning: [{ effort: "medium", shown: true, can_toggle: false }],
    },
  ],
};

describe("Advanced model table", () => {
  it("renders each row's supported levels and core eligibility, and sends a provider-qualified toggle", async () => {
    const onSaved = vi.fn().mockResolvedValue(undefined);
    const view = mount(h(ModelVisibilitySettings, { picker, onSaved }));
    click(query(view.container, ".settings-disclosure"));
    const rows = view.container.querySelectorAll("tr");
    expect(rows).toHaveLength(2);
    const first = rows.item(0);
    const second = rows.item(1);
    expect(queryOf(first, "input", HTMLInputElement).disabled).toBe(true);
    expect(queryOf(second, "input", HTMLInputElement).disabled).toBe(false);
    const levels = query(view.container, '[aria-label="Astra reasoning levels"]');
    expect(
      [...levels.querySelectorAll("button")].map((button) => [button.textContent, button.disabled]),
    ).toEqual([
      ["Low", true],
      ["High", false],
    ]);
    click(query(levels, 'button[aria-pressed="false"]'));
    await act(async () => {
      await Promise.resolve();
    });
    expect(toggleModelVisibility).toHaveBeenCalledWith({ provider: "Codex", model_id: "a" }, "high", true);
    expect(onSaved).toHaveBeenCalledOnce();
    view.unmount();
  });
});
