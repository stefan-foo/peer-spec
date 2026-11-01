import type { DocumentEntry } from "../generated/bindings";
import { directoryOf, documentTree, fileNameOf, treeFilePaths } from "./documentTree";

/**
 * The title bar's document navigation as presentation (desktop/DESIGN.md, improvement 66): the
 * specification's documents, in the order the core's inventory lists them, shaped for the quick
 * tabs, Ctrl+Tab and the review's file list (the Documents pop-up's tree is `documentTree.ts`). This holds no domain rule: which files exist, their order
 * and whether a file is Markdown all come from the core's {@link DocumentEntry} list, and nothing
 * here assumes a specification has any particular file.
 *
 * The one convention is a presentation default: when a specification has top-level `README.md`,
 * `requirements.md`, `design.md` or `tasks.md`, they come first, in that order, and the bar offers
 * them as quick tabs. Specifications written to other formats simply have none of them.
 */

/** The conventional documents, in the order they are shown first, with the label of their quick tab. */
const conventionalDocuments: readonly { path: string; label: string }[] = [
  { path: "README.md", label: "README" },
  { path: "requirements.md", label: "Requirements" },
  { path: "design.md", label: "Design" },
  { path: "tasks.md", label: "Tasks" },
];

/**
 * The document a specification opens at when none of its documents was read before, by the same
 * convention: its design, else its requirements, else its first Markdown document, else its first
 * entry (a specification folder can hold configuration files that sort before its documents);
 * `null` without entries.
 */
export function openingDocument(entries: readonly DocumentEntry[]): string | null {
  const markdown = entries.filter((entry) => entry.kind === "Markdown");
  const opening =
    markdown.find((entry) => entry.relative_path === "design.md") ??
    markdown.find((entry) => entry.relative_path === "requirements.md") ??
    markdown[0] ??
    entries[0];
  return opening?.relative_path ?? null;
}

/** A quick tab: a conventional document that this specification has. */
export interface QuickDocument {
  /** The specification-relative path the core knows the document by. */
  path: string;
  label: string;
}

/** One document of a folder section. */
export interface SectionDocument {
  path: string;
  /** The real file name; the relative path for a file in the "Other files" section. */
  label: string;
}

/** A labelled group of documents: the top level, a folder, the designs or the other files. */
export interface FolderSection {
  /** Stable identity of the section, also used to build entry ids. */
  id: string;
  /** The folder ("adrs") or "Other files"; absent for the top level, which comes first. */
  heading: string | null;
  documents: SectionDocument[];
}

/** The quick tabs of a specification: the conventional documents that exist, in their fixed order. */
export function quickDocuments(entries: readonly DocumentEntry[]): QuickDocument[] {
  return conventionalDocuments.filter(({ path }) =>
    entries.some((entry) => entry.relative_path === path && entry.kind === "Markdown"),
  );
}

function conventionalRank(path: string): number {
  const rank = conventionalDocuments.findIndex((document) => document.path === path);
  return rank < 0 ? conventionalDocuments.length : rank;
}

/**
 * Every document of the specification in flat labelled groups (the review's file list): top-level Markdown first
 * (conventional documents, then the rest in inventory order), then one section per folder holding
 * Markdown, in order of first appearance, then the designs, then every other file. Empty sections
 * are dropped.
 */
export function folderSections(entries: readonly DocumentEntry[]): FolderSection[] {
  const matching = entries;

  const topLevel: SectionDocument[] = matching
    .filter((entry) => entry.kind === "Markdown" && directoryOf(entry.relative_path) === "")
    .map((entry) => ({ path: entry.relative_path, label: entry.relative_path }));
  // A stable sort: documents of equal rank keep the inventory order.
  topLevel.sort((a, b) => conventionalRank(a.path) - conventionalRank(b.path));

  const folders = new Map<string, SectionDocument[]>();
  for (const entry of matching) {
    const directory = directoryOf(entry.relative_path);
    if (entry.kind !== "Markdown" || directory === "") continue;
    const documents = folders.get(directory) ?? [];
    documents.push({ path: entry.relative_path, label: fileNameOf(entry.relative_path) });
    folders.set(directory, documents);
  }

  // Designs and canvases have their own group, which exists only for a specification that holds
  // one (REQ-187.3, D67).
  const designs = matching
    .filter((entry) => entry.kind === "Design" || entry.kind === "Canvas")
    .map((entry) => ({ path: entry.relative_path, label: entry.relative_path }));

  const others = matching
    .filter((entry) => entry.kind !== "Markdown" && entry.kind !== "Design" && entry.kind !== "Canvas")
    .map((entry) => ({ path: entry.relative_path, label: entry.relative_path }));

  return [
    { id: "top", heading: null, documents: topLevel },
    ...[...folders].map(([directory, documents]) => ({
      id: `folder:${directory}`,
      heading: `${directory}/`,
      documents,
    })),
    { id: "designs", heading: "Designs", documents: designs },
    { id: "other", heading: "Other files", documents: others },
  ].filter((section) => section.documents.length > 0);
}

/** The paths of every document, in the order the Documents pop-up's tree lists them with every folder open. */
export function switcherPaths(entries: readonly DocumentEntry[]): string[] {
  return treeFilePaths(documentTree(entries));
}

/**
 * The document Ctrl+Tab (`next`) or Ctrl+Shift+Tab (`previous`) moves to from `shownPath`, in the
 * Documents pop-up's order, wrapping around. With no document shown (or one the inventory does not list)
 * the first or last is chosen. `null` when there is nothing to move to.
 */
export function adjacentDocument(
  entries: readonly DocumentEntry[],
  shownPath: string | null,
  direction: "next" | "previous",
): string | null {
  const paths = switcherPaths(entries);
  const index = paths.findIndex((path) => path === shownPath);
  if (paths.length === 0 || (index >= 0 && paths.length === 1)) return null;
  if (index < 0) return (direction === "next" ? paths[0] : paths[paths.length - 1]) ?? null;
  const step = direction === "next" ? 1 : paths.length - 1;
  return paths[(index + step) % paths.length] ?? null;
}
