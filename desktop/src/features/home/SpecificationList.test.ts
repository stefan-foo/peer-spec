// @vitest-environment happy-dom
import { createElement as h } from "react";
import { describe, expect, it, vi } from "vitest";

import { click, mount, query } from "../../components/mountForTest";
import type { SpecificationRow } from "../../generated/bindings";
import { SpecificationList } from "./SpecificationList";

function specification(id: string): SpecificationRow {
  return {
    id,
    project_id: "p",
    title: id,
    path: `/p/.specs/${id}`,
    relative_path: `.specs/${id}`,
    available: true,
    modified_at: null,
    last_activity_at: null,
  };
}

describe("project specification row activation", () => {
  it("opens only the clicked row from its name, padding or status cells, once per click", () => {
    const onOpen = vi.fn();
    const view = mount(
      h(SpecificationList, {
        specifications: [specification("SPEC-902"), specification("SPEC-901")],
        marks: new Map(),
        onOpen,
      }),
    );
    try {
      const rows = [...view.container.querySelectorAll<HTMLTableRowElement>("tbody tr")];
      for (const [index, id] of ["SPEC-902", "SPEC-901"].entries()) {
        const row = rows[index];
        if (row === undefined) throw new Error(`Missing specification row ${id}`);
        // Native button activation also bubbles here when invoked by the keyboard.
        for (const target of [query(row, "button"), row, ...row.cells]) {
          onOpen.mockClear();
          click(target);
          expect(onOpen.mock.calls).toEqual([[id]]);
        }
      }
      onOpen.mockClear();
      click(query(view.container, "thead th"));
      click(query(view.container, "h2"));
      click(view.container);
      expect(onOpen).not.toHaveBeenCalled();
    } finally {
      view.unmount();
    }
  });

  it("says in one line that a project has no specifications", () => {
    const view = mount(h(SpecificationList, { specifications: [], marks: new Map(), onOpen: vi.fn() }));
    try {
      expect(view.container.textContent).toContain("No specifications");
      expect(view.container.querySelector("table")).toBeNull();
    } finally {
      view.unmount();
    }
  });
});
