import type { CSSProperties, KeyboardEvent } from "react";

import { Icon, type IconName, pluralize } from "../components";
import type { DocumentKind } from "../generated/bindings";
import { type DocumentTreeRow, directoryOf, folderHolds } from "./documentTree";

import "./DocumentTreeRows.css";

/** The icon of a file kind in document trees and search results. */
export function documentKindIcon(kind: DocumentKind): IconName {
  switch (kind) {
    case "Markdown":
      return "document";
    case "Design":
      return "design";
    case "Canvas":
      return "canvas";
    case "Image":
      return "image";
    default:
      return "file";
  }
}

/** The element id of the row `key` in a list whose element ids start with `baseId`. */
export function rowElementId(baseId: string, key: string): string {
  return `${baseId}-${encodeURIComponent(key)}`;
}

/** What a key does in a document tree whose active row is `activeKey`. */
export type TreeKeyAction =
  | { kind: "move"; key: string }
  | { kind: "toggle"; folder: string; open: boolean }
  | { kind: "open"; path: string };

/**
 * The action of `key` in `rows` with the row `activeKey` active (the tree pattern): Up and Down move,
 * Home and End jump, Right opens a closed folder or moves into an open one, Left closes an open
 * folder or moves to the folder holding the row, Enter opens a file or toggles a folder. With
 * `homeEnd` false, Home and End are left to a text field. `null` for any other key.
 */
export function treeKeyAction(
  key: string,
  rows: readonly DocumentTreeRow[],
  activeKey: string | null,
  homeEnd = true,
): TreeKeyAction | null {
  const index = rows.findIndex((row) => row.key === activeKey);
  const current = rows[index];
  const move = (row: DocumentTreeRow | undefined): TreeKeyAction | null =>
    row === undefined ? null : { kind: "move", key: row.key };
  switch (key) {
    case "ArrowDown":
      return move(current === undefined ? rows[0] : rows[index + 1]);
    case "ArrowUp":
      return move(current === undefined ? rows.at(-1) : rows[index - 1]);
    case "Home":
      return homeEnd ? move(rows[0]) : null;
    case "End":
      return homeEnd ? move(rows.at(-1)) : null;
    case "ArrowRight":
      if (current?.node.kind !== "folder") return null;
      return current.open ? move(rows[index + 1]) : { kind: "toggle", folder: current.node.path, open: true };
    case "ArrowLeft":
      if (current === undefined) return null;
      if (current.node.kind === "folder" && current.open) {
        return { kind: "toggle", folder: current.node.path, open: false };
      }
      return current.parent === null ? null : { kind: "move", key: current.parent };
    case "Enter":
      if (current === undefined) return null;
      return current.node.kind === "folder"
        ? { kind: "toggle", folder: current.node.path, open: !current.open }
        : { kind: "open", path: current.node.path };
    default:
      return null;
  }
}

/** Runs a key of a document tree and reports whether it was one; the caller then prevents its default. */
export function runTreeKey(
  event: KeyboardEvent,
  rows: readonly DocumentTreeRow[],
  activeKey: string | null,
  handlers: {
    onActivate: (key: string) => void;
    onToggle: (folder: string, open: boolean) => void;
    onOpen: (path: string) => void;
  },
  homeEnd = true,
): boolean {
  const action = treeKeyAction(event.key, rows, activeKey, homeEnd);
  if (action === null) return false;
  if (action.kind === "move") handlers.onActivate(action.key);
  else if (action.kind === "toggle") {
    handlers.onToggle(action.folder, action.open);
    handlers.onActivate(action.folder);
  } else handlers.onOpen(action.path);
  return true;
}

interface DocumentTreeRowsProps {
  /** The prefix of the rows' element ids, for `aria-activedescendant`. */
  baseId: string;
  rows: readonly DocumentTreeRow[];
  activeKey: string | null;
  shownPath: string | null;
  /** Paths with outstanding suggested changes; a closed folder shows the mark for its files. */
  changed: ReadonlySet<string>;
  /**
   * A flat list of files (recent documents, search results): each row shows its file name and,
   * dimmed after it, its folder, and no disclosure. "option" rows are a listbox's, selected while
   * active; tree items are selected while shown.
   */
  flat?: "treeitem" | "option";
  onActivate: (key: string) => void;
  onToggle: (folder: string, open: boolean) => void;
  onOpen: (path: string) => void;
}

/**
 * The rows of a document tree (or a flat list of its files) whose focus owner, a search field or
 * the tree itself, names the active row with `aria-activedescendant`. A pointer press keeps the
 * focus where it is; a click opens a file or toggles a folder.
 */
export function DocumentTreeRows({
  baseId,
  rows,
  activeKey,
  shownPath,
  changed,
  flat,
  onActivate,
  onToggle,
  onOpen,
}: DocumentTreeRowsProps) {
  return rows.map((row) => {
    const { node } = row;
    const folder = node.kind === "folder";
    const marked = folder ? !row.open && folderHolds(node.path, changed) : changed.has(node.path);
    const shown = !folder && node.path === shownPath;
    const active = row.key === activeKey;
    const place = flat === undefined ? "" : directoryOf(node.path);
    return (
      <div
        key={row.key}
        id={rowElementId(baseId, row.key)}
        role={flat === "option" ? "option" : "treeitem"}
        className="document-tree-row"
        title={node.path}
        aria-level={flat === "option" ? undefined : row.level}
        aria-expanded={folder ? row.open : undefined}
        aria-selected={flat === "option" ? active : folder ? undefined : shown}
        aria-current={shown ? "page" : undefined}
        aria-description={describe(row, place, marked)}
        data-active={active}
        style={{ "--tree-level": row.level } as CSSProperties}
        onMouseMove={() => {
          if (!active) onActivate(row.key);
        }}
        onMouseDown={(event) => {
          event.preventDefault();
        }}
        onClick={() => {
          onActivate(row.key);
          if (folder) onToggle(node.path, !row.open);
          else onOpen(node.path);
        }}
      >
        {flat === undefined && (
          <span className="document-tree-disclosure" aria-hidden="true">
            {folder && <Icon name={row.open ? "disclosureExpanded" : "disclosure"} size={10} />}
          </span>
        )}
        <span className="document-tree-icon" aria-hidden="true">
          <Icon name={folder ? "project" : documentKindIcon(node.entry.kind)} size={14} />
        </span>
        <span className="document-tree-name">{node.name}</span>
        {place !== "" && (
          <span className="document-tree-detail" aria-hidden="true">
            {place}
          </span>
        )}
        {(marked || shown || (folder && !row.open)) && (
          <span className="document-tree-trailing" aria-hidden="true">
            {marked && <span className="document-tree-change-dot" />}
            {folder && !row.open && <span className="document-tree-count">{node.fileCount}</span>}
            {shown && <Icon name="check" size={13} />}
          </span>
        )}
      </div>
    );
  });
}

/** What a screen reader hears after a row's name: its folder, its file count, its changes. */
function describe(row: DocumentTreeRow, place: string, marked: boolean): string | undefined {
  const parts: string[] = [];
  if (place !== "") parts.push(`In ${place}`);
  if (row.node.kind === "folder") parts.push(pluralize(row.node.fileCount, "file"));
  if (marked) parts.push("Outstanding changes");
  return parts.length === 0 ? undefined : parts.join(", ");
}
