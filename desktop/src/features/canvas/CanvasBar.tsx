import { type RefObject, useLayoutEffect, useRef, useState } from "react";

import { commandShortcutLabel } from "../../app/appCommands";
import { Icon, IconButton, type MenuAction, MenuButton, MenuPopup } from "../../components";
import { currentPlatform, shortcutLabel } from "../../theme/platform";
import type { BarTool } from "../design/DesignBar";
import { zoomLabel } from "../reader/readerState";
import { CanvasToolButtons } from "./CanvasFocusBar";
import { canvasZoomLimits } from "./canvasGeometry";
import type { CanvasSection } from "./canvasModel";
import type { CanvasStackStep } from "./useCanvasHistory";
import type { CanvasTweaks } from "./useCanvasTweaks";

/** The own-change controls of the canvas bar; `null` on a guest's device, which has none (D49, D60). */
export interface CanvasBarHistory {
  undo: CanvasStackStep;
  redo: CanvasStackStep;
  onVersionHistory: () => void;
}

/** One item of the Add menu: off with its reason when it cannot be used. */
export interface CanvasAddItem {
  unavailable: string | null;
  onSelect: () => void;
}

/** The Add menu (REQ-237.1): a new screen asked from your agent, a section and an existing design. */
export interface CanvasBarAdd {
  newScreen: CanvasAddItem;
  section: CanvasAddItem;
  existing: CanvasAddItem;
}

/** The canvas bar drops its Fit button (Fit stays in the zoom menu) below this width, in CSS pixels. */
const compactBarBelow = 360;

/** Zoom levels the zoom menu offers besides Fit. */
const zoomPresets = [0.25, 0.5, 1, 2] as const;

/**
 * The canvas bar (SPEC-024 REQ-232.2, REQ-233.1), shaped like the design bar (D66): Select and Area
 * (REQ-232.5; only who may start discussions has them), Add (New screen…, Section, Existing HTML
 * file…; REQ-237), jump-to-section,
 * Play (P; disabled with its reason) and, when the canvas shows the design system, Tweaks of its
 * tokens (REQ-180.5), then Undo and Redo of the canvas's own changes and a menu with Version
 * history… (REQ-239.2, REQ-240; not on a guest's device) at its start, and at its end zoom out,
 * the zoom level (a menu with Fit and preset levels), zoom in and Fit. A narrow bar leaves Fit to
 * the zoom menu, so nothing is clipped.
 */
