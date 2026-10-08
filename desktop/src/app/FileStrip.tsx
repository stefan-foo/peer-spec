import { type KeyboardEvent, useCallback, useLayoutEffect, useMemo, useRef, useState } from "react";

import { Icon, type MenuAction, type MenuItemAction, MenuPopup, nextIndexForKey } from "../components";
import type { DocumentEntry } from "../generated/bindings";
import { useSpecificationReview } from "../features/review/useSpecificationReview";
import { commandShortcutLabel, useAppCommand } from "./appCommands";
import {
  type FileStripModel,
  type StripFile,
  type StripTab,
  adjacentFile,
  fileStripModel,
  stripFiles,
  tabHolds,
  visibleTabCount,
} from "./fileStripModel";

import "./FileStrip.css";

/** The space between neighbouring tabs; FileStrip.css sets the same. */
const tabGap = 2;
const noAffectedPaths: readonly string[] = [];

const discussionsShortcut = commandShortcutLabel("toggle_discussions");

/** The trailing Discussions tab: the specification's other view (desktop/DESIGN.md, improvement 67). */
export interface DiscussionsTab {
  /** The Discussions view is shown; no file tab is selected then. */
  selected: boolean;
  /** The count of discussions that need the person, or `null` for no pill. */
  count: string | null;
  onShow: () => void;
}

interface FileStripProps {
  /** Paths with outstanding suggested changes, from the core's outstanding proposals read. */
  affectedPaths?: readonly string[];
  /** The specification's documents in the core's inventory order. */
  documents: readonly DocumentEntry[];
  /** The specification-relative path of the document the reader shows, if any. */
  shownPath: string | null;
  /** Shows a file in Document. */
  onOpen: (path: string) => void;
  /** The trailing Discussions tab, after the files and More. */
  discussions: DiscussionsTab;
}

/** What the strip measured: the width of each tab and of More, and the room it has. */
interface Measured {
  tabWidths: number[];
  moreWidth: number;
  available: number;
}

function TabFace({ label, menu, changed = false }: { label: string; menu: boolean; changed?: boolean }) {
  return (
    <>
      <span className="file-strip-label">{label}</span>
      {changed && <span className="file-strip-change-dot" role="img" aria-label="Outstanding changes" />}
      {menu && <Icon name="menu" size={10} />}
    </>
  );
}

function fileAction(
  file: StripFile,
  shownPath: string | null,
  onOpen: (path: string) => void,
): MenuItemAction {
  return {
    // The path, because a folder tab and another file can share a label.
    id: file.path,
    label: file.hasChanges ? `${file.label} · Outstanding changes` : file.label,
    checked: file.path === shownPath,
    onSelect: () => {
      onOpen(file.path);
    },
  };
}

function tabAction(tab: StripTab, shownPath: string | null, onOpen: (path: string) => void): MenuAction {
  return tab.kind === "file"
    ? fileAction(tab.file, shownPath, onOpen)
    : {
        id: `folder:${tab.folder}`,
        label: tab.label,
        submenu: tab.files.map((file) => fileAction(file, shownPath, onOpen)),
      };
}

interface MenuTabProps {
  changed: boolean;
  label: string;
  detail: string;
  selected: boolean;
  tabStop: boolean;
  actions: readonly MenuAction[];
}

/** A tab that opens a menu: a subfolder's files, or More. */
function MenuTab({ label, detail, selected, tabStop, actions, changed }: MenuTabProps) {
  const [open, setOpen] = useState(false);
  const buttonRef = useRef<HTMLButtonElement>(null);
  const close = useCallback(() => {
    setOpen(false);
  }, []);
  return (
    <span className="file-strip-menu">
      <button
        ref={buttonRef}
        type="button"
        role="tab"
        className="file-strip-tab"
        aria-selected={selected}
        aria-haspopup="menu"
        aria-expanded={open}
        tabIndex={tabStop ? 0 : -1}
        title={detail}
        onClick={() => {
          setOpen(!open);
        }}
        onKeyDown={(event) => {
          if (event.key === "ArrowDown") {
            event.preventDefault();
            setOpen(true);
          }
        }}
      >
        <TabFace label={label} menu changed={changed} />
      </button>
      {open && (
        <MenuPopup
          label={label}
          actions={actions}
          anchor={buttonRef}
          align="start"
          onDismiss={close}
          onCloseAll={() => {
            setOpen(false);
            buttonRef.current?.focus();
          }}
        />
      )}
    </span>
  );
}

