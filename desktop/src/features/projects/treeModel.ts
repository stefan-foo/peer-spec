import type {
  CatalogPresentation,
  DocumentEntry,
  ProjectRow,
  SpecificationRow,
} from "../../generated/bindings";
import {
  type DocumentFile,
  type DocumentFolder,
  type DocumentTreeNode,
  documentTree,
} from "../../app/documentTree";
import { openingDocument } from "../../app/fileStripModel";

/**
 * The sidebar tree as presentation rows, in the order the core returned (`catalog_view`). This
 * adds only presentation: which rows are expanded and the compact list of the native sidebar
 * (`CatalogTreeView.swift`), which shows five specifications per project with Show more, keeps the
 * selected one visible, and shows all while searching. In the Projects view rows are only projects
 * and specifications: a selected specification adds no rows (REQ-087.3); its documents are reached
 * from the document bar. In the Files view each specification is a folder holding its files.
 */

/** Specifications shown per project before Show more. */
export const COMPACT_SPECIFICATION_COUNT = 5;

export type TreeRow =
  | { kind: "project"; project: ProjectRow }
  | { kind: "section"; title: string }
  | { kind: "specification"; specification: SpecificationRow }
  | { kind: "show_more"; projectId: string; remaining: number }
  | { kind: "show_less"; projectId: string }
  | { kind: "notice"; message: string }
  // A folder or file of a specification, in the Files view (`documentTree.ts`).
  | { kind: "document_folder"; specificationId: string; folder: DocumentFolder }
  | { kind: "document_file"; specificationId: string; file: DocumentFile };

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
 * The document that opening a specification shows: the one last shown for it when the listing
 * still has it, otherwise its {@link openingDocument}. `null` while the listing is not loaded for
 * that specification, or when it has no documents.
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
  return openingDocument(entries);
}

/** The specification the selection is in: the selected one, or the selected document's. */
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
  /**
   * In the Files view, the files of a specification as far as they are listed: `undefined` until
   * the specification is first expanded. Absent in the Projects view.
   */
  specificationFiles?: (specificationId: string) => DocumentListing["documents"] | undefined;
}

function documentNodes(specificationId: string, nodes: readonly DocumentTreeNode[]): TreeNode[] {
  return nodes.map((node) =>
    node.kind === "folder"
      ? {
          id: `folder:${specificationId}:${node.path}`,
          row: { kind: "document_folder", specificationId, folder: node },
          children: documentNodes(specificationId, node.children),
        }
      : {
          id: `file:${specificationId}:${node.path}`,
          row: { kind: "document_file", specificationId, file: node },
          children: [],
        },
  );
}

// The document tree of a listing, built once per listing: the rows are rebuilt on every selection
// change, but a listing's entries array is replaced only when it is listed again.
const documentTrees = new WeakMap<readonly DocumentEntry[], DocumentTreeNode[]>();

function documentTreeOf(entries: readonly DocumentEntry[]): DocumentTreeNode[] {
  let tree = documentTrees.get(entries);
  if (tree === undefined) {
    tree = documentTree(entries);
    documentTrees.set(entries, tree);
  }
  return tree;
}

/** The rows under a specification in the Files view: its files, or one notice while there are none. */
function fileNodes(specificationId: string, files: DocumentListing["documents"] | undefined): TreeNode[] {
  const notice = (message: string): TreeNode[] => [
    { id: `notice:${specificationId}:files`, row: { kind: "notice", message }, children: [] },
  ];
  if (files === undefined || files.kind === "loading") return notice("Loading files…");
  if (files.kind === "failed") return notice(`Files could not be listed: ${files.message}`);
  if (files.entries.length === 0) return notice("No files");
  return [
    ...documentNodes(specificationId, documentTreeOf(files.entries)),
    ...files.warnings.map((message, index) => ({
      id: `notice:${specificationId}:warning:${String(index)}`,
      row: { kind: "notice" as const, message },
      children: [],
    })),
  ];
}

function specificationNode(specification: SpecificationRow, options: TreeOptions): TreeNode {
  return {
    id: `specification:${specification.id}`,
    row: { kind: "specification", specification },
    children:
      options.specificationFiles === undefined
        ? []
        : fileNodes(specification.id, options.specificationFiles(specification.id)),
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
              row: {
                kind: "show_more",
                projectId: project.id,
                remaining: project.specifications.length - shown.length,
              },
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
