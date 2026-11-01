import { type KeyboardEvent, type RefObject, useEffect, useId, useMemo, useRef, useState } from "react";

import { Icon, pluralize } from "../../components";
import { DocumentTreeRows, rowElementId, runTreeKey } from "../../app/DocumentTreeRows";
import { documentTree, searchDocuments, visibleTreeRows } from "../../app/documentTree";
import { useOpenFolders } from "../../app/openFolders";
import type { DocumentEntry } from "../../generated/bindings";
import { useSpecificationReview } from "../review/useSpecificationReview";

const noPaths: readonly string[] = [];

interface FilesNavigatorProps {
  specificationId: string;
  /** The specification's documents in the core's inventory order. */
  documents: readonly DocumentEntry[];
  /** The document the reader shows, if any. */
  shownPath: string | null;
  onOpen: (path: string) => void;
  /** The filter field, which the navigator's search button focuses. */
  filterRef: RefObject<HTMLInputElement | null>;
}

/**
 * The navigator's Files view: the shown specification's documents as a folder tree, with a filter
 * field over it. The folders holding the shown document open by themselves, and the open folders
 * are the Documents pop-up's (`openFolders.ts`). Typing in the field lists the matching files
 * instead, as the pop-up does; Up and Down move through them and Return opens one, Escape clears.
 * The tree is one tab stop naming its active row: the arrow keys move, open and close folders,
 * Return opens a file. Outstanding suggested changes are marked as in the document tabs.
 */
export function FilesNavigator({
  specificationId,
  documents,
  shownPath,
  onOpen,
  filterRef,
}: FilesNavigatorProps) {
  const baseId = useId();
  const treeRef = useRef<HTMLDivElement>(null);
  const [query, setQuery] = useState("");
  const [activeKey, setActiveKey] = useState<string | null>(null);
  const folders = useOpenFolders(specificationId);
  const review = useSpecificationReview(specificationId);
  const changed = useMemo(
    () => new Set(review.readFailure === null ? review.affectedPaths : noPaths),
    [review.readFailure, review.affectedPaths],
  );

  const { reveal } = folders;
  useEffect(() => {
    if (shownPath !== null) reveal(shownPath);
  }, [reveal, shownPath]);

  const tree = useMemo(() => documentTree(documents), [documents]);
  const searching = query.trim() !== "";
  const matchRows = useMemo(() => searchDocuments(documents, query), [documents, query]);
  const treeRows = visibleTreeRows(tree, (folder) => folders.open.has(folder));
  const rows = searching ? matchRows : treeRows;
  const active =
    rows.find((row) => row.key === activeKey) ?? rows.find((row) => row.key === shownPath) ?? rows[0];
  const activeId = active === undefined ? undefined : rowElementId(baseId, active.key);

  useEffect(() => {
    if (activeId !== undefined) document.getElementById(activeId)?.scrollIntoView({ block: "nearest" });
  }, [activeId]);

  const handlers = { onActivate: setActiveKey, onToggle: folders.setOpen, onOpen };

  const onFieldKeyDown = (event: KeyboardEvent<HTMLInputElement>) => {
    if (event.nativeEvent.isComposing) return;
    if (event.key === "Escape" && query !== "") {
      event.preventDefault();
      setQuery("");
      setActiveKey(null);
      return;
    }
    if (!searching) {
      if (event.key === "ArrowDown") {
        event.preventDefault();
        treeRef.current?.focus();
      }
      return;
    }
    if (event.key === "ArrowLeft" || event.key === "ArrowRight") return;
    if (runTreeKey(event, rows, active?.key ?? null, handlers, false)) event.preventDefault();
  };

  const onTreeKeyDown = (event: KeyboardEvent<HTMLDivElement>) => {
    if (runTreeKey(event, rows, active?.key ?? null, handlers)) event.preventDefault();
  };

  const listId = `${baseId}-list`;
  return (
    <div className="files-navigator">
      <div className="sidebar-search-row">
        <div className="search-field">
          <span className="search-field-icon" aria-hidden="true">
            <Icon name="search" size={12} />
          </span>
          <input
            ref={filterRef}
            type="text"
            className="search-field-input"
            role="combobox"
            placeholder="Filter files"
            aria-label="Filter files"
            aria-expanded={searching}
            aria-controls={listId}
            aria-autocomplete="list"
            aria-activedescendant={searching ? activeId : undefined}
            autoComplete="off"
            spellCheck={false}
            value={query}
            onChange={(event) => {
              setQuery(event.target.value);
              setActiveKey(null);
            }}
            onKeyDown={onFieldKeyDown}
          />
          {query !== "" && (
            <button
              type="button"
              className="search-field-clear"
              aria-label="Clear filter"
              title="Clear filter"
              onClick={() => {
                setQuery("");
                setActiveKey(null);
              }}
            >
              <Icon name="clear" size={13} filled />
            </button>
          )}
        </div>
      </div>
      {searching ? (
        <div id={listId} className="files-navigator-list" role="listbox" aria-label="Matching files">
          <DocumentTreeRows
            baseId={baseId}
            rows={matchRows}
            activeKey={active?.key ?? null}
            shownPath={shownPath}
            changed={changed}
            flat="option"
            {...handlers}
          />
          {matchRows.length === 0 && <div className="document-tree-empty">No matching files</div>}
        </div>
      ) : (
        <div
          ref={treeRef}
          id={listId}
          className="files-navigator-list"
          role="tree"
          aria-label="Files"
          tabIndex={0}
          aria-activedescendant={activeId}
          onKeyDown={onTreeKeyDown}
        >
          <DocumentTreeRows
            baseId={baseId}
            rows={treeRows}
            activeKey={active?.key ?? null}
            shownPath={shownPath}
            changed={changed}
            {...handlers}
          />
        </div>
      )}
      <span className="ps-visually-hidden" role="status">
        {searching
          ? matchRows.length === 0
            ? "No matching files"
            : pluralize(matchRows.length, "file")
          : ""}
      </span>
    </div>
  );
}
