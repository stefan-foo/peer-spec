// @vitest-environment happy-dom
import { createElement as h } from "react";
import { describe, expect, it, vi } from "vitest";

import { click, fire, mount, query } from "../components/mountForTest";
import type { ProjectRow, SpecificationRow } from "../generated/bindings";
import { SpecificationSwitcher } from "./SpecificationSwitcher";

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
  it("names the project and specification, lists the project's specifications and its actions, and filters", () => {
    const onSelectSpecification = vi.fn();
    const view = mount(
      h(SpecificationSwitcher, {
        specification: shown,
        project,
        recent: [{ specificationId: "r1", title: "example specification-inventory", projectLabel: "catalog-service" }],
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
    expect(entries()).toEqual([
      "peer-spec",
      "SPEC-014-chat-first",
      "SPEC-013-updater",
      "SPEC-012-goneUnavailable",
      "Recent in other projects",
      "example specification-inventorycatalog-service",
      "Open project page",
      "Add specification…",
      "Refresh project",
    ]);
    typeInto(query(document.body, ".ps-menu-filter-field") as HTMLInputElement, "updater");
    expect(entries().slice(0, 2)).toEqual(["peer-spec", "SPEC-013-updater"]);
    click(
      [...document.querySelectorAll<HTMLElement>(".ps-menu-item")].find(
        (item) => item.textContent === "SPEC-013-updater",
      ) as HTMLElement,
    );
    expect(onSelectSpecification).toHaveBeenCalledWith("s2");
    view.unmount();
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
