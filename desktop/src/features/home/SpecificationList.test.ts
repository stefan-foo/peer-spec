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

  it("shows nothing for a project without specifications", () => {
    const view = mount(h(SpecificationList, { specifications: [], marks: new Map(), onOpen: vi.fn() }));
    try {
      expect(view.container.textContent).toBe("");
    } finally {
      view.unmount();
    }
  });

  it("reveals the rest in catalog order and moves keyboard focus to the first revealed specification", () => {
    const onOpen = vi.fn();
    const sorted = ["HS-229", "HS-205", "HS-250", "HS-002", "HS-215", "HS-078", "HS-109"];
    const props = { specifications: sorted.map(specification), marks: new Map(), onOpen };
    const view = mount(h(SpecificationList, props));
    try {
      const rows = () => [...view.container.querySelectorAll("tbody button")].map((button) => button.textContent);
      const disclosure = query(view.container, "button[aria-expanded]");
      expect(rows()).toEqual(sorted.slice(0, 5));
      expect(disclosure.textContent).toBe("Show 2 more");
      expect(disclosure.getAttribute("aria-controls")).toBe(query(view.container, "table").id);

      disclosure.focus();
      click(disclosure);
      expect(rows()).toEqual(sorted);
      expect(disclosure.textContent).toBe("Show less");
      expect(document.activeElement?.textContent).toBe("HS-078");
      expect(onOpen).not.toHaveBeenCalled();
      click(query(view.container, 'tbody button[title="HS-109"]'));
      expect(onOpen).toHaveBeenCalledExactlyOnceWith("HS-109");

      // A catalog sort can reorder the complete expanded list without resetting the disclosure.
      const reordered = [...sorted].reverse();
      view.rerender(h(SpecificationList, { ...props, specifications: reordered.map(specification) }));
      expect(rows()).toEqual(reordered);

      disclosure.focus();
      click(disclosure);
      expect(rows()).toEqual(reordered.slice(0, 5));
      expect(document.activeElement).toBe(disclosure);
      expect(disclosure.getAttribute("aria-expanded")).toBe("false");
    } finally {
      view.unmount();
    }
  });
});
