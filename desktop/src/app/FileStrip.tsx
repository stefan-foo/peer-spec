import { type KeyboardEvent, useCallback, useLayoutEffect, useMemo, useRef, useState } from "react";

import { Icon, type MenuAction, type MenuItemAction, MenuPopup, nextIndexForKey } from "../components";
import type { DocumentEntry } from "../generated/bindings";
import { useAppCommand } from "./appCommands";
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

interface FileStripProps {
  /** The specification's documents in the core's inventory order. */
  documents: readonly DocumentEntry[];
  /** The specification-relative path of the document the reader shows, if any. */
  shownPath: string | null;
  onOpen: (path: string) => void;
}

/** What the strip measured: the width of each tab and of More, and the room it has. */
interface Measured {
  tabWidths: number[];
  moreWidth: number;
  available: number;
}

function TabFace({ label, menu }: { label: string; menu: boolean }) {
  return (
    <>
      <span className="file-strip-label">{label}</span>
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
    label: file.label,
    checked: file.path === shownPath,
    onSelect: () => {
      onOpen(file.path);
    },
  };
}

function tabAction(tab: StripTab, shownPath: string | null, onOpen: (path: string) => void): MenuAction {
  return tab.kind === "file"
    ? fileAction(tab.file, shownPath, onOpen)
    : { label: tab.label, submenu: tab.files.map((file) => fileAction(file, shownPath, onOpen)) };
}

interface MenuTabProps {
  label: string;
  detail: string;
  selected: boolean;
  tabStop: boolean;
  actions: readonly MenuAction[];
}

/** A tab that opens a menu: a subfolder's files, or More. */
function MenuTab({ label, detail, selected, tabStop, actions }: MenuTabProps) {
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
        <TabFace label={label} menu />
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
 */
export function FileStrip({ documents, shownPath, onOpen }: FileStripProps) {
  const model = useMemo<FileStripModel>(() => fileStripModel(documents), [documents]);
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

  // The selected tab is the tab stop; with none selected, the first.
  const visible = model.tabs.slice(0, visibleCount);
  const selectedIndex = visible.findIndex((tab) => tabHolds(tab, shownPath));
  const stopIndex = selectedIndex >= 0 ? selectedIndex : moreSelected && showMore ? visible.length : 0;

  const onKeyDown = (event: KeyboardEvent<HTMLDivElement>) => {
    const tabs = [...event.currentTarget.querySelectorAll<HTMLElement>('[role="tab"]')];
    const current = tabs.indexOf(event.target as HTMLElement);
    if (current < 0) return;
    const next = nextIndexForKey(event.key, current, tabs.length, { axes: "both", wrap: true });
    if (next === undefined || event.key === "ArrowUp" || event.key === "ArrowDown") return;
    event.preventDefault();
    tabs[next]?.focus();
  };

  if (model.tabs.length === 0 && !hasOthers) {
    return null;
  }
  return (
    <div className="file-strip" ref={stripRef}>
      <div className="file-strip-tabs" role="tablist" aria-label="Files" onKeyDown={onKeyDown}>
        {visible.map((tab, index) =>
          tab.kind === "file" ? (
            <button
              key={tab.file.path}
              type="button"
              role="tab"
              className="file-strip-tab"
              aria-selected={tab.file.path === shownPath}
              tabIndex={index === stopIndex ? 0 : -1}
              title={tab.file.detail}
              onClick={() => {
                onOpen(tab.file.path);
              }}
            >
              <TabFace label={tab.file.label} menu={false} />
            </button>
          ) : (
            <MenuTab
              key={`folder:${tab.folder}`}
              label={tab.label}
              detail={tab.detail}
              selected={tabHolds(tab, shownPath)}
              tabStop={index === stopIndex}
              actions={tab.files.map((file) => fileAction(file, shownPath, onOpen))}
            />
          ),
        )}
        {showMore && (
          <MenuTab
            label="More"
            detail="More files"
            selected={moreSelected}
            tabStop={stopIndex === visible.length}
            actions={moreActions}
          />
        )}
      </div>
      {/* A hidden copy of every tab and More, only to measure; it takes no space and no focus. */}
      <div className="file-strip-measure" ref={measureRef} aria-hidden="true">
        {model.tabs.map((tab) => (
          <span key={tab.kind === "file" ? tab.file.path : `folder:${tab.folder}`} className="file-strip-tab">
            <TabFace label={tab.kind === "file" ? tab.file.label : tab.label} menu={tab.kind === "folder"} />
          </span>
        ))}
        <span className="file-strip-tab">
          <TabFace label="More" menu />
        </span>
      </div>
    </div>
  );
}
