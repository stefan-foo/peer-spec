// @vitest-environment happy-dom
import { createElement as h } from "react";
import { describe, expect, it, vi } from "vitest";

import { Button, IconButton } from "./Button";
import { click, mount, query, queryOf } from "./mountForTest";

describe("Button", () => {
  it("renders a non-submitting button and reports clicks", () => {
    const onClick = vi.fn();
    const view = mount(h(Button, { onClick }, "Resume"));
    const button = queryOf(view.container, "button", HTMLButtonElement);
    expect(button.type).toBe("button");
    expect(button.textContent).toBe("Resume");
    click(button);
    expect(onClick).toHaveBeenCalledOnce();
    view.unmount();
  });

  it("does not report clicks while disabled", () => {
    const onClick = vi.fn();
    const view = mount(h(Button, { onClick, disabled: true }, "Resume"));
    click(query(view.container, "button"));
    expect(onClick).not.toHaveBeenCalled();
    view.unmount();
  });

  it("names an icon-only button for assistive technology, with a tooltip instead of a native title", () => {
    const view = mount(h(IconButton, { label: "Dismiss", icon: h("span", null, "x") }));
    const button = query(view.container, "button");
    expect(button.getAttribute("aria-label")).toBe("Dismiss");
    expect(button.hasAttribute("title")).toBe(false);
    view.unmount();
  });
});
