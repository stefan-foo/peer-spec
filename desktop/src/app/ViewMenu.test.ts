// @vitest-environment happy-dom
import { act, createElement as h } from "react";
import { describe, expect, it, vi } from "vitest";

import { click, mount, query } from "../components/mountForTest";
import type { SpecificationRow } from "../generated/bindings";
import type { SelectedEntry } from "../features/projects/ProjectSidebar";
import { ReaderControlsProvider } from "../features/reader/ReaderControls";
import { ViewMenu } from "./ViewMenu";

const open = vi.hoisted(() => vi.fn().mockResolvedValue({ RevealOnly: { path: "checked" } }));
vi.mock("../ipc/references", () => ({ openDocumentExternally: open }));

const specification: SpecificationRow = {
  id: "s1",
  project_id: null,
  title: "Spec",
  path: "C:/spec",
  relative_path: "spec",
  available: true,
  modified_at: null,
  last_activity_at: null,
  cloud_synced: null,
};
const selected: SelectedEntry = {
  kind: "specification",
  specification,
  project: null,
  document: { relative_path: "design.md", title: "design.md", kind: "Markdown", size: 10 },
};

function mountMenu() {
  return mount(
    h(ReaderControlsProvider, {
      document: { key: { specificationId: "s1", path: "design.md" }, kind: "Markdown" },
      children: h(ViewMenu, { selected }),
    }),
  );
}

function entries(): HTMLElement[] {
  return [...document.querySelectorAll<HTMLElement>(".ps-menu-item")];
}

describe("ViewMenu", () => {
  it("is a View button that lists the zoom value, the zoom steps, Open and Reveal", () => {
    const view = mountMenu();
    const button = query(view.container, 'button[aria-label="View"]');
    expect(button.title).toBe("View");
    click(button);
    expect(entries().map((entry) => entry.querySelector(".ps-menu-label")?.textContent)).toEqual([
      "Zoom",
      "Zoom out",
      "Zoom in",
      "Actual size",
      "Open in editor",
      expect.stringMatching(/^Reveal in /),
    ]);
    expect(entries()[0]?.textContent).toContain("100%");
    expect(entries()[2]?.querySelector(".ps-menu-shortcut")?.textContent).toMatch(/=$/);
    view.unmount();
  });

  it("steps the zoom without closing the menu, and Actual size returns to 100%", () => {
    const view = mountMenu();
    click(query(view.container, 'button[aria-label="View"]'));
    click(entries()[2] as HTMLElement);
    expect(entries()[0]?.textContent).toContain("120%");
    expect(entries()).toHaveLength(6);
    click(entries()[3] as HTMLElement);
    expect(entries()[0]?.textContent).toContain("100%");
    view.unmount();
  });

  it("opens the shown document in the editor through the core and closes the menu", async () => {
    open.mockClear();
    const view = mountMenu();
    click(query(view.container, 'button[aria-label="View"]'));
    click(entries()[4] as HTMLElement);
    await act(async () => {
      await Promise.resolve();
    });
    expect(open).toHaveBeenCalledWith("s1", "design.md", false);
    expect(entries()).toHaveLength(0);
    view.unmount();
  });
});
