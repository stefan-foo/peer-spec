import type { DocumentEntry } from "../generated/bindings";
import { directoryOf, documentTree, fileNameOf, treeFilePaths } from "./documentTree";
import { sortTopLevel, quickDocuments } from "./documentOrder";

export { quickDocuments };

/** First visit only. Keep design first for requirements-based specifications. */
export function openingDocument(entries: readonly DocumentEntry[]): string | null {
  const markdown = entries.filter((entry) => entry.kind === "Markdown");
  const paths = new Set(markdown.map((entry) => entry.relative_path));
  const preferred = paths.has("requirements.md")
    ? ["design.md", "requirements.md"]
    : ["proposal.md", "spec.md", "design.md", "plan.md"];
  return (
    preferred.find((path) => paths.has(path)) ??
    markdown[0]?.relative_path ??
    entries[0]?.relative_path ??
    null
  );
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
  sortTopLevel(topLevel);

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
