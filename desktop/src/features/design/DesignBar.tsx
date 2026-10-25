import { useLayoutEffect, useRef, useState } from "react";

import { commandShortcutLabel } from "../../app/appCommands";
import { Icon, IconButton, MenuButton } from "../../components";
import type { DesignViewAccounting } from "../../generated/bindings";
import { BlockedPopover, BlockedRequests, blockedLabel } from "./BlockedRequests";
import type { DesignSize } from "./designSizes";
import { SizeControl } from "./SizeControl";

/** The design bar folds its controls into a menu below this width, in CSS pixels. */
const compactBarBelow = 470;

/**
 * The design bar (SPEC-024 REQ-178.1, D66): the tools at its start (only who may start discussions
 * has them, REQ-178.5) and, at its end, the size control, full screen and the blocked-requests
 * shield. A bar too narrow for every control folds the blocked requests and full screen into a
 * menu and drops a device's name, so nothing is clipped. In full screen the same controls float
 * over the design (`floating`) and never fold.
 */
export function DesignBar({
  floating,
  canComment,
  toolsDisabled,
  selecting,
  onToggleSelect,
  size,
  scale,
  onSizeChange,
  fullScreen,
  onToggleFullScreen,
  accounting,
}: {
  floating: boolean;
  canComment: boolean;
  /** The tools are off while a kept version is shown (REQ-240.2). */
  toolsDisabled: boolean;
  /** Select is the active tool. */
  selecting: boolean;
  onToggleSelect: () => void;
  size: DesignSize;
  scale: number;
  onSizeChange: (size: DesignSize) => void;
  fullScreen: boolean;
  onToggleFullScreen: () => void;
  accounting: DesignViewAccounting | null;
}) {
  const bar = useRef<HTMLDivElement>(null);
  const moreAnchor = useRef<HTMLSpanElement>(null);
  const [width, setWidth] = useState<number | null>(null);
  const [moreOpen, setMoreOpen] = useState(false);
  const [blockedOpen, setBlockedOpen] = useState(false);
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
  const tools = canComment ? (
    <IconButton
      size="small"
      label="Select"
      shortcut="V"
      icon={<Icon name="select" size={14} />}
      aria-pressed={selecting && !toolsDisabled}
      disabled={toolsDisabled}
      onClick={onToggleSelect}
    />
  ) : null;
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
