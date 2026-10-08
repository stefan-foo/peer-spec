// @vitest-environment happy-dom
import { createElement as h } from "react";
import { describe, expect, it, vi } from "vitest";

import { click, fire, mount, pressKey, query } from "../components/mountForTest";
import type { DocumentEntry, DocumentKind } from "../generated/bindings";
import { FileStrip } from "./FileStrip";

vi.mock("../ipc/appCommands", () => ({ listenAppCommands: () => Promise.resolve(() => undefined) }));

function entry(relativePath: string, kind: DocumentKind = "Markdown"): DocumentEntry {
  return { relative_path: relativePath, title: relativePath, kind, size: 1 };
}

const conventional = [
  entry("adrs/ADR-001-opening.md"),
  entry("design.md"),
  entry("requirements.md"),
  entry("tasks.md"),
  entry("gwt.yaml", "SourceText"),
];

/** A specification of another format, with enough documents for the switcher's filter. */
const many = [
  entry("api.md"),
  entry("data-model.md"),
  entry("glossary.md"),
  entry("overview.md"),
  entry("security.md"),
  entry("diagrams/flow.puml", "SourceText"),
  entry("docs/a.md"),
  entry("docs/b.md"),
  entry("docs/c.md"),
];

/** The trailing Discussions tab while Document is shown and nothing needs the person. */
const discussionsTab = { selected: false, count: null, onShow: () => undefined };

function tabs(container: HTMLElement): HTMLElement[] {
  return [...container.querySelectorAll<HTMLElement>('[role="tablist"] [role="tab"]')];
}

function labels(container: HTMLElement): string[] {
  return tabs(container).map((tab) => tab.textContent);
}

function menuItems(): HTMLElement[] {
  return [...document.querySelectorAll<HTMLElement>('[role="menuitem"], [role="menuitemradio"]')];
}

/** Sets a field's value the way typing does, so React sees the change. */
function typeInto(field: HTMLInputElement, text: string): void {
  Object.getOwnPropertyDescriptor(HTMLInputElement.prototype, "value")?.set?.call(field, text);
  fire(field, "input");
}

function strip(documents: DocumentEntry[], shownPath: string | null, onOpen = vi.fn()) {
  return mount(h(FileStrip, { discussions: discussionsTab, documents, shownPath, onOpen }));
}

