// @vitest-environment happy-dom
import { createElement as h } from "react";
import { describe, expect, it, vi } from "vitest";

import { click, mount, query } from "./mountForTest";
import { Switch } from "./Switch";

describe("Switch", () => {
  it("is a named switch that reports the requested state and keeps showing the given one", () => {
    const onChange = vi.fn();
    const view = mount(h(Switch, { label: "Auto-approve", checked: false, onChange }));
    const control = query(view.container, "[role=switch]");
    expect(control.getAttribute("aria-label")).toBe("Auto-approve");
    expect(control.getAttribute("aria-checked")).toBe("false");
    click(control);
    expect(onChange).toHaveBeenCalledExactlyOnceWith(true);
    // Controlled: without a new value from the caller it still shows the stored state.
    expect(control.getAttribute("aria-checked")).toBe("false");
    view.rerender(h(Switch, { label: "Auto-approve", checked: true, onChange }));
    expect(control.getAttribute("aria-checked")).toBe("true");
    view.unmount();
  });

  it("does nothing while disabled", () => {
    const onChange = vi.fn();
    const view = mount(h(Switch, { label: "Auto-approve", checked: true, disabled: true, onChange }));
    click(query(view.container, "[role=switch]"));
    expect(onChange).not.toHaveBeenCalled();
    view.unmount();
  });
});
