// @vitest-environment happy-dom
import { act, createElement as h } from "react";
import { describe, expect, it, vi } from "vitest";

import { mount, queryOf } from "./mountForTest";
import { PopUpButton } from "./PopUpButton";

const options = [
  { value: "single", label: "Single worker" },
  { value: "parallel", label: "Parallel sessions" },
] as const;

describe("PopUpButton", () => {
  it("is a named select showing the current choice", () => {
    const view = mount(
      h(PopUpButton, { label: "Editing mode", options, value: "single", onChange: vi.fn() }),
    );
    const select = queryOf(view.container, "select", HTMLSelectElement);
    expect(select.getAttribute("aria-label")).toBe("Editing mode");
    expect(select.value).toBe("single");
    expect([...select.options].map((option) => option.textContent)).toEqual([
      "Single worker",
      "Parallel sessions",
    ]);
    view.unmount();
  });

  it("reports the chosen value", () => {
    const onChange = vi.fn();
    const view = mount(h(PopUpButton, { label: "Editing mode", options, value: "single", onChange }));
    const select = queryOf(view.container, "select", HTMLSelectElement);
    act(() => {
      select.value = "parallel";
      select.dispatchEvent(new Event("change", { bubbles: true }));
    });
    expect(onChange).toHaveBeenCalledWith("parallel");
    view.unmount();
  });
});
