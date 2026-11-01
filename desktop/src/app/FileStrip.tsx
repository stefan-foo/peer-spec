import {
  type KeyboardEvent,
  type RefObject,
  useCallback,
  useLayoutEffect,
  useMemo,
  useRef,
  useState,
} from "react";

import { Icon, type MenuAction, MenuPopup, nextIndexForKey } from "../components";
import type { DocumentEntry } from "../generated/bindings";
import { useSpecificationReview } from "../features/review/useSpecificationReview";
import { useAppCommand } from "./appCommands";
import { adjacentDocument, quickDocuments, switcherSections } from "./fileStripModel";

import "./FileStrip.css";

/** A specification with more documents than this gets a filter field in the switcher menu. */
const filterThreshold = 8;

/** No document has outstanding changes; one array, so the strip's memoised sets keep their identity. */
const noAffectedPaths: readonly string[] = [];

interface FileStripProps {
  /** The specification's documents in the core's inventory order. */
  documents: readonly DocumentEntry[];
  /** The specification-relative path of the document the reader shows, if any. */
  shownPath: string | null;
  /** Shows a document in Document. */
  onOpen: (path: string) => void;
  /** Specification-relative paths with outstanding suggested changes (the core's read), marked with a dot. */
  affectedPaths?: readonly string[];
}

/** The menu entries of the switcher: section headers, then their documents. */
function switcherActions(
  documents: readonly DocumentEntry[],
  query: string,
  shownPath: string | null,
  changed: ReadonlySet<string>,
  onOpen: (path: string) => void,
): MenuAction[] {
  const sections = switcherSections(documents, query);
  if (sections.length === 0) {
    return [{ id: "none", label: "No matching documents", disabled: true, onSelect: () => undefined }];
  }
  return sections.flatMap((section, index) => {
    const entries: MenuAction[] = section.documents.map((document) => ({
      // The path, because a file in a folder and one at the top can share a name.
      id: document.path,
      label: changed.has(document.path) ? `${document.label} · Outstanding changes` : document.label,
      checked: document.path === shownPath,
      onSelect: () => {
        onOpen(document.path);
      },
    }));
    return section.heading === null
      ? entries
      : [
          {
            id: `heading:${section.id}`,
            kind: "header" as const,
            label: section.heading,
            ...(index > 0 ? { separated: true } : {}),
          },
          ...entries,
        ];
  });
}

interface DocumentSwitcherProps {
  documents: readonly DocumentEntry[];
  shownPath: string | null;
  /** The button names the shown document (no quick tab does); otherwise it reads "More", so the quick tabs keep the room. */
  named: boolean;
  /** The button is the selected tab: it names the shown document and Document is shown. */
  selected: boolean;
  tabStop: boolean;
  changed: ReadonlySet<string>;
  /** A document the quick tabs do not show has outstanding changes. */
  marked: boolean;
  onOpen: (path: string) => void;
}

/**
 * One pop-up tab listing every document of the specification, grouped by folder, with a filter
 * field when there are many. It names the shown document by its real file name (its relative path
 * inside a folder) unless a quick tab already does.
 */
function DocumentSwitcher({
  documents,
  shownPath,
  named,
  selected,
  tabStop,
  changed,
  marked,
  onOpen,
}: DocumentSwitcherProps) {
  const [open, setOpen] = useState(false);
  const [query, setQuery] = useState("");
  const buttonRef = useRef<HTMLButtonElement>(null);
  const close = useCallback(() => {
    setOpen(false);
    setQuery("");
  }, []);
  const actions = useMemo(
    () => switcherActions(documents, query, shownPath, changed, onOpen),
    [documents, query, shownPath, changed, onOpen],
  );
  return (
    <span className="file-strip-menu">
      <button
        ref={buttonRef}
        type="button"
        role="tab"
        className="file-strip-tab file-strip-switcher"
        aria-selected={selected}
        aria-haspopup="menu"
        aria-expanded={open}
        tabIndex={tabStop ? 0 : -1}
        aria-label={named ? undefined : "More documents"}
        title={named ? (shownPath ?? undefined) : "Documents"}
        onClick={() => {
          if (open) close();
          else setOpen(true);
        }}
        onKeyDown={(event) => {
          if (event.key === "ArrowDown") {
            event.preventDefault();
            setOpen(true);
          }
        }}
      >
        <span className="file-strip-label">{named ? shownPath : "More"}</span>
        {marked && <span className="file-strip-change-dot" aria-label="Outstanding changes" />}
        <Icon name="menu" size={12} />
      </button>
      {open && (
        <MenuPopup
          label="Documents"
          actions={actions}
          {...(documents.length > filterThreshold
            ? { filter: { label: "Filter documents", query, onQueryChange: setQuery } }
            : {})}
          anchor={buttonRef}
          align="start"
          onDismiss={close}
          onCloseAll={() => {
            close();
            buttonRef.current?.focus();
          }}
        />
      )}
    </span>
  );
}

/**
 * The document tabs of the document bar (desktop/DESIGN.md, improvement 66), as a tab list in this
 * order: a quick tab for each of the conventional `README.md`, `requirements.md`, `design.md` and
 * `tasks.md` the specification has (none is assumed), then the Documents pop-up ("More"). The pop-up
 * is a tab listing every document, so a specification of any format and size is reachable; it names
 * the shown document unless a quick tab does. One indicator under the selected tab glides between
 * tabs (prototype `.tab-ind`). Left and Right arrow, Home and End move between tabs, Enter or Space
 * opens one. Ctrl+Tab and Ctrl+Shift+Tab (the `next_file` and `previous_file` commands, also in the
 * host's View menu) move to the next and previous document in the pop-up's order.
 */
