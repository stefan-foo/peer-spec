// @vitest-environment happy-dom
import { createElement as h } from "react";
import { describe, expect, it, vi } from "vitest";

import { click, fire, mount, pressKey, query } from "../components/mountForTest";
import type { ProjectRow, SpecificationRow } from "../generated/bindings";
import { SpecificationSwitcher, specificationSubline } from "./SpecificationSwitcher";

vi.mock("../ipc/appCommands", () => ({ listenAppCommands: () => Promise.resolve(() => undefined) }));

function specification(id: string, title: string, available = true): SpecificationRow {
  return {
    id,
    project_id: "p",
    title,
    path: `/p/${title}`,
    relative_path: title,
    available,
    modified_at: null,
    last_activity_at: null,
  };
}

const shown = specification("s1", "SPEC-014-chat-first");
const project: ProjectRow = {
  id: "p",
  label: "peer-spec",
  path: "/p",
  roots: ["/p/.specs"],
  specifications: [
    shown,
    specification("s2", "SPEC-013-updater"),
    specification("s3", "SPEC-012-gone", false),
  ],
  warnings: [],
  catalog_generation: 1,
  trust: "Trusted",
  design_system: null,
};

function typeInto(field: HTMLInputElement, text: string): void {
  Object.getOwnPropertyDescriptor(HTMLInputElement.prototype, "value")?.set?.call(field, text);
  fire(field, "input");
}

/** The menu's rows as drawn: label, then its secondary value when it has one. */
function entries(): string[] {
  return [...document.querySelectorAll<HTMLElement>('[role="menuitem"], [role="menuitemradio"]')].map(
    (item) =>
      (item.querySelector(".ps-menu-label")?.textContent ?? "") +
      (item.querySelector(".ps-menu-detail")?.textContent ?? ""),
  );
}

