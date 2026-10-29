// @vitest-environment happy-dom
import { createElement as h } from "react";
import { afterEach, describe, expect, it, vi } from "vitest";

import { click, mount, query, type Mounted } from "../../components/mountForTest";
import { ComposerApprovals } from "./ComposerApprovals";

const state = vi.hoisted(() => ({
  approvals: {
    offered: ["ask", "auto_review", "full_access"],
    mode: "ask",
    status: { kind: "idle" },
    busy: false,
    readFailure: null,
    choose: vi.fn(),
    retry: vi.fn(),
  },
}));
vi.mock("../settings/useProviderApprovals", async (original) => ({
  ...(await original<typeof import("../settings/useProviderApprovals")>()),
  useProviderApprovals: () => state.approvals,
}));

let view: Mounted | undefined;
afterEach(() => {
  view?.unmount();
  view = undefined;
  Object.assign(state.approvals, {
    offered: ["ask", "auto_review", "full_access"],
    mode: "ask",
    status: { kind: "idle" },
  });
  vi.clearAllMocks();
});

function render() {
  view = mount(h(ComposerApprovals, { provider: "opencode" }));
  return view.container;
}

const entries = () => [...document.querySelectorAll<HTMLElement>('[role="menuitemradio"]')];

describe("composer approvals chip", () => {
  it("names the mode as a chip, saves a choice and disables a mode the provider lacks", () => {
    state.approvals.offered = ["ask", "full_access"];
    const container = render();
    const chip = query(container, "[data-approvals] button");
    expect(query(container, "[data-approvals]").getAttribute("data-approvals")).toBe("ask");
    expect(chip.getAttribute("aria-label")).toBe("Approvals: Ask");
    // An icon only: the accessible name and the tooltip name the mode.
    expect(chip.textContent).toBe("");
    expect(chip.getAttribute("title")).toContain("Approvals: Ask");
    click(chip);
    expect(entries().map((entry) => entry.textContent)).toEqual(["Ask", "Auto review", "Full access"]);
    const icons = entries().map((entry) => entry.querySelector(".ps-menu-icon"));
    expect(icons.every((icon) => icon?.getAttribute("aria-hidden") === "true")).toBe(true);
    // Each mode has its own icon; the selected menu entry matches the chip.
    const glyphs = icons.map((icon) => icon?.querySelector("path")?.getAttribute("d"));
    expect(new Set(glyphs).size).toBe(3);
    expect(chip.querySelector("path")?.getAttribute("d")).toBe(glyphs[0]);
    const item = (label: string) => entries().find((entry) => entry.textContent === label);
    expect(item("Ask")?.getAttribute("aria-checked")).toBe("true");
    expect(
      item("Auto review")?.hasAttribute("disabled") || item("Auto review")?.getAttribute("aria-disabled"),
    ).toBeTruthy();
    expect(item("Auto review")?.title).toBe("OpenCode has no automatic reviewer");
    click(item("Full access") as HTMLElement);
    expect(state.approvals.choose).toHaveBeenCalledExactlyOnceWith("full_access");
    expect(document.querySelector('[role="menu"]')).toBeNull();
  });

  it("keeps an invisible chip's room while the mode is read, and shows the failure in the menu", () => {
    Object.assign(state.approvals, { mode: null });
    const reading = render();
    expect(reading.querySelector("[data-approvals]")).toBeNull();
    expect(query(reading, ".composer-approvals-pending").getAttribute("aria-hidden")).toBe("true");
    view?.unmount();
    Object.assign(state.approvals, { status: { kind: "failed", message: "The mode could not be read." } });
    const container = render();
    expect(query(container, "[data-approvals]").getAttribute("data-approvals")).toBe("failed");
    const chip = query(container, "[data-approvals] button");
    expect(chip.getAttribute("aria-label")).toBe("Approvals: unavailable");
    click(chip);
    expect(document.body.textContent).toContain("The mode could not be read.");
  });

  it("shows nothing without a provider", () => {
    view = mount(h(ComposerApprovals, { provider: null }));
    expect(view.container.childElementCount).toBe(0);
  });
});
