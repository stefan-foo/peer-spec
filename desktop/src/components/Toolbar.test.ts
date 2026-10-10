// @vitest-environment happy-dom
import { createElement as h } from "react";
import { describe, expect, it } from "vitest";

import { mount, query } from "./mountForTest";
import { Separator } from "./Separator";
import { Toolbar, ToolbarGroup, ToolbarSpacer, ToolbarTitle } from "./Toolbar";

describe("Toolbar", () => {
  it("is a named toolbar with grouped controls and a hidden spacer", () => {
    const view = mount(
      h(Toolbar, {
        label: "Workbench",
        children: [
          h(ToolbarTitle, { key: "title", children: "Peer Spec" }),
          h(ToolbarSpacer, { key: "spacer" }),
          h(ToolbarGroup, { key: "group", children: h("button", null, "Resume") }),
        ],
      }),
    );
    expect(query(view.container, "[role=toolbar]").getAttribute("aria-label")).toBe("Workbench");
    expect(query(view.container, "[role=group] button").textContent).toBe("Resume");
    expect(query(view.container, ".ps-toolbar-spacer").getAttribute("aria-hidden")).toBe("true");
    view.unmount();
  });
});

describe("Separator", () => {
  it("is a horizontal rule or a vertical separator", () => {
    const view = mount(h("div", null, h(Separator), h(Separator, { orientation: "vertical" })));
    expect(view.container.querySelector("hr")).not.toBeNull();
    expect(query(view.container, "[role=separator]").getAttribute("aria-orientation")).toBe("vertical");
    view.unmount();
  });
});
