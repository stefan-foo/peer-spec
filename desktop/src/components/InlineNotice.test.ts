// @vitest-environment happy-dom
import { createElement as h } from "react";
import { describe, expect, it, vi } from "vitest";

import { InlineNotice } from "./InlineNotice";
import { click, mount, query } from "./mountForTest";

describe("InlineNotice", () => {
  it("announces an error immediately with a spoken severity, title and message", () => {
    const view = mount(
      h(InlineNotice, { title: "Could not open specification", children: "Path no longer exists." }),
    );
    const notice = query(view.container, "[role=alert]");
    expect(notice.textContent).toBe("Error: Could not open specificationPath no longer exists.");
    view.unmount();
  });

  it("reports warnings and information politely", () => {
    const view = mount(h(InlineNotice, { severity: "warning", children: "Resume the queue." }));
    expect(view.container.querySelector("[role=status]")?.textContent).toContain("Warning: ");
    view.rerender(h(InlineNotice, { severity: "information", children: "Kept." }));
    expect(view.container.querySelector("[role=status]")?.textContent).toContain("Information: ");
    view.unmount();
  });

  it("offers a dismiss button only when it can be dismissed", () => {
    const onDismiss = vi.fn();
    const view = mount(h(InlineNotice, { onDismiss, children: "Failed." }));
    click(query(view.container, "button[aria-label=Dismiss]"));
    expect(onDismiss).toHaveBeenCalledOnce();
    view.rerender(h(InlineNotice, { children: "Failed." }));
    expect(view.container.querySelector("button")).toBeNull();
    view.unmount();
  });
});
