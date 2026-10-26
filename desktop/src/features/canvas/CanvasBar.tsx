import { type RefObject, useLayoutEffect, useRef, useState } from "react";

import { Icon, IconButton, type MenuAction, MenuPopup } from "../../components";
import { zoomLabel } from "../reader/readerState";
import { canvasZoomLimits } from "./canvasGeometry";
import type { CanvasSection } from "./canvasModel";
import type { CanvasTweaks } from "./useCanvasTweaks";

/** The canvas bar drops its Fit button (Fit stays in the zoom menu) below this width, in CSS pixels. */
const compactBarBelow = 360;

/** Zoom levels the zoom menu offers besides Fit. */
const zoomPresets = [0.25, 0.5, 1, 2] as const;

/**
 * The canvas bar (SPEC-024 REQ-232.2, REQ-233.1), shaped like the design bar (D66): jump-to-section,
 * Play (P; disabled with its reason) and, when the canvas shows the design system, Tweaks of its
 * tokens (REQ-180.5) at its start, and at its end zoom out, the zoom level (a menu with Fit and preset levels), zoom in and
 * Fit. A narrow bar leaves Fit to the zoom menu, so nothing is clipped.
 */
export function CanvasBar({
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
}) {
  const bar = useRef<HTMLDivElement>(null);
  const sectionsButton = useRef<HTMLButtonElement>(null);
  const zoomButton = useRef<HTMLButtonElement>(null);
  const [width, setWidth] = useState<number | null>(null);
  const [menu, setMenu] = useState<"sections" | "zoom" | null>(null);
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

  return (
    <div ref={bar} className="design-bar canvas-bar">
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
