import { type KeyboardEvent, type RefObject, useEffect, useId, useMemo, useRef, useState } from "react";

import { Icon } from "../components";
import { useAnchoredOverlay, useDismissOnOutsidePress } from "../components/anchoredOverlay";
import type { DocumentEntry } from "../generated/bindings";
import { readingRecords, useReadingRecords } from "../features/reader/readingRecords";
import { DocumentTreeRows, rowElementId, runTreeKey } from "./DocumentTreeRows";
import { documentTree, recentDocuments, searchDocuments, visibleTreeRows } from "./documentTree";
import { useOpenFolders } from "./openFolders";

import "./DocumentsPopover.css";

/** Distance of the pop-up from the bottom of its tab. */
const popoverGap = 4;

interface DocumentsPopoverProps {
  specificationId: string;
  documents: readonly DocumentEntry[];
  shownPath: string | null;
  /** Specification-relative paths with outstanding suggested changes. */
  changed: ReadonlySet<string>;
  /** The tab the pop-up opens under; a press on it is not outside the pop-up. */
  anchor: RefObject<HTMLElement | null>;
  onOpen: (path: string) => void;
  /** A press landed outside the pop-up and its tab. */
  onDismiss: () => void;
  /** A document was opened, or Escape or Tab was pressed: the owner closes it and focuses its tab. */
  onCloseAll: () => void;
}

/**
 * The Documents pop-up of the document bar: one search field over the specification's documents.
 * With the field empty it lists the documents read most recently (not the shown one) and the folder
 * tree, with the folders holding the shown file open and the folders opened before still open
 * (shared with the navigator's Files view). Typing replaces the tree with the files whose name or
 * folder matches, best first, the name before the dimmed folder. The focus stays in the field (a
 * combobox): Up and Down move, Right and Left open and close folders, Return opens, Escape clears
 * the search and then closes. Mount it only while open.
 */
export function DocumentsPopover({
  specificationId,
  documents,
  shownPath,
  changed,
  anchor,
  onOpen,
  onDismiss,
  onCloseAll,
}: DocumentsPopoverProps) {
  const baseId = useId();
  const popoverRef = useRef<HTMLDivElement>(null);
  const [query, setQuery] = useState("");
  const [activeKey, setActiveKey] = useState<string | null>(shownPath);
  const folders = useOpenFolders(specificationId);
  const readings = useReadingRecords();

  useAnchoredOverlay(true, popoverRef, anchor, "start", popoverGap);
  useDismissOnOutsidePress(true, popoverRef, anchor, onDismiss);

  const { reveal } = folders;
  useEffect(() => {
    if (shownPath !== null) reveal(shownPath);
  }, [reveal, shownPath]);

  const tree = useMemo(() => documentTree(documents), [documents]);
  const searching = query.trim() !== "";
  const matchRows = useMemo(() => searchDocuments(documents, query), [documents, query]);

  const recentRows = useMemo(
    () => recentDocuments(readingRecords.recentDocumentsOf(specificationId), documents, shownPath),
    // `readings` changes whenever a document is read, which is what reorders the recent ones.
    // eslint-disable-next-line react-hooks/exhaustive-deps
    [specificationId, documents, shownPath, readings],
  );
  const treeRows = visibleTreeRows(tree, (folder) => folders.open.has(folder));
  const rows = searching ? matchRows : [...recentRows, ...treeRows];
  const active = rows.find((row) => row.key === activeKey) ?? rows[0];
  const activeId = active === undefined ? undefined : rowElementId(baseId, active.key);

  useEffect(() => {
    if (activeId !== undefined) document.getElementById(activeId)?.scrollIntoView({ block: "nearest" });
  }, [activeId]);

  const open = (path: string) => {
    onCloseAll();
    onOpen(path);
  };

  const onKeyDown = (event: KeyboardEvent<HTMLInputElement>) => {
    // The pop-up owns the keyboard while open; the tab list around it must not act on these keys.
    event.stopPropagation();
    if (event.nativeEvent.isComposing) return;
    if (event.key === "Escape") {
      event.preventDefault();
      if (query !== "") {
        setQuery("");
        setActiveKey(shownPath);
      } else {
        onCloseAll();
      }
      return;
    }
    if (event.key === "Tab") {
      onCloseAll();
      return;
    }
    // While typing, Left and Right move the caret, and Home and End stay the field's.
    if (searching && (event.key === "ArrowLeft" || event.key === "ArrowRight")) return;
    const handled = runTreeKey(
      event,
      rows,
      active?.key ?? null,
      { onActivate: setActiveKey, onToggle: folders.setOpen, onOpen: open },
      false,
    );
    if (handled) event.preventDefault();
  };

  const listId = `${baseId}-list`;
  return (
    <div ref={popoverRef} className="documents-popover" popover="manual" role="dialog" aria-label="Documents">
      <div className="documents-popover-field">
        <span className="documents-popover-field-icon" aria-hidden="true">
          <Icon name="search" size={13} />
        </span>
        <input
          type="text"
          className="documents-popover-input"
          role="combobox"
          aria-label="Search documents"
          aria-expanded="true"
          aria-controls={listId}
          aria-autocomplete="list"
          aria-activedescendant={activeId}
          placeholder="Search documents"
          autoComplete="off"
          autoCorrect="off"
          spellCheck={false}
          autoFocus
          value={query}
          onChange={(event) => {
            setQuery(event.target.value);
            setActiveKey(null);
          }}
          onKeyDown={onKeyDown}
        />
      </div>
      {searching ? (
        <div id={listId} className="documents-popover-list" role="listbox" aria-label="Matching documents">
          <DocumentTreeRows
            baseId={baseId}
            rows={matchRows}
            activeKey={active?.key ?? null}
            shownPath={shownPath}
            changed={changed}
            flat="option"
            onActivate={setActiveKey}
            onToggle={folders.setOpen}
            onOpen={open}
          />
          {matchRows.length === 0 && <div className="document-tree-empty">No matching documents</div>}
        </div>
      ) : (
        <div id={listId} className="documents-popover-list" role="tree" aria-label="Documents">
          {recentRows.length > 0 && (
            <div role="group" aria-label="Recent">
              <div className="document-tree-heading" aria-hidden="true">
                Recent
              </div>
              <DocumentTreeRows
                baseId={baseId}
                rows={recentRows}
                activeKey={active?.key ?? null}
                shownPath={null}
                changed={changed}
                flat="treeitem"
                onActivate={setActiveKey}
                onToggle={folders.setOpen}
                onOpen={open}
              />
            </div>
          )}
          <div role="group" aria-label="All documents">
            {recentRows.length > 0 && (
              <div className="document-tree-heading documents-popover-separated" aria-hidden="true">
                All documents
              </div>
            )}
            <DocumentTreeRows
              baseId={baseId}
              rows={treeRows}
              activeKey={active?.key ?? null}
              shownPath={shownPath}
              changed={changed}
              onActivate={setActiveKey}
              onToggle={folders.setOpen}
              onOpen={open}
            />
          </div>
        </div>
      )}
      <span className="ps-visually-hidden" role="status">
        {searching
          ? matchRows.length === 0
            ? "No matching documents"
            : `${String(matchRows.length)} ${matchRows.length === 1 ? "match" : "matches"}`
          : ""}
      </span>
    </div>
  );
}