/**
 * The strip of the selected specification's files in the title bar (desktop/DESIGN.md, improvement
 * 65): a tab list with one tab per Markdown file in the core's order, a menu tab per subfolder and
 * a trailing "More" menu for the other files and for the tabs that do not fit. The shown file is
 * selected; Left and Right arrow, Home and End move between tabs, Enter or Space opens one.
 *
 * Tabs that do not fit collapse into More from the end, measured in the browser against a hidden
 * copy of every tab, so a label is never cut mid-word (`visibleTabCount`). Ctrl+Tab and
 * Ctrl+Shift+Tab (the `next_file` and `previous_file` commands, also in the host's View menu) move
 * to the next and previous file of the strip.
 *
 * After the files, outside the measured part so it never collapses into More, is the Discussions
 * tab: it shows the specification's Discussions view, with a pill counting the discussions that need
 * the person. While Discussions is shown it is the selected tab and no file is.
 */
export function FileStrip({
  documents,
  shownPath,
  onOpen,
  discussions,
  affectedPaths = noAffectedPaths,
}: FileStripProps) {
  const model = useMemo<FileStripModel>(
    () => fileStripModel(documents, affectedPaths),
    [documents, affectedPaths],
  );
  const stripRef = useRef<HTMLDivElement>(null);
  const measureRef = useRef<HTMLDivElement>(null);
  const [measured, setMeasured] = useState<Measured | null>(null);

  const nextFile = useCallback(() => {
    const path = adjacentFile(model, shownPath, "next");
    if (path !== null) onOpen(path);
  }, [model, shownPath, onOpen]);
  const previousFile = useCallback(() => {
    const path = adjacentFile(model, shownPath, "previous");
    if (path !== null) onOpen(path);
  }, [model, shownPath, onOpen]);
  // With a single file there is nothing to move to, so the commands are not offered.
  const canMove = useMemo(() => stripFiles(model).length > 1, [model]);
  useAppCommand("next_file", nextFile, canMove);
  useAppCommand("previous_file", previousFile, canMove);

  // Measure the hidden copy of the tabs, and follow the room the strip has.
  useLayoutEffect(() => {
    const strip = stripRef.current;
    const copy = measureRef.current;
    if (strip === null || copy === null) return;
    const measure = () => {
      const widths = [...copy.children].map((child) => child.getBoundingClientRect().width);
      const moreWidth = widths.pop() ?? 0;
      const available = strip.getBoundingClientRect().width;
      setMeasured((previous) =>
        previous !== null &&
        previous.available === available &&
        previous.moreWidth === moreWidth &&
        previous.tabWidths.length === widths.length &&
        previous.tabWidths.every((width, index) => width === widths[index])
          ? previous
          : { tabWidths: widths, moreWidth, available },
      );
    };
    measure();
    const observer = new ResizeObserver(measure);
    observer.observe(strip);
    return () => {
      observer.disconnect();
    };
  }, [model]);

  const hasOthers = model.others.length > 0;
  const visibleCount =
    measured === null
      ? model.tabs.length
      : visibleTabCount({
          tabWidths: measured.tabWidths,
          moreWidth: measured.moreWidth,
          gap: tabGap,
          available: measured.available,
          hasOthers,
        });
  const collapsed = model.tabs.slice(visibleCount);
  const showMore = hasOthers || collapsed.length > 0;
  const moreActions: MenuAction[] = [
    ...collapsed.map((tab) => tabAction(tab, shownPath, onOpen)),
    ...model.others.map((file, index) => ({
      ...fileAction(file, shownPath, onOpen),
      ...(index === 0 && collapsed.length > 0 ? { separated: true } : {}),
    })),
  ];
  const moreSelected =
    model.others.some((file) => file.path === shownPath) || collapsed.some((tab) => tabHolds(tab, shownPath));

  // The selected tab is the tab stop; with none selected, the first. While Discussions is shown,
  // it is the only selected tab.
  const visible = model.tabs.slice(0, visibleCount);
  const selectedPath = discussions.selected ? null : shownPath;
  const selectedIndex = visible.findIndex((tab) => tabHolds(tab, selectedPath));
  const moreHoldsSelected = moreSelected && !discussions.selected;
  const stopIndex = discussions.selected
    ? -1
    : selectedIndex >= 0
      ? selectedIndex
      : moreHoldsSelected && showMore
        ? visible.length
        : 0;

  const onKeyDown = (event: KeyboardEvent<HTMLDivElement>) => {
    const tabs = [...event.currentTarget.querySelectorAll<HTMLElement>('[role="tab"]')];
    const current = tabs.indexOf(event.target as HTMLElement);
    if (current < 0) return;
    const next = nextIndexForKey(event.key, current, tabs.length, { axes: "both", wrap: true });
    if (next === undefined || event.key === "ArrowUp" || event.key === "ArrowDown") return;
    event.preventDefault();
    tabs[next]?.focus();
  };

  return (
    <div className="file-strip-row" role="tablist" aria-label="Files and discussions" onKeyDown={onKeyDown}>
      <div className="file-strip" ref={stripRef}>
        <div className="file-strip-tabs">
          {visible.map((tab, index) =>
            tab.kind === "file" ? (
              <button
                key={tab.file.path}
                type="button"
                role="tab"
                className="file-strip-tab"
                aria-selected={tab.file.path === selectedPath}
                tabIndex={index === stopIndex ? 0 : -1}
                title={tab.file.detail}
                onClick={() => {
                  onOpen(tab.file.path);
                }}
              >
                <TabFace label={tab.file.label} menu={false} changed={tab.file.hasChanges} />
              </button>
            ) : (
              <MenuTab
                key={`folder:${tab.folder}`}
                label={tab.label}
                changed={tab.files.some((file) => file.hasChanges)}
                detail={tab.detail}
                selected={tabHolds(tab, selectedPath)}
                tabStop={index === stopIndex}
                actions={tab.files.map((file) => fileAction(file, shownPath, onOpen))}
              />
            ),
          )}
          {showMore && (
            <MenuTab
              label="More"
              changed={
                model.others.some((file) => file.hasChanges) ||
                collapsed.some((tab) =>
                  tab.kind === "file" ? tab.file.hasChanges : tab.files.some((file) => file.hasChanges),
                )
              }
              detail="More files"
              selected={moreHoldsSelected}
              tabStop={stopIndex === visible.length}
              actions={moreActions}
            />
          )}
        </div>
        {/* A hidden copy of every tab and More, only to measure; it takes no space and no focus. */}
        <div className="file-strip-measure" ref={measureRef} aria-hidden="true">
          {model.tabs.map((tab) => (
            <span
              key={tab.kind === "file" ? tab.file.path : `folder:${tab.folder}`}
              className="file-strip-tab"
            >
              <TabFace
                label={tab.kind === "file" ? tab.file.label : tab.label}
                menu={tab.kind === "folder"}
                changed={
                  tab.kind === "file" ? tab.file.hasChanges : tab.files.some((file) => file.hasChanges)
                }
              />
            </span>
          ))}
          <span className="file-strip-tab">
            <TabFace label="More" menu />
          </span>
        </div>
      </div>
      <span className="file-strip-divider" aria-hidden="true" />
      <button
        type="button"
        role="tab"
        className="file-strip-tab file-strip-discussions"
        aria-selected={discussions.selected}
        tabIndex={discussions.selected ? 0 : -1}
        title={`Discussions of this specification (${discussionsShortcut})`}
        onClick={discussions.onShow}
      >
        <span className="file-strip-label">Discussions</span>
        {discussions.count !== null && (
          <span className="file-strip-count">
            <span aria-hidden="true">{discussions.count}</span>
            <span className="ps-visually-hidden">, {discussions.count} need you</span>
          </span>
        )}
      </button>
    </div>
  );
}

/** The title bar and reader share the specification's core discovery read and notice lifecycle. */
export function SpecificationFileStrip({
  specificationId,
  ...props
}: FileStripProps & { specificationId: string }) {
  const review = useSpecificationReview(specificationId);
  return <FileStrip {...props} affectedPaths={review.readFailure === null ? review.affectedPaths : []} />;
}
