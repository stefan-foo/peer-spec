import type { ReactElement } from "react";

import { Icon, type IconName } from "../../components";
import type { ProposalOverviewKind } from "../../generated/bindings";

/** A path split for display: the file name and the folder it sits in (with its closing slash). */
export function splitPath(path: string): { name: string; folder: string } {
  const slash = path.lastIndexOf("/");
  return slash < 0
    ? { name: path, folder: "" }
    : { name: path.slice(slash + 1), folder: path.slice(0, slash + 1) };
}

/** A long folder keeps its first and last folder and drops the middle: "specs/…/design/". */
export function shortFolder(folder: string): string {
  const parts = folder.split("/").filter((part) => part !== "");
  if (parts.length <= 2) return folder;
  return `${parts[0] ?? ""}/…/${parts[parts.length - 1] ?? ""}/`;
}

/** The icon of a changed file: a design, an image, a document or any other file. */
export function fileIcon(path: string): IconName {
  const lower = path.toLowerCase();
  if (lower.endsWith(".html") && (lower.startsWith("designs/") || lower.includes("/designs/")))
    return "design";
  if (/\.(png|jpe?g|gif|webp|svg)$/.test(lower)) return "image";
  if (/\.(md|markdown|txt)$/.test(lower)) return "document";
  return "file";
}

const kindMarks = {
  Added: { letter: "A", word: "Added" },
  Deleted: { letter: "D", word: "Deleted" },
  Renamed: { letter: "R", word: "Renamed" },
} as const;

/** The mark of an added, deleted or renamed file; nothing for a modified one. */
export function KindMark({ kind }: { kind: ProposalOverviewKind | "Renamed" }): ReactElement | null {
  const key = typeof kind === "string" ? kind : "Renamed";
  if (key === "Modified") return null;
  const { letter, word } = kindMarks[key];
  return (
    <span className="changed-file-mark" data-kind={key} title={word} aria-label={word}>
      {letter}
    </span>
  );
}

/** The icon, the file name and its dimmed folder; `title` is the whole path. */
export function ChangedFileName({ path, from }: { path: string; from?: string }): ReactElement {
  const { name, folder } = splitPath(path);
  return (
    <span
      className="changed-file-name"
      data-path={path}
      title={from === undefined ? path : `${path} (renamed from ${from})`}
    >
      <Icon name={fileIcon(path)} size={14} />
      <span className="changed-file-base">{name}</span>
      {folder !== "" && <span className="changed-file-folder">{shortFolder(folder)}</span>}
    </span>
  );
}

/** "+a −d" in green and red with its spoken form; nothing for a change without lines. */
export function ChangeCounts({ added, removed }: { added: number; removed: number }): ReactElement | null {
  if (added === 0 && removed === 0) return null;
  return (
    <span className="change-card-count" aria-label={`${String(added)} added, ${String(removed)} removed`}>
      <span className="change-card-added" aria-hidden="true">
        +{added}
      </span>{" "}
      <span className="change-card-removed" aria-hidden="true">
        −{removed}
      </span>
    </span>
  );
}
