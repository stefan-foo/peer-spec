// @vitest-environment happy-dom
import { createElement as h } from "react";
import { afterEach, describe, expect, it, vi } from "vitest";

import { click, mount, pressKey, query } from "../components/mountForTest";
import type { DocumentEntry, DocumentKind } from "../generated/bindings";
import { FileStrip } from "./FileStrip";

vi.mock("../ipc/appCommands", () => ({ listenAppCommands: () => Promise.resolve(() => undefined) }));

function entry(relativePath: string, kind: DocumentKind = "Markdown"): DocumentEntry {
  return { relative_path: relativePath, title: relativePath, kind, size: 1 };
}

const specification = [
  entry("adrs/ADR-001-opening.md"),
  entry("design.md"),
  entry("requirements.md"),
  entry("tasks.md"),
  entry("gwt.yaml", "SourceText"),
];

/** Gives every tab a width and the strip the room, as a browser's layout would. */
function layout(room: number): () => void {
  const spy = vi.spyOn(Element.prototype, "getBoundingClientRect").mockImplementation(function (
    this: Element,
  ) {
    const width = this.classList.contains("file-strip")
      ? room
      : this.classList.contains("file-strip-tab")
        ? 100
        : 0;
    return { width, height: 22, top: 0, left: 0, right: width, bottom: 22, x: 0, y: 0, toJSON: () => ({}) };
  });
  return () => {
    spy.mockRestore();
  };
}

function tabs(container: HTMLElement): HTMLElement[] {
  return [...container.querySelectorAll<HTMLElement>('[role="tablist"] [role="tab"]')];
}

function labels(container: HTMLElement): string[] {
  return tabs(container).map((tab) => tab.textContent);
}

let restoreLayout: (() => void) | undefined;
afterEach(() => {
  restoreLayout?.();
  restoreLayout = undefined;
});

describe("FileStrip", () => {
  it("is a tab list of the files in the core's order with the shown one selected", () => {
    restoreLayout = layout(10_000);
    const view = mount(
      h(FileStrip, { documents: specification, shownPath: "requirements.md", onOpen: vi.fn() }),
    );
    expect(query(view.container, '[role="tablist"]').getAttribute("aria-label")).toBe("Files");
    expect(labels(view.container)).toEqual(["ADRs", "Design", "Requirements", "Tasks", "More"]);
    expect(tabs(view.container).map((tab) => tab.getAttribute("aria-selected"))).toEqual([
      "false",
      "false",
      "true",
      "false",
      "false",
    ]);
    expect(tabs(view.container)[2]?.title).toBe("requirements.md");
    view.unmount();
  });

  it("makes the selected tab the one tab stop", () => {
    restoreLayout = layout(10_000);
    const view = mount(h(FileStrip, { documents: specification, shownPath: "design.md", onOpen: vi.fn() }));
    expect(tabs(view.container).map((tab) => tab.tabIndex)).toEqual([-1, 0, -1, -1, -1]);
    view.rerender(h(FileStrip, { documents: specification, shownPath: null, onOpen: vi.fn() }));
    expect(tabs(view.container).map((tab) => tab.tabIndex)).toEqual([0, -1, -1, -1, -1]);
    view.unmount();
  });

  it("opens a file on click and moves focus with the arrow keys without opening", () => {
    restoreLayout = layout(10_000);
    const onOpen = vi.fn();
    const view = mount(h(FileStrip, { documents: specification, shownPath: "design.md", onOpen }));
    const [, design, requirements] = tabs(view.container);
    design?.focus();
    pressKey(design as HTMLElement, "ArrowRight");
    expect(document.activeElement).toBe(requirements);
    expect(onOpen).not.toHaveBeenCalled();
    pressKey(document.activeElement as HTMLElement, "End");
    expect(document.activeElement).toBe(tabs(view.container).at(-1));
    pressKey(document.activeElement as HTMLElement, "ArrowRight");
    expect(document.activeElement).toBe(tabs(view.container)[0]);
    click(requirements as HTMLElement);
    expect(onOpen).toHaveBeenCalledWith("requirements.md");
    view.unmount();
  });

  it("opens a subfolder's files from its menu tab", () => {
    restoreLayout = layout(10_000);
    const onOpen = vi.fn();
    const view = mount(h(FileStrip, { documents: specification, shownPath: "design.md", onOpen }));
    click(tabs(view.container)[0] as HTMLElement);
    const items = [...document.querySelectorAll<HTMLElement>('[role="menuitem"], [role="menuitemradio"]')];
    expect(items.map((item) => item.textContent)).toEqual(["ADR 001 opening"]);
    click(items[0] as HTMLElement);
    expect(onOpen).toHaveBeenCalledWith("adrs/ADR-001-opening.md");
    view.unmount();
  });

  it("collapses trailing tabs into More when they do not fit, never cutting a label", () => {
    // Room for two tabs (2 x 100 + gap) beside More (100).
    restoreLayout = layout(310);
    const view = mount(h(FileStrip, { documents: specification, shownPath: "tasks.md", onOpen: vi.fn() }));
    expect(labels(view.container)).toEqual(["ADRs", "Design", "More"]);
    // The shown file is in More, which is therefore the selected tab and the tab stop.
    const more = tabs(view.container).at(-1) as HTMLElement;
    expect(more.getAttribute("aria-selected")).toBe("true");
    click(more);
    const items = [...document.querySelectorAll<HTMLElement>('[role="menuitem"], [role="menuitemradio"]')];
    expect(items.map((item) => item.textContent)).toEqual(["Requirements", "Tasks", "gwt.yaml"]);
    expect(items[1]?.getAttribute("aria-checked")).toBe("true");
    view.unmount();
  });

  it("draws nothing for a specification without files", () => {
    restoreLayout = layout(10_000);
    const view = mount(h(FileStrip, { documents: [], shownPath: null, onOpen: vi.fn() }));
    expect(view.container.querySelector('[role="tablist"]')).toBeNull();
    view.unmount();
  });
});
