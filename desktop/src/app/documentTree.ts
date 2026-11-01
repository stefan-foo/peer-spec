import type { DocumentEntry } from "../generated/bindings";
import { matchScore, queryWords } from "../features/palette/paletteModel";

/**
 * A specification's documents as a folder tree, for the Documents pop-up and the navigator's Files
 * view: the folders, the rows a tree shows for the folders that are open, search results, the same
 * file in sibling folders and the recent documents. Presentation only: which files exist, their
 * kinds and their order come from the core's {@link DocumentEntry} list.
 *
 * Every level lists its Markdown documents first (at the top level `README.md`, `requirements.md`,
 * `design.md` and `tasks.md` lead), then its folders in order of first appearance, then every other
 * file (designs, canvases, images, source text) in inventory order.
 */

/** The conventional top-level documents, in the order they lead the tree. */
const conventionalOrder: readonly string[] = ["README.md", "requirements.md", "design.md", "tasks.md"];

/** A folder of the tree. */
export interface DocumentFolder {
  kind: "folder";
  /** The specification-relative path of the folder, without a trailing slash; its identity. */
  path: string;
  name: string;
  children: DocumentTreeNode[];
  /** How many files the folder holds, its subfolders' included. */
  fileCount: number;
}

/** A file of the tree. */
export interface DocumentFile {
  kind: "file";
  /** The specification-relative path the core knows the file by. */
  path: string;
  name: string;
  entry: DocumentEntry;
}

export type DocumentTreeNode = DocumentFolder | DocumentFile;

/** The directory of a specification-relative path, "" at the top level. */
export function directoryOf(path: string): string {
  const slash = path.lastIndexOf("/");
  return slash < 0 ? "" : path.slice(0, slash);
}

export function fileNameOf(path: string): string {
  return path.slice(path.lastIndexOf("/") + 1);
}

/** The folders that hold `path`, outermost first ("a", "a/b" for "a/b/c.md"). */
export function enclosingFolders(path: string): string[] {
  const parts = path.split("/").slice(0, -1);
  return parts.map((_, index) => parts.slice(0, index + 1).join("/"));
}

interface FolderBuilder {
  path: string;
  name: string;
  files: DocumentFile[];
  folders: Map<string, FolderBuilder>;
}

function folderBuilder(path: string): FolderBuilder {
  return { path, name: fileNameOf(path), files: [], folders: new Map() };
}

function conventionalRank(path: string): number {
  const rank = conventionalOrder.indexOf(path);
  return rank < 0 ? conventionalOrder.length : rank;
}

function built(folder: FolderBuilder): DocumentTreeNode[] {
  const markdown = folder.files.filter((file) => file.entry.kind === "Markdown");
  // A stable sort: documents of equal rank keep the inventory order.
  if (folder.path === "") markdown.sort((a, b) => conventionalRank(a.path) - conventionalRank(b.path));
  const folders: DocumentFolder[] = [...folder.folders.values()].map((child) => {
    const children = built(child);
    return {
      kind: "folder",
      path: child.path,
      name: child.name,
      children,
      fileCount: children.reduce((count, node) => count + (node.kind === "file" ? 1 : node.fileCount), 0),
    };
  });
  const others = folder.files.filter((file) => file.entry.kind !== "Markdown");
  return [...markdown, ...folders, ...others];
}

/** The tree of `entries` (in the core's inventory order); see the module documentation for the order. */
export function documentTree(entries: readonly DocumentEntry[]): DocumentTreeNode[] {
  const root = folderBuilder("");
  for (const entry of entries) {
    let folder = root;
    for (const path of enclosingFolders(entry.relative_path)) {
      let child = folder.folders.get(path);
      if (child === undefined) {
        child = folderBuilder(path);
        folder.folders.set(path, child);
      }
      folder = child;
    }
    folder.files.push({
      kind: "file",
      path: entry.relative_path,
      name: fileNameOf(entry.relative_path),
      entry,
    });
  }
  return built(root);
}

/** The paths of every file of `nodes`, in the order the tree lists them with every folder open. */
export function treeFilePaths(nodes: readonly DocumentTreeNode[]): string[] {
  return fileNodes(nodes).map((file) => file.path);
}

/** The paths of every folder of `nodes`, outer folders before their subfolders. */
export function treeFolderPaths(nodes: readonly DocumentTreeNode[]): string[] {
  return nodes.flatMap((node) =>
    node.kind === "folder" ? [node.path, ...treeFolderPaths(node.children)] : [],
  );
}

/** A row a tree shows: a file, or a folder that may be open. */
export interface DocumentTreeRow {
  /** Unique among the rows of one list: the node's path in a tree, prefixed where a file is listed twice. */
  key: string;
  node: DocumentTreeNode;
  /** 1 at the top level. */
  level: number;
  /** The key of the folder row holding the row, `null` at the top level. */
  parent: string | null;
  /** Whether a folder row is open; `false` for a file. */
  open: boolean;
}

