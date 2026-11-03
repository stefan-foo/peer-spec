// @vitest-environment happy-dom
import { createElement as h } from "react";
import { describe, expect, it } from "vitest";

import { LoadingStatus } from "./LoadingStatus";
import { mount, query } from "./mountForTest";
import { Progress } from "./Progress";

describe("Progress", () => {
  it("is a determinate bar while the total is known", () => {
    const view = mount(h(Progress, { label: "Download progress", value: 30, total: 120 }));
    const bar = query(view.container, "progress");
    expect(bar.getAttribute("aria-label")).toBe("Download progress");
    expect(bar.getAttribute("max")).toBe("120");
    expect(bar.getAttribute("value")).toBe("30");
    view.unmount();
  });

  it("is the loading bar while the total is unknown", () => {
    const view = mount(h(Progress, { label: "Fetching", value: null, total: null }));
    expect(view.container.querySelector("progress")).toBeNull();
    expect(query(view.container, '[role="progressbar"]').getAttribute("aria-label")).toBe("Fetching");
    expect(query(view.container, ".ps-loading-bar").getAttribute("data-placement")).toBe("inline");
    view.unmount();
  });
});

describe("LoadingStatus", () => {
  it("draws a loading bar above its text only when asked to", () => {
    const plain = mount(h(LoadingStatus, null, "Loading document…"));
    expect(plain.container.querySelector(".ps-loading-bar")).toBeNull();
    plain.unmount();
    const pane = mount(h(LoadingStatus, { bar: true }, "Loading canvas…"));
    expect(query(pane.container, '[role="status"] .ps-loading-bar')).toBeDefined();
    pane.unmount();
  });
});
