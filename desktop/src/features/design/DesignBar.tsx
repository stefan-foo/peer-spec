import { type ReactNode, type RefObject, useLayoutEffect, useRef, useState } from "react";

import { commandShortcutLabel } from "../../app/appCommands";
import { Icon, IconButton, MenuButton } from "../../components";
import type { DesignViewAccounting } from "../../generated/bindings";
import { currentPlatform, shortcutLabel } from "../../theme/platform";
import { BarToolGroup, type DesignBarTool, designTools } from "./BarToolGroup";
import { BlockedPopover, BlockedRequests, blockedLabel } from "./BlockedRequests";
import { useDesignMode } from "./DesignMode";
import { exportSubmenu } from "./designExportMenu";
import type { DesignSize } from "./designSizes";
import { SizeControl } from "./SizeControl";

export type { DesignBarTool } from "./BarToolGroup";

/** The design bar folds its controls into a menu below this width, in CSS pixels. */
const compactBarBelow = 560;

/** Why Select and pointing are off while a kept version is shown (REQ-240.2). */
const versionViewedReason = "Back to current to select";

/** A control of the bar that may be unavailable, and why. */
export interface BarAction {
  disabled: boolean;
  /** Why it is disabled, shown as its tooltip. */
  unavailable: string | null;
  onClick: () => void;
}

/** The own-change controls of the bar (REQ-180.5, REQ-239.2): Tweaks, and Undo and Redo unless this device is a guest. */
export interface BarEdits {
  tweaks: BarAction & { open: boolean };
  /** `null` on a guest's device, which has no Undo or Redo (D60). */
  undo: BarAction | null;
  redo: BarAction | null;
}

/**
 * The design bar (SPEC-024 REQ-178.1, D66): the tools Interact and Point (an element with its
 * component, or an area, SPEC-034 D8) as one group at its start (only who may start discussions has them,
 * REQ-178.5), a separator, then Tweaks, Undo and Redo, the Applied chip while the agent's applied
 * edits can be reverted (`applied`, SPEC-034 D6), and, at its end, the size control, full screen
 * and the blocked-requests shield (drawn only while something was blocked). Export is in the Design
 * menu of the document bar, which full screen hides; there the floating bar's "…" menu offers the
 * same Export submenu. A bar too narrow for every control folds the blocked requests and full
 * screen into a menu, so nothing is clipped. In full screen the same controls float over the
 * design (`floating`) and never fold.
 */
