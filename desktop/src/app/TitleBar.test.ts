// @vitest-environment happy-dom
import { createElement as h } from "react";
import { describe, expect, it, vi } from "vitest";

import { mount, query } from "../components/mountForTest";
import { TitleBar } from "./TitleBar";

vi.mock("../features/agent/AgentStatus", async () => {
  const { createElement } = await import("react");
  return { AgentStatus: () => createElement("span", { className: "agent-status-stub" }, "Agent") };
});
vi.mock("../features/collaboration/CollaborationControls", async () => {
  const { createElement } = await import("react");
  return {
    CollaborationControls: () => createElement("span", { className: "toolbar-group-sharing" }, "Share"),
  };
});
vi.mock("./WindowControls", async () => {
  const { createElement } = await import("react");
  return { WindowControls: () => createElement("span", { className: "window-controls-stub" }) };
});

describe("TitleBar", () => {
  it("groups sharing immediately after search and leaves the end tools before the caption controls", () => {
    const view = mount(
      h(TitleBar, {
        chrome: "custom",
        showNavigatorToggle: false,
        onToggleSidebar: vi.fn(),
        home: true,
        selected: null,
        needsYou: {
          items: [],
          hasMore: false,
          loading: false,
          failure: null,
          loadMore: vi.fn(),
        },
        panelOpen: false,
        onTogglePanel: vi.fn(),
        onSelectSpecification: vi.fn(),
        onShowProject: vi.fn(),
        onOpenAgentDiscussion: vi.fn(),
      }),
    );

    const middle = query(view.container, ".toolbar-search-sharing");
    expect([...middle.children].map((child) => child.className)).toEqual([
      "titlebar-search",
      "toolbar-group-sharing",
    ]);
    expect(query(view.container, ".toolbar-end").querySelector(".toolbar-group-sharing")).toBeNull();
    expect(query(view.container, ".toolbar").nextElementSibling?.className).toBe("window-controls-stub");
    view.unmount();
  });
});