export function CanvasBar({
  tools,
  sections,
  scale,
  onShowSection,
  onZoomStep,
  onZoomTo,
  onFit,
  playUnavailable,
  onPlay,
  tweaks,
  tweaksAnchor,
  history,
  add,
}: {
  sections: CanvasSection[];
  scale: number;
  onShowSection: (section: CanvasSection) => void;
  onZoomStep: (direction: 1 | -1) => void;
  onZoomTo: (scale: number) => void;
  onFit: () => void;
  /** Why Play cannot start, or `null` when it can. */
  playUnavailable: string | null;
  onPlay: () => void;
  /** Tweaks of the design system's tokens; `null` while the canvas shows no design system (D67). */
  tweaks: CanvasTweaks | null;
  /** Where the Tweaks popover is anchored: around the Tweaks button. */
  tweaksAnchor: RefObject<HTMLSpanElement | null>;
  history: CanvasBarHistory | null;
  /** The Add menu (REQ-237.1); each item is off with its reason when it cannot be used. */
  add: CanvasBarAdd;
  /** Select and Area, or `null` for who may not start discussions. */
  tools: { activeTool: BarTool | null; onToggleTool: (tool: BarTool) => void } | null;
}) {
  const bar = useRef<HTMLDivElement>(null);
  const sectionsButton = useRef<HTMLButtonElement>(null);
  const zoomButton = useRef<HTMLButtonElement>(null);
  const addButton = useRef<HTMLButtonElement>(null);
  const [width, setWidth] = useState<number | null>(null);
  const [menu, setMenu] = useState<"add" | "sections" | "zoom" | null>(null);
  const [moreOpen, setMoreOpen] = useState(false);
  useLayoutEffect(() => {
    const element = bar.current;
    if (element === null) return;
    const measure = () => {
      setWidth(element.getBoundingClientRect().width);
    };
    measure();
    const observer = new ResizeObserver(measure);
    observer.observe(element);
    return () => {
      observer.disconnect();
    };
  }, []);
  const compact = width !== null && width < compactBarBelow;
  const close = () => {
    setMenu(null);
  };
  const sectionActions: MenuAction[] = sections.map((section, index) => ({
    label:
      section.label !== null && section.label.length > 0 ? section.label : `Section ${String(index + 1)}`,
    onSelect: () => {
      onShowSection(section);
    },
  }));
  const zoomActions: MenuAction[] = [
    { label: "Fit", shortcut: "Shift+1", onSelect: onFit },
    ...zoomPresets.map((preset, index): MenuAction => ({
      label: zoomLabel(preset),
      separated: index === 0,
      checked: Math.abs(scale - preset) < 0.005,
      onSelect: () => {
        onZoomTo(preset);
      },
    })),
  ];
  const noSections = sections.length === 0;
  const addEntry = (label: string, item: CanvasAddItem, separated = false): MenuAction => ({
    label,
    disabled: item.unavailable !== null,
    title: item.unavailable ?? undefined,
    separated,
    onSelect: item.onSelect,
  });
  const addActions: MenuAction[] = [
    addEntry("New screen…", add.newScreen),
    addEntry("Section", add.section, true),
    addEntry("Existing HTML file…", add.existing),
  ];

  return (
    <div ref={bar} className="design-bar canvas-bar">
      {tools !== null && (
        <CanvasToolButtons activeTool={tools.activeTool} onToggleTool={tools.onToggleTool} />
      )}
      <button
        ref={addButton}
        type="button"
        className="design-bar-text-button"
        aria-haspopup="menu"
        aria-expanded={menu === "add"}
        onClick={() => {
          setMenu((open) => (open === "add" ? null : "add"));
        }}
      >
        <span>Add</span>
        <Icon name="menu" size={12} />
      </button>
      <button
        ref={sectionsButton}
        type="button"
        className="design-bar-text-button"
        aria-haspopup="menu"
        aria-expanded={menu === "sections"}
        disabled={noSections}
        title={noSections ? "This canvas has no sections" : undefined}
        onClick={() => {
          setMenu((open) => (open === "sections" ? null : "sections"));
        }}
      >
        <span>Sections</span>
        <Icon name="menu" size={12} />
      </button>
      <button
        type="button"
        className="design-bar-text-button"
        disabled={playUnavailable !== null}
        title={playUnavailable ?? "Play (P)"}
        aria-keyshortcuts="P"
        onClick={onPlay}
      >
        Play
      </button>
      {tweaks !== null && (
        <span ref={tweaksAnchor} className="design-bar-anchor">
          <IconButton
            size="small"
            label="Tweaks"
            icon={<Icon name="tweaks" size={14} />}
            aria-pressed={tweaks.open}
            aria-haspopup="dialog"
            disabled={tweaks.unavailable !== null}
            unavailable={tweaks.unavailable}
            onClick={tweaks.toggle}
          />
        </span>
      )}
      {history !== null && (
        <>
          <IconButton
            size="small"
            label="Undo"
            shortcut={shortcutLabel({ key: "z" }, currentPlatform)}
            icon={<Icon name="undo" size={14} />}
            disabled={history.undo.disabled}
            unavailable={history.undo.unavailable}
            onClick={history.undo.onClick}
          />
          <IconButton
            size="small"
            label="Redo"
            shortcut={shortcutLabel({ key: "z", shift: true }, currentPlatform)}
            icon={<Icon name="redo" size={14} />}
            disabled={history.redo.disabled}
            unavailable={history.redo.unavailable}
            onClick={history.redo.onClick}
          />
          <MenuButton
            label="More canvas actions"
            icon={<Icon name="more" size={14} />}
            variant="borderless"
            size="small"
            open={moreOpen}
            onOpenChange={setMoreOpen}
            actions={[
              {
                label: "Version history…",
                shortcut: commandShortcutLabel("version_history"),
                onSelect: history.onVersionHistory,
              },
            ]}
          />
        </>
      )}
      <div className="design-bar-end">
        <IconButton
          size="small"
          label="Zoom out"
          shortcut="−"
          icon={<Icon name="zoomOut" size={14} />}
          disabled={scale <= canvasZoomLimits.minimum + 0.0005}
          onClick={() => {
            onZoomStep(-1);
          }}
        />
        <button
          ref={zoomButton}
          type="button"
          className="design-bar-text-button canvas-zoom-level"
          aria-haspopup="menu"
          aria-expanded={menu === "zoom"}
          aria-label={`Zoom: ${zoomLabel(scale)}`}
          onClick={() => {
            setMenu((open) => (open === "zoom" ? null : "zoom"));
          }}
        >
          <span>{zoomLabel(scale)}</span>
          <Icon name="menu" size={12} />
        </button>
        <IconButton
          size="small"
          label="Zoom in"
          shortcut="+"
          icon={<Icon name="zoomIn" size={14} />}
          disabled={scale >= canvasZoomLimits.maximum - 0.0005}
          onClick={() => {
            onZoomStep(1);
          }}
        />
        {!compact && (
          <button type="button" className="design-bar-text-button" title="Fit (Shift+1)" onClick={onFit}>
            Fit
          </button>
        )}
      </div>
      {menu === "add" && (
        <MenuPopup
          label="Add"
          actions={addActions}
          anchor={addButton}
          align="start"
          onDismiss={close}
          onCloseAll={() => {
            close();
            addButton.current?.focus();
          }}
        />
      )}
      {menu === "sections" && (
        <MenuPopup
          label="Sections"
          actions={sectionActions}
          anchor={sectionsButton}
          align="start"
          onDismiss={close}
          onCloseAll={() => {
            close();
            sectionsButton.current?.focus();
          }}
        />
      )}
      {menu === "zoom" && (
        <MenuPopup
          label="Zoom"
          actions={zoomActions}
          anchor={zoomButton}
          align="end"
          onDismiss={close}
          onCloseAll={() => {
            close();
            zoomButton.current?.focus();
          }}
        />
      )}
    </div>
  );
}
