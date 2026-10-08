import type { DocumentEntry } from "../generated/bindings";

/**
 * The title bar's file strip as presentation (desktop/DESIGN.md, improvement 65): the specification's
 * documents in the order the core's inventory lists them, grouped into what the strip draws. This
 * holds no domain rule: which files exist, their order and whether a file is Markdown all come from
 * the core's {@link DocumentEntry} list. It only decides how a file is labelled and where it sits:
 *
 * - a Markdown file at the top of the specification is a tab, labelled by its stem in sentence case
 *   ("requirements.md" is "Requirements"), the full relative path being its tooltip;
 * - Markdown files in a subfolder ("adrs/") are one menu tab named after the folder ("ADRs");
 * - every other file (configuration, images, scripts) is in the trailing "More" menu, by file name.
 */

/** A file the strip can open. */
export interface StripFile {
  /** The specification-relative path the core knows the document by. */
  path: string;
  label: string;
  /** The tooltip: the full relative path. */
  detail: string;
  /** Whether the core lists the file among those with outstanding suggested changes. */
  hasChanges: boolean;
}

/** One tab of the strip, in inventory order. */
export type StripTab =
  | { kind: "file"; file: StripFile }
  | { kind: "folder"; folder: string; label: string; detail: string; files: StripFile[] };

/** The strip for one specification. */
export interface FileStripModel {
  /** Markdown files and the folders holding Markdown files, by first appearance. */
  tabs: StripTab[];
  /** Files that are not Markdown, in inventory order: the leading entries of the More menu. */
  others: StripFile[];
}

/** Folder names the strip spells as the project does, instead of in plain sentence case. */
const folderLabels: Readonly<Record<string, string>> = { adrs: "ADRs" };

function sentenceCase(text: string): string {
  const words = text.replace(/[-_]+/g, " ").trim();
  // A long all-capitals name ("README") is shouted by habit; a short one ("ADR 001") is an acronym.
  const plain = /^[A-Z ]{4,}$/.test(words) ? words.toLowerCase() : words;
  return plain.charAt(0).toUpperCase() + plain.slice(1);
}

function withoutExtension(fileName: string): string {
  const dot = fileName.lastIndexOf(".");
  return dot > 0 ? fileName.slice(0, dot) : fileName;
}

/** The label of a Markdown file named `fileName`: its stem in sentence case, without ".md". */
export function stemLabel(fileName: string): string {
  return sentenceCase(withoutExtension(fileName));
}

/** The label of the menu tab for the subfolder `folder`. */
export function folderLabel(folder: string): string {
  return folderLabels[folder.toLowerCase()] ?? sentenceCase(folder);
}

/** Labels that more than one file shares fall back to the relative path, so each stays distinct. */
function distinct(files: StripFile[]): StripFile[] {
  const counts = new Map<string, number>();
  for (const file of files) counts.set(file.label, (counts.get(file.label) ?? 0) + 1);
  return files.map((file) => ((counts.get(file.label) ?? 0) > 1 ? { ...file, label: file.path } : file));
}

/** The label of a Markdown file inside `folder`: its path below the folder, the file by its stem. */
function folderFileLabel(path: string): string {
  const inside = path.split("/").slice(1);
  const name = inside.pop() ?? path;
  return [...inside, stemLabel(name)].join(" / ");
}

/** Groups the core's document list, in its order, for the strip. */
export function fileStripModel(
  entries: readonly DocumentEntry[],
  affectedPaths: readonly string[] = [],
): FileStripModel {
  const tabs: StripTab[] = [];
  const others: StripFile[] = [];
  for (const entry of entries) {
    const path = entry.relative_path;
    const hasChanges = affectedPaths.includes(path);
    if (entry.kind !== "Markdown") {
      others.push({ path, label: path, detail: path, hasChanges });
      continue;
    }
    const slash = path.indexOf("/");
    if (slash < 0) {
      tabs.push({ kind: "file", file: { path, label: stemLabel(path), detail: path, hasChanges } });
      continue;
    }
    const folder = path.slice(0, slash);
    const file: StripFile = { path, label: folderFileLabel(path), detail: path, hasChanges };
    const existing = tabs.find((tab) => tab.kind === "folder" && tab.folder === folder);
    if (existing?.kind === "folder") {
      existing.files.push(file);
    } else {
      tabs.push({ kind: "folder", folder, label: folderLabel(folder), detail: `${folder}/`, files: [file] });
    }
  }
  const topLevel = distinct(tabs.flatMap((tab) => (tab.kind === "file" ? [tab.file] : [])));
  let next = 0;
  return {
    tabs: tabs.map((tab) =>
      tab.kind === "file"
        ? { kind: "file", file: topLevel[next++] ?? tab.file }
        : { ...tab, files: distinct(tab.files) },
    ),
    others,
  };
}

/** Every file of the strip in the order it is drawn: the tabs (a folder's files in place), then More. */
export function stripFiles(model: FileStripModel): StripFile[] {
  return [...model.tabs.flatMap((tab) => (tab.kind === "file" ? [tab.file] : tab.files)), ...model.others];
}

/** Whether `tab` is, or holds, the file at `path`. */
export function tabHolds(tab: StripTab, path: string | null): boolean {
  if (path === null) return false;
  return tab.kind === "file" ? tab.file.path === path : tab.files.some((file) => file.path === path);
}

/**
 * The file Ctrl+Tab (`next`) or Ctrl+Shift+Tab (`previous`) moves to from `shownPath`, wrapping
 * around the strip. With no file shown (or one the strip does not list) the first or last file is
 * chosen. `null` when the strip has no file to move to.
 */
export function adjacentFile(
  model: FileStripModel,
  shownPath: string | null,
  direction: "next" | "previous",
): string | null {
  const files = stripFiles(model);
  const index = files.findIndex((file) => file.path === shownPath);
  if (files.length === 0 || (index >= 0 && files.length === 1)) return null;
  if (index < 0) return (direction === "next" ? files[0] : files[files.length - 1])?.path ?? null;
  const step = direction === "next" ? 1 : files.length - 1;
  return files[(index + step) % files.length]?.path ?? null;
}

/** The measured widths the strip needs to decide what fits. */
export interface StripMeasures {
  /** The width of each tab, in order. */
  tabWidths: readonly number[];
  /** The width of the More button. */
  moreWidth: number;
  /** The space between neighbouring items. */
  gap: number;
  /** The room the strip has. */
  available: number;
  /** Whether More is shown even when every tab fits (there are files that are not tabs). */
  hasOthers: boolean;
}

/**
 * How many of the leading tabs are drawn; the rest collapse into More, so a label is never cut. All
 * tabs when they fit together with More (when it is shown). Otherwise as many as fit beside More,
 * possibly none.
 */
export function visibleTabCount({ tabWidths, moreWidth, gap, available, hasOthers }: StripMeasures): number {
  const count = tabWidths.length;
  const tabsWidth = tabWidths.reduce((sum, width) => sum + width, 0) + gap * Math.max(count - 1, 0);
  const allWithMore = tabsWidth + (hasOthers ? gap * Math.min(count, 1) + moreWidth : 0);
  if (allWithMore <= available) return count;
  let used = moreWidth;
  let visible = 0;
  for (const width of tabWidths) {
    used += gap + width;
    if (used > available) break;
    visible += 1;
  }
  return visible;
}
