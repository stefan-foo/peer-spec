// @vitest-environment happy-dom
import { createElement as h } from "react";
import { describe, expect, it, vi } from "vitest";

import { mount, pressKey, query } from "../../components/mountForTest";
import type { ProjectRow, SpecificationRow } from "../../generated/bindings";
import { CatalogTree } from "./CatalogTree";
import { catalogTree, type CatalogSelection } from "./treeModel";

const specifications: SpecificationRow[] = ["s1", "s2"].map((id) => ({
  id,
  project_id: "p",
  title: id,
  path: `/p/${id}`,
  relative_path: id,
  available: true,
  modified_at: null,
  last_activity_at: null,
}));
const project: ProjectRow = {
  id: "p",
  label: "Project",
  path: "/p",
  roots: ["/p/.specs"],
  specifications,
  warnings: [],
  catalog_generation: 1,
  trust: "Trusted",
  design_system: null,
};
const nodes = catalogTree(
  { catalog_generation: 1, projects: [project], standalone_specs: [], archived: [] },
  {
    searching: false,
    expandedLists: new Set(),
    selection: null,
  },
);

describe("catalog selection", () => {
  it("keeps the document's specification selected and keyboard reachable through document switches", () => {
    const onSelect = vi.fn();
    const render = (selection: CatalogSelection) =>
      h(CatalogTree, {
        nodes,
        selection,
        onSelect,
        isExpanded: () => true,
        onExpandedChange: vi.fn(),
        onShowAll: vi.fn(),
        projectActions: () => [],
        specificationActions: () => [],
        busyProjects: new Set<string>(),
      });
    const view = mount(render({ kind: "document", specificationId: "s1", path: "requirements.md" }));
    try {
      const selected = query(view.container, '[role="treeitem"][aria-selected="true"]');
      expect(selected.getAttribute("aria-label")).toBe("s1");
      expect(selected.tabIndex).toBe(0);
      expect(query(selected, ".tree-row").classList.contains("tree-row-selected")).toBe(true);
      view.rerender(render({ kind: "document", specificationId: "s1", path: "design.md" }));
      expect(query(view.container, '[aria-selected="true"]')).toBe(selected);
      pressKey(selected, "Enter");
      expect(onSelect).toHaveBeenCalledWith({ kind: "specification", id: "s1" });
      view.rerender(render({ kind: "document", specificationId: "s2", path: "tasks.md" }));
      expect(selected.getAttribute("aria-selected")).toBe("false");
      expect(query(view.container, '[aria-selected="true"]').getAttribute("aria-label")).toBe("s2");
    } finally {
      view.unmount();
    }
  });
});
