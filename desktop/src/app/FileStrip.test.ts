// @vitest-environment happy-dom
import { createElement as h } from "react";
import { describe, expect, it, vi } from "vitest";

import { click, fire, mount, pressKey, query } from "../components/mountForTest";
import type { DocumentEntry, DocumentKind } from "../generated/bindings";
import { FileStrip } from "./FileStrip";

vi.mock("../ipc/appCommands", () => ({ listenAppCommands: () => Promise.resolve(() => undefined) }));

function entry(relativePath: string, kind: DocumentKind = "Markdown"): DocumentEntry {
  return { relative_path: relativePath, title: relativePath, kind, size: 1, viewer: null };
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

function tabs(container: HTMLElement): HTMLElement[] {
  return [...container.querySelectorAll<HTMLElement>('[role="tablist"] [role="tab"]')];
}

function labels(container: HTMLElement): string[] {
  return tabs(container).map((tab) => tab.textContent);
}

/** The names of the rows of the open Documents pop-up. */
function rowNames(): string[] {
  return [...document.querySelectorAll(".documents-popover .document-tree-name")].map(
    (name) => name.textContent,
  );
}

function popoverRow(name: string): HTMLElement {
  const row = [...document.querySelectorAll<HTMLElement>(".documents-popover .document-tree-row")].find(
    (candidate) => candidate.querySelector(".document-tree-name")?.textContent === name,
  );
  if (row === undefined) throw new Error(`No row ${name}`);
  return row;
}

function searchField(): HTMLInputElement {
  return query(document.body, ".documents-popover-input") as HTMLInputElement;
}

/** Sets a field's value the way typing does, so React sees the change. */
function typeInto(field: HTMLInputElement, text: string): void {
  Object.getOwnPropertyDescriptor(HTMLInputElement.prototype, "value")?.set?.call(field, text);
  fire(field, "input");
}

// Each strip has its own specification, so folders opened in one test stay closed in the next.
let specifications = 0;

function strip(documents: DocumentEntry[], shownPath: string | null, onOpen = vi.fn()) {
  specifications += 1;
  return mount(
    h(FileStrip, { specificationId: `spec-${String(specifications)}`, documents, shownPath, onOpen }),
  );
}

describe("FileStrip", () => {
  it("shows quick tabs for the conventional documents and the Documents pop-up", () => {
    const view = strip(conventional, "requirements.md");
    expect(query(view.container, '[role="tablist"]').getAttribute("aria-label")).toBe("Documents");
    expect(labels(view.container)).toEqual(["Requirements", "Design", "Tasks", "More"]);
    expect(tabs(view.container)[3]?.getAttribute("aria-label")).toBe("More documents");
    expect(tabs(view.container).map((tab) => tab.getAttribute("aria-selected"))).toEqual([
      "true",
      "false",
      "false",
      "false",
    ]);
    expect(tabs(view.container)[0]?.title).toBe("requirements.md");
    view.unmount();
  });

  it("shows only the switcher, naming the shown file, when no conventional document exists", () => {
    const view = strip(many, "docs/b.md");
    expect(labels(view.container)).toEqual(["docs/b.md"]);
    const switcher = tabs(view.container)[0] as HTMLElement;
    expect(switcher.title).toBe("docs/b.md");
    expect(switcher.getAttribute("aria-selected")).toBe("true");
    expect(switcher.getAttribute("aria-haspopup")).toBe("dialog");
    view.unmount();
  });

  it("names a shown file that has no quick tab on the switcher, which is then the selected tab", () => {
    const view = strip(conventional, "adrs/ADR-001-opening.md");
    const all = tabs(view.container);
    expect(labels(view.container)).toEqual(["Requirements", "Design", "Tasks", "adrs/ADR-001-opening.md"]);
    expect(all.map((tab) => tab.getAttribute("aria-selected"))).toEqual(["false", "false", "false", "true"]);
    expect(all.map((tab) => tab.tabIndex)).toEqual([-1, -1, -1, 0]);
    view.unmount();
  });

  it("makes the selected tab the one tab stop, the first with none shown", () => {
    const view = strip(conventional, "design.md");
    expect(tabs(view.container).map((tab) => tab.tabIndex)).toEqual([-1, 0, -1, -1]);
    view.rerender(
      h(FileStrip, {
        specificationId: "spec-tab-stop",
        documents: conventional,
        shownPath: null,
        onOpen: vi.fn(),
      }),
    );
    expect(tabs(view.container).map((tab) => tab.tabIndex)).toEqual([0, -1, -1, -1]);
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

  it("opens the Documents pop-up on the folder tree with the shown file's folder open", () => {
    const onOpen = vi.fn();
    const view = strip(conventional, "adrs/ADR-001-opening.md", onOpen);
    const switcher = tabs(view.container)[3] as HTMLElement;
    expect(switcher.getAttribute("aria-haspopup")).toBe("dialog");
    click(switcher);
    expect(query(document.body, ".documents-popover [role='tree']").getAttribute("aria-label")).toBe(
      "Documents",
    );
    // Markdown first, then folders, then other files.
    expect(rowNames()).toEqual([
      "requirements.md",
      "design.md",
      "tasks.md",
      "adrs",
      "ADR-001-opening.md",
      "gwt.yaml",
    ]);
    expect(popoverRow("adrs").getAttribute("aria-expanded")).toBe("true");
    expect(popoverRow("ADR-001-opening.md").getAttribute("aria-current")).toBe("page");
    // A folder toggles; a file opens and closes the pop-up.
    click(popoverRow("adrs"));
    expect(rowNames()).toEqual(["requirements.md", "design.md", "tasks.md", "adrs", "gwt.yaml"]);
    expect(popoverRow("adrs").getAttribute("aria-description")).toBe("1 file");
    click(popoverRow("gwt.yaml"));
    expect(onOpen).toHaveBeenCalledWith("gwt.yaml");
    expect(document.querySelector(".documents-popover")).toBeNull();
    view.unmount();
  });

  it("moves through the tree from the search field and opens and closes folders with the arrows", () => {
    const onOpen = vi.fn();
    const view = strip(conventional, "design.md", onOpen);
    click(tabs(view.container)[3] as HTMLElement);
    const field = searchField();
    const active = () => document.getElementById(field.getAttribute("aria-activedescendant") ?? "");
    expect(active()?.textContent).toContain("design.md");
    pressKey(field, "ArrowDown");
    pressKey(field, "ArrowDown");
    expect(active()?.textContent).toContain("adrs");
    pressKey(field, "ArrowRight");
    expect(rowNames()).toContain("ADR-001-opening.md");
    pressKey(field, "ArrowRight");
    expect(active()?.textContent).toContain("ADR-001-opening.md");
    pressKey(field, "ArrowLeft");
    expect(active()?.textContent).toContain("adrs");
    pressKey(field, "ArrowLeft");
    expect(rowNames()).not.toContain("ADR-001-opening.md");
    pressKey(field, "ArrowUp");
    pressKey(field, "Enter");
    expect(onOpen).toHaveBeenCalledWith("tasks.md");
    view.unmount();
  });

  it("lists the matches of what is typed, file name first, and Escape clears before it closes", () => {
    const onOpen = vi.fn();
    const view = strip(many, "api.md", onOpen);
    const switcher = tabs(view.container)[0] as HTMLElement;
    click(switcher);
    typeInto(searchField(), "docs b");
    expect(query(document.body, ".documents-popover [role='listbox']").getAttribute("aria-label")).toBe(
      "Matching documents",
    );
    expect(rowNames()[0]).toBe("b.md");
    expect(popoverRow("b.md").querySelector(".document-tree-detail")?.textContent).toBe("docs");
    pressKey(searchField(), "Escape");
    expect(searchField().value).toBe("");
    expect(rowNames()).toContain("api.md");
    pressKey(searchField(), "Escape");
    expect(document.querySelector(".documents-popover")).toBeNull();
    expect(document.activeElement).toBe(switcher);
    view.unmount();
  });

  it("says so when the search matches nothing", () => {
    const view = strip(many, "api.md");
    click(tabs(view.container)[0] as HTMLElement);
    typeInto(searchField(), "zq");
    expect(query(document.body, ".documents-popover .document-tree-empty").textContent).toBe(
      "No matching documents",
    );
    view.unmount();
  });

  it("draws no tabs for a specification without documents", () => {
    const view = strip([], null);
    expect(labels(view.container)).toEqual([]);
    view.unmount();
  });
});