describe("FileStrip", () => {
  it("shows quick tabs for the conventional documents, the switcher and Discussions", () => {
    const view = strip(conventional, "requirements.md");
    expect(query(view.container, '[role="tablist"]').getAttribute("aria-label")).toBe(
      "Documents and discussions",
    );
    expect(labels(view.container)).toEqual(["Requirements", "Design", "Tasks", "", "Discussions"]);
    expect(tabs(view.container).map((tab) => tab.getAttribute("aria-selected"))).toEqual([
      "true",
      "false",
      "false",
      "false",
      "false",
    ]);
    expect(tabs(view.container)[0]?.title).toBe("requirements.md");
    view.unmount();
  });

  it("shows only the switcher, naming the shown file, when no conventional document exists", () => {
    const view = strip(many, "docs/b.md");
    expect(labels(view.container)).toEqual(["docs/b.md", "Discussions"]);
    const switcher = tabs(view.container)[0] as HTMLElement;
    expect(switcher.title).toBe("docs/b.md");
    expect(switcher.getAttribute("aria-selected")).toBe("true");
    expect(switcher.getAttribute("aria-haspopup")).toBe("menu");
    view.unmount();
  });

  it("names a shown file that has no quick tab on the switcher, which is then the selected tab", () => {
    const view = strip(conventional, "adrs/ADR-001-opening.md");
    const all = tabs(view.container);
    expect(labels(view.container)).toEqual([
      "Requirements",
      "Design",
      "Tasks",
      "adrs/ADR-001-opening.md",
      "Discussions",
    ]);
    expect(all.map((tab) => tab.getAttribute("aria-selected"))).toEqual([
      "false",
      "false",
      "false",
      "true",
      "false",
    ]);
    expect(all.map((tab) => tab.tabIndex)).toEqual([-1, -1, -1, 0, -1]);
    view.unmount();
  });

  it("makes the selected tab the one tab stop, the first with none shown", () => {
    const view = strip(conventional, "design.md");
    expect(tabs(view.container).map((tab) => tab.tabIndex)).toEqual([-1, 0, -1, -1, -1]);
    view.rerender(
      h(FileStrip, {
        discussions: discussionsTab,
        documents: conventional,
        shownPath: null,
        onOpen: vi.fn(),
      }),
    );
    expect(tabs(view.container).map((tab) => tab.tabIndex)).toEqual([0, -1, -1, -1, -1]);
    view.unmount();
  });

  it("opens a quick tab on click and moves focus with the arrow keys without opening", () => {
    const onOpen = vi.fn();
    const view = strip(conventional, "design.md", onOpen);
    const [requirements, design, tasks] = tabs(view.container);
    design?.focus();
    pressKey(design as HTMLElement, "ArrowRight");
    expect(document.activeElement).toBe(tasks);
    expect(onOpen).not.toHaveBeenCalled();
    pressKey(document.activeElement as HTMLElement, "End");
    expect(document.activeElement).toBe(tabs(view.container).at(-1));
    pressKey(document.activeElement as HTMLElement, "ArrowRight");
    expect(document.activeElement).toBe(requirements);
    click(tasks as HTMLElement);
    expect(onOpen).toHaveBeenCalledWith("tasks.md");
    view.unmount();
  });

  it("lists every document in the switcher menu by section with the shown one checked", () => {
    const onOpen = vi.fn();
    const view = strip(conventional, "design.md", onOpen);
    click(tabs(view.container)[3] as HTMLElement);
    expect(menuItems().map((item) => item.textContent)).toEqual([
      "requirements.md",
      "design.md",
      "tasks.md",
      "adrs/",
      "ADR-001-opening.md",
      "Other files",
      "gwt.yaml",
    ]);
    // Section headings are not choices.
    expect(menuItems().filter((item) => (item as HTMLButtonElement).disabled)).toHaveLength(2);
    expect(menuItems().find((item) => item.getAttribute("aria-checked") === "true")?.textContent).toBe(
      "design.md",
    );
    // No filter for a short list.
    expect(document.querySelector(".ps-menu-filter-field")).toBeNull();
    click(menuItems()[4] as HTMLElement);
    expect(onOpen).toHaveBeenCalledWith("adrs/ADR-001-opening.md");
    view.unmount();
  });

  it("filters a long list by what is typed, from the keyboard anywhere in the menu", () => {
    const onOpen = vi.fn();
    const view = strip(many, "api.md", onOpen);
    click(tabs(view.container)[0] as HTMLElement);
    const field = query(document.body, ".ps-menu-filter-field") as HTMLInputElement;
    expect(field.getAttribute("aria-label")).toBe("Filter documents");
    // Opens on the checked entry; typing from there goes into the field.
    expect(document.activeElement?.textContent).toBe("api.md");
    pressKey(document.activeElement as HTMLElement, "d");
    expect(field.value).toBe("d");
    expect(document.activeElement).toBe(field);
    typeInto(field, "doc");
    expect(menuItems().map((item) => item.textContent)).toEqual(["docs/", "a.md", "b.md", "c.md"]);
    // Return chooses the first remaining document.
    pressKey(field, "Enter");
    expect(onOpen).toHaveBeenCalledWith("docs/a.md");
    view.unmount();
  });

  it("says so when the filter matches nothing", () => {
    const view = strip(many, "api.md");
    click(tabs(view.container)[0] as HTMLElement);
    typeInto(query(document.body, ".ps-menu-filter-field") as HTMLInputElement, "zq");
    expect(menuItems().map((item) => item.textContent)).toEqual(["No matching documents"]);
    view.unmount();
  });

  it("keeps only Discussions for a specification without documents", () => {
    const view = strip([], null);
    expect(labels(view.container)).toEqual(["Discussions"]);
    view.unmount();
  });

  it("selects only the Discussions tab while Discussions is shown, with its needs-you count", () => {
    const onShow = vi.fn();
    const view = mount(
      h(FileStrip, {
        discussions: { selected: true, count: "2", onShow },
        documents: conventional,
        shownPath: "requirements.md",
        onOpen: vi.fn(),
      }),
    );
    const all = tabs(view.container);
    expect(all.map((tab) => tab.getAttribute("aria-selected"))).toEqual([
      "false",
      "false",
      "false",
      "false",
      "true",
    ]);
    expect(all.map((tab) => tab.tabIndex)).toEqual([-1, -1, -1, -1, 0]);
    const discussions = all.at(-1) as HTMLElement;
    expect(discussions.textContent).toBe("Discussions2, 2 need you");
    click(discussions);
    expect(onShow).toHaveBeenCalledTimes(1);
    view.unmount();
  });
});