export function DesignBar({
  floating,
  canComment,
  toolsDisabled,
  activeTool,
  onToggleTool,
  size,
  scale,
  onSizeChange,
  fullScreen,
  onToggleFullScreen,
  accounting,
  edits,
  tweaksAnchor,
  applied,
}: {
  floating: boolean;
  canComment: boolean;
  /** The tools are off while a kept version is shown (REQ-240.2). */
  toolsDisabled: boolean;
  /** The tool that is on, or `null` for none (view only). */
  activeTool: DesignBarTool | null;
  /** Turns `tool` on, or off when it is on. */
  onToggleTool: (tool: DesignBarTool) => void;
  size: DesignSize;
  scale: number;
  onSizeChange: (size: DesignSize) => void;
  fullScreen: boolean;
  onToggleFullScreen: () => void;
  accounting: DesignViewAccounting | null;
  edits: BarEdits;
  /** Where the Tweaks popover is anchored: around the Tweaks button. */
  tweaksAnchor: RefObject<HTMLSpanElement | null>;
  /** The Applied chip, or `null` when nothing applied can be reverted. */
  applied: ReactNode;
}) {
  const bar = useRef<HTMLDivElement>(null);
  const moreAnchor = useRef<HTMLSpanElement>(null);
  const [width, setWidth] = useState<number | null>(null);
  const [moreOpen, setMoreOpen] = useState(false);
  const [blockedOpen, setBlockedOpen] = useState(false);
  const { designExport } = useDesignMode();
  useLayoutEffect(() => {
    const element = bar.current;
    if (floating || element === null) return;
    const measure = () => {
      setWidth(element.getBoundingClientRect().width);
    };
    measure();
    const observer = new ResizeObserver(measure);
    observer.observe(element);
    return () => {
      observer.disconnect();
    };
  }, [floating]);

  const compact = !floating && width !== null && width < compactBarBelow;
  const hasBlocked = accounting !== null && accounting.blocked_count > 0;
  const fullScreenLabel = fullScreen ? "Exit full screen" : "Full screen";
  const { tweaks, undo, redo } = edits;
  const tools = (
    <>
      {canComment && (
        <>
          <BarToolGroup
            activeTool={activeTool}
            onToggleTool={onToggleTool}
            unavailable={toolsDisabled ? versionViewedReason : null}
            tools={designTools}
          />
          <span className="design-bar-separator" role="separator" aria-orientation="vertical" />
        </>
      )}
      <span ref={tweaksAnchor} className="design-bar-anchor">
        <IconButton
          size="small"
          label="Tweaks"
          icon={<Icon name="tweaks" size={14} />}
          aria-pressed={tweaks.open}
          aria-haspopup="dialog"
          disabled={tweaks.disabled}
          unavailable={tweaks.unavailable}
          onClick={tweaks.onClick}
        />
      </span>
      {undo !== null && (
        <IconButton
          size="small"
          label="Undo"
          shortcut={shortcutLabel({ key: "z" }, currentPlatform)}
          icon={<Icon name="undo" size={14} />}
          disabled={undo.disabled}
          unavailable={undo.unavailable}
          onClick={undo.onClick}
        />
      )}
      {redo !== null && (
        <IconButton
          size="small"
          label="Redo"
          shortcut={shortcutLabel({ key: "z", shift: true }, currentPlatform)}
          icon={<Icon name="redo" size={14} />}
          disabled={redo.disabled}
          unavailable={redo.unavailable}
          onClick={redo.onClick}
        />
      )}
      {applied}
    </>
  );
  const controls = compact ? (
    <>
      <SizeControl size={size} scale={scale} compact onChange={onSizeChange} />
      <span ref={moreAnchor} className="design-bar-more">
        <MenuButton
          label="More design controls"
          icon={<Icon name="more" size={14} />}
          variant="toolbar"
          size="small"
          open={moreOpen}
          onOpenChange={setMoreOpen}
          actions={[
            ...(accounting !== null && hasBlocked
              ? [
                  {
                    label: `${blockedLabel(accounting)}…`,
                    onSelect: () => {
                      setBlockedOpen(true);
                    },
                  },
                ]
              : []),
            {
              label: fullScreenLabel,
              shortcut: commandShortcutLabel("toggle_design_full_screen"),
              onSelect: onToggleFullScreen,
            },
          ]}
        />
      </span>
      {blockedOpen && accounting !== null && (
        <BlockedPopover
          accounting={accounting}
          anchor={moreAnchor}
          onClose={() => {
            setBlockedOpen(false);
          }}
        />
      )}
    </>
  ) : (
    <>
      <SizeControl size={size} scale={scale} onChange={onSizeChange} />
      <IconButton
        size="small"
        label={fullScreenLabel}
        shortcut={commandShortcutLabel("toggle_design_full_screen")}
        icon={<Icon name={fullScreen ? "collapse" : "expand"} size={14} />}
        onClick={onToggleFullScreen}
      />
      <BlockedRequests accounting={accounting} />
    </>
  );

  if (floating) {
    return (
      <div className="design-floating-bar">
        {tools}
        {controls}
        {designExport !== null && (
          <MenuButton
            label="More design controls"
            icon={<Icon name="more" size={14} />}
            variant="toolbar"
            size="small"
            open={moreOpen}
            onOpenChange={setMoreOpen}
            actions={[exportSubmenu(designExport)]}
          />
        )}
      </div>
    );
  }
  return (
    <div ref={bar} className="design-bar">
      {tools}
      <div className="design-bar-end">{controls}</div>
    </div>
  );
}