describe("SpecificationSwitcher", () => {
  it("opens the project's page from the project name of the breadcrumb", () => {
    const onShowProject = vi.fn();
    const view = mount(
      h(SpecificationSwitcher, {
        specification: shown,
        project,
        onSelectSpecification: vi.fn(),
        onShowProject,
      }),
    );
    click(query(view.container, ".titlebar-crumb-project"));
    expect(onShowProject).toHaveBeenCalledExactlyOnceWith("p");
    view.unmount();
  });

  it("names the project and specification, lists the project's specifications and its actions, and filters", () => {
    const onSelectSpecification = vi.fn();
    const view = mount(
      h(SpecificationSwitcher, {
        specification: shown,
        project,
        recent: [{ specificationId: "r1", title: "DEMO-103-inventory", projectLabel: "catalog-service" }],
        onSelectSpecification,
        onShowProject: vi.fn(),
      }),
    );
    expect(view.container.textContent).toContain("peer-spec");
    const button = query(view.container, ".titlebar-crumb-specification");
    expect(button.textContent).toBe("SPEC-014-chat-first");
    click(button);
    expect(query(document.body, ".ps-menu-filter-field").getAttribute("aria-label")).toBe(
      "Filter specifications",
    );
    expect(query(document.body, ".ps-menu-filter-field").getAttribute("placeholder")).toBe(
      "Switch specification…",
    );
    expect([...document.querySelectorAll(".ps-menu-header")].map((header) => header.textContent)).toEqual([
      "peer-spec",
      "Recent in other projects",
    ]);
    expect(entries()).toEqual([
      "SPEC-014-chat-first",
      "SPEC-013-updater",
      "SPEC-012-gone",
      "DEMO-103-inventorycatalog-service",
      "Open project page",
      "Add specification…",
      "Refresh project",
    ]);
    typeInto(query(document.body, ".ps-menu-filter-field") as HTMLInputElement, "updater");
    expect(entries().slice(0, 1)).toEqual(["SPEC-013-updater"]);
    click(
      [...document.querySelectorAll<HTMLElement>(".ps-menu-item")].find(
        (item) => item.textContent === "SPEC-013-updater",
      ) as HTMLElement,
    );
    expect(onSelectSpecification).toHaveBeenCalledWith("s2");
    view.unmount();
  });

  it("anchors the top-layer menu below the specification and follows the titlebar on resize", () => {
    let left = 280;
    const measure = vi.spyOn(HTMLElement.prototype, "getBoundingClientRect").mockImplementation(function (
      this: HTMLElement,
    ) {
      return this.matches(".titlebar-crumb-specification")
        ? new DOMRect(left, 8, 200, 28)
        : new DOMRect(0, 0, 320, 200);
    });
    const showPopover = vi.spyOn(HTMLElement.prototype, "showPopover");
    const view = mount(
      h(SpecificationSwitcher, {
        specification: shown,
        project,
        onSelectSpecification: vi.fn(),
        onShowProject: vi.fn(),
      }),
    );
    try {
      const button = query(view.container, ".titlebar-crumb-specification");
      pressKey(button, "ArrowDown");
      const menu = query(document.body, '[role="menu"]');
      expect(menu.getAttribute("popover")).toBe("manual");
      expect(showPopover).toHaveBeenCalled();
      expect(menu.style.left).toBe("280px");
      expect(menu.style.top).toBe("40px");
      left = 440;
      window.dispatchEvent(new Event("resize"));
      expect(menu.style.left).toBe("440px");
      pressKey(menu, "Escape");
      expect(document.querySelector('[role="menu"]')).toBeNull();
      expect(document.activeElement).toBe(button);
    } finally {
      view.unmount();
      measure.mockRestore();
      showPopover.mockRestore();
    }
  });

  it("moves through filtered specifications with arrows and opens the chosen row with Return", () => {
    const onSelectSpecification = vi.fn();
    const view = mount(
      h(SpecificationSwitcher, {
        specification: shown,
        project,
        onSelectSpecification,
        onShowProject: vi.fn(),
      }),
    );
    const button = query(view.container, ".titlebar-crumb-specification");
    pressKey(button, "ArrowUp");
    const field = query(document.body, ".ps-menu-filter-field") as HTMLInputElement;
    field.focus();
    typeInto(field, "SPEC-01");
    pressKey(field, "ArrowDown");
    expect(document.activeElement?.textContent).toBe(shown.title);
    pressKey(document.activeElement as HTMLElement, "ArrowDown");
    expect(document.activeElement?.textContent).toBe("SPEC-013-updater");
    pressKey(document.activeElement as HTMLElement, "ArrowUp");
    expect(document.activeElement?.textContent).toBe(shown.title);
    pressKey(document.activeElement as HTMLElement, "ArrowDown");
    pressKey(document.activeElement as HTMLElement, "Enter");
    expect(onSelectSpecification).toHaveBeenCalledExactlyOnceWith("s2");
    expect(document.querySelector('[role="menu"]')).toBeNull();
    expect(document.activeElement).toBe(button);
    view.unmount();
  });

  it("describes a row by its last activity and its marks", () => {
    const now = new Date("2026-10-11T12:00:00Z");
    const active = { ...shown, last_activity_at: "2026-10-11T10:00:00Z" };
    expect(
      specificationSubline(
        active,
        { specification_id: "s1", mark: "ChangesToReview", needs_you: 0, changes_to_review: 2, working: 0 },
        now,
      ),
    ).toBe("2h · 2 discussions have changes to review");
    expect(specificationSubline(active, undefined, now)).toBe("2h");
    expect(specificationSubline(shown, undefined, now)).toBeUndefined();
  });

  it("offers only the shown specification, without project actions, for an opened specification", () => {
    const view = mount(
      h(SpecificationSwitcher, {
        specification: { ...shown, project_id: null },
        project: null,
        onSelectSpecification: vi.fn(),
        onShowProject: vi.fn(),
      }),
    );
    click(query(view.container, ".titlebar-crumb-specification"));
    expect(entries()).toEqual(["SPEC-014-chat-first", "Add specification…"]);
    view.unmount();
  });
});
