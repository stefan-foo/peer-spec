import type { CatalogPresentation, ProjectRow, SpecificationRow } from "../../generated/bindings";

/**
 * The sidebar tree as presentation rows, in the order the core returned (`catalog_view`). This
 * adds only presentation: which rows are expanded and the compact list of the native sidebar
 * (`CatalogTreeView.swift`), which shows five specifications per project with Show more, keeps the
 * selected one visible, and shows all while searching.
 */

/** Specifications shown per project before Show more. */
export const COMPACT_SPECIFICATION_COUNT = 5;

export type TreeRow =
  | { kind: "project"; project: ProjectRow }
  | { kind: "section"; title: string }
  | { kind: "specification"; specification: SpecificationRow }
  | { kind: "show_more"; projectId: string }
  | { kind: "show_less"; projectId: string }
  | { kind: "notice"; message: string };

export interface TreeNode {
  /** Stable across refreshes; used for focus and React keys. */
  id: string;
  row: TreeRow;
  children: TreeNode[];
}

/** The selected catalog entry. */
export type CatalogSelection = { kind: "project"; id: string } | { kind: "specification"; id: string };

export interface TreeOptions {
  searching: boolean;
  /** Projects whose complete specification list is shown. */
  expandedLists: ReadonlySet<string>;
  selection: CatalogSelection | null;
}

function specificationNode(specification: SpecificationRow): TreeNode {
  return {
    id: `specification:${specification.id}`,
    row: { kind: "specification", specification },
    children: [],
  };
}

/** Builds the tree for `presentation`. */
export function catalogTree(presentation: CatalogPresentation, options: TreeOptions): TreeNode[] {
  const selectedSpecification = options.selection?.kind === "specification" ? options.selection.id : null;
  const nodes: TreeNode[] = presentation.projects.map((project) => {
    const complete = options.searching || options.expandedLists.has(project.id);
    const shown = complete
      ? project.specifications
      : project.specifications.filter(
          (specification, index) =>
            index < COMPACT_SPECIFICATION_COUNT || specification.id === selectedSpecification,
        );
    const children = shown.map(specificationNode);
    if (!options.searching && project.specifications.length > COMPACT_SPECIFICATION_COUNT) {
      children.push(
        complete
          ? { id: `show-less:${project.id}`, row: { kind: "show_less", projectId: project.id }, children: [] }
          : {
              id: `show-more:${project.id}`,
              row: { kind: "show_more", projectId: project.id },
              children: [],
            },
      );
    }
    project.warnings.forEach((message, index) => {
      children.push({
        id: `notice:${project.id}:${String(index)}`,
        row: { kind: "notice", message },
        children: [],
      });
    });
    return { id: `project:${project.id}`, row: { kind: "project", project }, children };
  });
  if (presentation.standalone_specs.length > 0) {
    nodes.push({
      id: "section:opened",
      row: { kind: "section", title: "Opened specifications" },
      children: presentation.standalone_specs.map(specificationNode),
    });
  }
  return nodes;
}

/** A row as keyboard navigation sees it: in display order with its depth and parent. */
export interface VisibleRow {
  node: TreeNode;
  level: number;
  parentId: string | null;
}

/** The rows on screen, depth first, skipping the children of rows that are not expanded. */
export function visibleRows(
  nodes: readonly TreeNode[],
  isExpanded: (node: TreeNode) => boolean,
): VisibleRow[] {
  const rows: VisibleRow[] = [];
  const visit = (node: TreeNode, level: number, parentId: string | null) => {
    rows.push({ node, level, parentId });
    if (isExpanded(node)) {
      for (const child of node.children) {
        visit(child, level + 1, node.id);
      }
    }
  };
  for (const node of nodes) {
    visit(node, 1, null);
  }
  return rows;
}