export function FileStrip({ documents, shownPath, onOpen, affectedPaths = noAffectedPaths }: FileStripProps) {
  const quick = useMemo(() => quickDocuments(documents), [documents]);
  const changed = useMemo(() => new Set(affectedPaths), [affectedPaths]);
  const quickPaths = new Set(quick.map((tab) => tab.path));
  const switcherMarked = affectedPaths.some((path) => !quickPaths.has(path));

  const nextFile = useCallback(() => {
    const path = adjacentDocument(documents, shownPath, "next");
    if (path !== null) onOpen(path);
  }, [documents, shownPath, onOpen]);
  const previousFile = useCallback(() => {
    const path = adjacentDocument(documents, shownPath, "previous");
    if (path !== null) onOpen(path);
  }, [documents, shownPath, onOpen]);
  // With a single document there is nothing to move to, so the commands are not offered.
  const canMove = documents.length > 1;
  useAppCommand("next_file", nextFile, canMove);
  useAppCommand("previous_file", previousFile, canMove);

  const hasSwitcher = documents.length > 0;
  const shownQuick = quick.some((tab) => tab.path === shownPath);
  // The switcher names the shown document when no quick tab does.
  const switcherNamesShown = hasSwitcher && shownPath !== null && !shownQuick;

  // The selected tab is the one tab stop; with none selected, the first.
  const stop = shownQuick
    ? `quick:${shownPath ?? ""}`
    : switcherNamesShown
      ? "switcher"
      : quick[0] !== undefined
        ? `quick:${quick[0].path}`
        : "switcher";

  const onKeyDown = (event: KeyboardEvent<HTMLDivElement>) => {
    const tabs = [...event.currentTarget.querySelectorAll<HTMLElement>('[role="tab"]')];
    const current = tabs.indexOf(event.target as HTMLElement);
    if (current < 0) return;
    const next = nextIndexForKey(event.key, current, tabs.length, { axes: "both", wrap: true });
    if (next === undefined || event.key === "ArrowUp" || event.key === "ArrowDown") return;
    event.preventDefault();
    tabs[next]?.focus();
  };

  const strip = useRef<HTMLDivElement>(null);
  const indicator = useTabIndicator(
    strip,
    `${shownPath ?? ""}|${String(switcherNamesShown)}|${String(documents.length)}`,
  );

  return (
    <div className="file-strip-row" role="tablist" aria-label="Documents" onKeyDown={onKeyDown}>
      <div ref={strip} className="file-strip">
        {quick.map((tab) => (
          <button
            key={tab.path}
            type="button"
            role="tab"
            className="file-strip-tab"
            aria-selected={tab.path === shownPath}
            tabIndex={stop === `quick:${tab.path}` ? 0 : -1}
            title={tab.path}
            onClick={() => {
              onOpen(tab.path);
            }}
          >
            <span className="file-strip-label">{tab.label}</span>
            {changed.has(tab.path) && (
              <span className="file-strip-change-dot" aria-label="Outstanding changes" />
            )}
          </button>
        ))}
        {hasSwitcher && (
          <DocumentSwitcher
            documents={documents}
            shownPath={shownPath}
            named={switcherNamesShown}
            selected={switcherNamesShown}
            tabStop={stop === "switcher"}
            changed={changed}
            marked={switcherMarked}
            onOpen={onOpen}
          />
        )}
      </div>
      {indicator}
    </div>
  );
}

/** Inset of the indicator from each side of its tab, as the prototype's 10 px tab padding. */
const indicatorInset = 10;

/**
 * The one sliding indicator under the selected tab of `strip`: it is measured after each layout
 * change (`selection`, or the strip resizing) and moves by a transform, so it glides between tabs
 * (120 ms) and jumps under reduced motion (FileStrip.css). Nothing is drawn while no tab is selected.
 */
function useTabIndicator(strip: RefObject<HTMLDivElement | null>, selection: string) {
  const [place, setPlace] = useState<{ left: number; width: number } | null>(null);
  useLayoutEffect(() => {
    const element = strip.current;
    if (element === null) return;
    const measure = () => {
      const selected = element.querySelector<HTMLElement>('[role="tab"][aria-selected="true"]');
      if (selected === null || selected.offsetWidth === 0) {
        setPlace(null);
        return;
      }
      // The tabs and the indicator share the tab row as their offset parent (FileStrip.css).
      const left = selected.offsetLeft + indicatorInset;
      const width = Math.max(0, selected.offsetWidth - 2 * indicatorInset);
      setPlace((current) => (current?.left === left && current.width === width ? current : { left, width }));
    };
    measure();
    if (typeof ResizeObserver === "undefined") return;
    const observer = new ResizeObserver(measure);
    observer.observe(element);
    return () => {
      observer.disconnect();
    };
  }, [strip, selection]);
  return place === null ? null : (
    <span
      className="file-strip-indicator"
      aria-hidden="true"
      style={{ width: `${String(place.width)}px`, transform: `translateX(${String(place.left)}px)` }}
    />
  );
}

/** The document bar and reader share the specification's core discovery read and notice lifecycle. */
export function SpecificationFileStrip({
  specificationId,
  ...props
}: FileStripProps & { specificationId: string }) {
  const review = useSpecificationReview(specificationId);
  return (
    <FileStrip
      {...props}
      affectedPaths={review.readFailure === null ? review.affectedPaths : noAffectedPaths}
    />
  );
}