/** The rows of `nodes` a tree shows when only the folders `isOpen` accepts are open. */
export function visibleTreeRows(
  nodes: readonly DocumentTreeNode[],
  isOpen: (folder: string) => boolean,
  level = 1,
  parent: string | null = null,
): DocumentTreeRow[] {
  return nodes.flatMap((node) => {
    if (node.kind === "file") return [{ key: node.path, node, level, parent, open: false }];
    const open = isOpen(node.path);
    return [
      { key: node.path, node, level, parent, open },
      ...(open ? visibleTreeRows(node.children, isOpen, level + 1, node.path) : []),
    ];
  });
}

/** Whether a folder holds one of `paths` (outstanding changes): a closed folder shows it for its files. */
export function folderHolds(folder: string, paths: ReadonlySet<string>): boolean {
  const prefix = `${folder}/`;
  for (const path of paths) if (path.startsWith(prefix)) return true;
  return false;
}

/** How many matches a search lists. */
const matchLimit = 50;

/** `file` as a row of a flat list (recent documents, search results) under `key`. */
export function fileRow(file: DocumentFile, key = file.path): DocumentTreeRow {
  return { key, node: file, level: 1, parent: null, open: false };
}

/**
 * The files of `entries` matching `query`, best first, as rows of a flat list: every typed word
 * must match the file name or its relative path, a match in the name counting more (the command palette's
 * rule). Ties go to the shorter path, then the tree's order. A blank query matches nothing.
 */
export function searchDocuments(entries: readonly DocumentEntry[], query: string): DocumentTreeRow[] {
  const words = queryWords(query);
  if (words.length === 0) return [];
  const files = fileNodes(documentTree(entries));
  return files
    .flatMap((file, index) => {
      // The whole path as the secondary text, so a folder name or a typed path ("designs/home") matches.
      const score = matchScore(words, file.name, file.path);
      return score === undefined ? [] : [{ file, score, index }];
    })
    .sort((a, b) => b.score - a.score || a.file.path.length - b.file.path.length || a.index - b.index)
    .slice(0, matchLimit)
    .map((ranked) => fileRow(ranked.file));
}

function fileNodes(nodes: readonly DocumentTreeNode[]): DocumentFile[] {
  return nodes.flatMap((node) => (node.kind === "file" ? [node] : fileNodes(node.children)));
}

/** The same file in one of a set of sibling folders (the proposals `p1-…`, `p2-…`). */
export interface DocumentVariant {
  /** The file in that folder. */
  path: string;
  /** The folder's full name, the variant's accessible name. */
  folder: string;
  /** A short label: the folder name's first word when that tells the folders apart, else its whole name. */
  label: string;
}

const firstWord = (name: string): string => name.split(/[-_ .]/u)[0] ?? name;

/**
 * The variants of `shownPath`: the same file name at the same place in each sibling folder of the
 * folder that holds it, in the tree's order, the shown one included. `null` when no sibling folder
 * holds the file, or when the shown file is at the top level.
 */
export function documentVariants(
  entries: readonly DocumentEntry[],
  shownPath: string | null,
): DocumentVariant[] | null {
  if (shownPath === null) return null;
  const folder = directoryOf(shownPath);
  if (folder === "") return null;
  const parent = directoryOf(folder);
  const name = fileNameOf(shownPath);
  const present = new Set(entries.map((entry) => entry.relative_path));
  const siblings = treeFolderPaths(documentTree(entries)).filter(
    (candidate) => directoryOf(candidate) === parent && present.has(`${candidate}/${name}`),
  );
  if (siblings.length < 2) return null;
  const words = siblings.map((sibling) => firstWord(fileNameOf(sibling)));
  const distinct = new Set(words).size === words.length && words.every((word) => word !== "");
  return siblings.map((sibling, index) => ({
    path: `${sibling}/${name}`,
    folder: fileNameOf(sibling),
    label: distinct ? (words[index] ?? fileNameOf(sibling)) : fileNameOf(sibling),
  }));
}

/** How many recent documents the Documents pop-up offers. */
export const recentDocumentCount = 3;

/**
 * The recent documents of the pop-up as rows of a flat list (keyed apart from the tree's rows):
 * `readPaths` (this specification's documents, most recently read first) that still exist, without
 * the shown one, at most {@link recentDocumentCount}.
 */
export function recentDocuments(
  readPaths: readonly string[],
  entries: readonly DocumentEntry[],
  shownPath: string | null,
): DocumentTreeRow[] {
  const files = new Map(fileNodes(documentTree(entries)).map((file) => [file.path, file]));
  return readPaths
    .filter((path) => path !== shownPath)
    .flatMap((path) => {
      const file = files.get(path);
      return file === undefined ? [] : [fileRow(file, `recent:${path}`)];
    })
    .slice(0, recentDocumentCount);
}
