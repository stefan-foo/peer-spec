import type {
  CatalogPresentation,
  DocumentEntry,
  ProjectRow,
  SpecificationRow,
} from "../../generated/bindings";

/**
 * The sidebar tree as presentation rows, in the order the core returned (`catalog_view`). This
 * adds only presentation: which rows are expanded and the compact list of the native sidebar
 * (`CatalogTreeView.swift`), which shows five specifications per project with Show more, keeps the
 * selected one visible, and shows all while searching. The documents of the selected specification
 * (or of the selected document's specification) are its children, in the core's inventory order.
 */

/** Specifications shown per project before Show more. */
export const COMPACT_SPECIFICATION_COUNT = 5;

export type TreeRow =
  | { kind: "project"; project: ProjectRow }
  | { kind: "section"; title: string }
  | { kind: "specification"; specification: SpecificationRow }
  | { kind: "document"; specificationId: string; document: DocumentEntry }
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
export type CatalogSelection =
  | { kind: "project"; id: string }
  | { kind: "specification"; id: string }
  // A document of a specification, by its specification-relative path.
  | { kind: "document"; specificationId: string; path: string };

/**
 * The specification whose Document view a sidebar choice shows, so a Discussions view left open
 * there gives way to what was chosen: any file, or a specification other than the selected one.
 * `null` for a project, Home, or the specification that is already selected.
 */
export function specificationShownInDocument(
  current: CatalogSelection | null,
  chosen: CatalogSelection | null,
): string | null {
  if (chosen?.kind === "document") return chosen.specificationId;
  if (chosen?.kind === "specification" && !(current?.kind === "specification" && current.id === chosen.id)) {
    return chosen.id;
  }
  return null;
}

/** The documents of one specification, as the sidebar knows them. */
export interface DocumentListing {
  specificationId: string;
  documents:
    | { kind: "loading" }
    // `warnings` name the entries the core's inventory skipped; each is a notice under the documents.
    | { kind: "loaded"; entries: DocumentEntry[]; warnings: string[] }
    | { kind: "failed"; message: string };
}

/**
 * Whether Add specification can start: some project has a specification location to create the
 * folder in (the native app's rule; a project without locations is asked for them first).
 */
export function canAddSpecification(presentation: CatalogPresentation | null): boolean {
  return presentation?.projects.some((project) => project.roots.length > 0) === true;
}

/**
 * The document that opening a specification shows, as the native app does (`loadDocuments`): the
 * one last shown for it when the listing still has it, otherwise the first entry in the core's
 * inventory order. `null` while the listing is not loaded for that specification, or when it has
 * no documents.
 */
export function documentToOpen(
  listing: DocumentListing | null,
  specificationId: string,
  remembered: string | undefined,
): string | null {
  if (listing?.specificationId !== specificationId || listing.documents.kind !== "loaded") {
    return null;
  }
  const { entries } = listing.documents;
  if (remembered !== undefined && entries.some((entry) => entry.relative_path === remembered)) {
    return remembered;
  }
  return entries[0]?.relative_path ?? null;
}

/** The specification whose documents the tree shows: the selected one, or the selected document's. */
export function activeSpecificationId(selection: CatalogSelection | null): string | null {
  if (selection === null || selection.kind === "project") {
    return null;
  }
  return selection.kind === "specification" ? selection.id : selection.specificationId;
}

export interface TreeOptions {
  searching: boolean;
  /** Projects whose complete specification list is shown. */
  expandedLists: ReadonlySet<string>;
  selection: CatalogSelection | null;
  /** The active specification's documents, when listed. */
  documents: DocumentListing | null;
}

function documentChildren(specificationId: string, listing: DocumentListing | null): TreeNode[] {
  if (listing?.specificationId !== specificationId) {
    return [];
  }
  const notice = (message: string): TreeNode[] => [
    { id: `notice:documents:${specificationId}`, row: { kind: "notice", message }, children: [] },
  ];
  switch (listing.documents.kind) {
    case "loading":
      return notice("Loading files…");
    case "failed":
      return notice(listing.documents.message);
    case "loaded": {
      const documents: TreeNode[] =
        listing.documents.entries.length === 0
          ? notice("No supported files")
          : listing.documents.entries.map((document) => ({
              id: `document:${specificationId}:${document.relative_path}`,
              row: { kind: "document", specificationId, document },
              children: [],
            }));
      const warnings = listing.documents.warnings.map((message, index): TreeNode => ({
        id: `notice:documents:${specificationId}:${String(index)}`,
        row: { kind: "notice", message },
        children: [],
      }));
      return [...documents, ...warnings];
    }
  }
}

function specificationNode(specification: SpecificationRow, options: TreeOptions): TreeNode {
  const active = activeSpecificationId(options.selection) === specification.id;
  return {
    id: `specification:${specification.id}`,
    row: { kind: "specification", specification },
    children: active ? documentChildren(specification.id, options.documents) : [],
  };
}

/** Builds the tree for `presentation`. */
export function catalogTree(presentation: CatalogPresentation, options: TreeOptions): TreeNode[] {
  const selectedSpecification = activeSpecificationId(options.selection);
  const nodes: TreeNode[] = presentation.projects.map((project) => {
    const complete = options.searching || options.expandedLists.has(project.id);
    const shown = complete
      ? project.specifications
      : project.specifications.filter(
          (specification, index) =>
            index < COMPACT_SPECIFICATION_COUNT || specification.id === selectedSpecification,
        );
    const children = shown.map((specification) => specificationNode(specification, options));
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
      children: presentation.standalone_specs.map((specification) =>
        specificationNode(specification, options),
      ),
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
