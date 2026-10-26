import { useRef, useState } from "react";

import { Button, Icon, IconButton, type MenuAction, MenuPopup } from "../../components";
import type { BarTool } from "../design/DesignBar";
import { type DesignSize, deviceGroups, deviceSize } from "../design/designSizes";
import { SizeControl } from "../design/SizeControl";
import type { DesignScreen } from "./canvasModel";

/**
 * Select and Area of the canvas bar (SPEC-024 REQ-178.1 on a canvas, REQ-232.5): the tools that
 * pick places on the screens. Only who may start discussions has them (REQ-178.5).
 */
export function CanvasToolButtons({
  activeTool,
  onToggleTool,
}: {
  activeTool: BarTool | null;
  onToggleTool: (tool: BarTool) => void;
}) {
  return (
    <>
      <IconButton
        size="small"
        label="Select"
        shortcut="V"
        icon={<Icon name="select" size={14} />}
        aria-pressed={activeTool === "select"}
        onClick={() => {
          onToggleTool("select");
        }}
      />
      <IconButton
        size="small"
        label="Area"
        shortcut="R"
        icon={<Icon name="area" size={14} />}
        aria-pressed={activeTool === "area"}
        onClick={() => {
          onToggleTool("area");
        }}
      />
    </>
  );
}

/** The size control's value for a screen of `width` × `height`: a named device of that size, or the size itself. */
function sizeOf(width: number, height: number): DesignSize {
  const device = deviceGroups
    .flatMap((group) => group.devices)
    .find((candidate) => candidate.width === width && candidate.height === height);
  return device === undefined ? { kind: "fixed", name: null, width, height } : deviceSize(device);
}

/**
 * The design bar of an open screen (SPEC-024 REQ-232.4, design §20): "‹ Canvas" with the screen's
 * name and file at its start, then Select and Area, and at its end the state menu (the states the
 * canvas names for the file, and Default) and the size control. A size other than the node's
 * shows Save size to canvas, which writes it as an arrangement (off with its reason where
 * arranging is). Fit width goes back to the node's own size.
 */
export function CanvasFocusBar({
  screen,
  node,
  states,
  tools,
  onBack,
  onState,
  onSize,
  saveSize,
}: {
  /** The open screen as shown, with the chosen state and size. */
  screen: DesignScreen;
  /** The open screen as the canvas file has it. */
  node: DesignScreen;
  states: readonly string[];
  /** Select and Area, or `null` for who may not start discussions. */
  tools: { activeTool: BarTool | null; onToggleTool: (tool: BarTool) => void } | null;
  onBack: () => void;
  /** Shows the screen in `state` ("" for Default). */
  onState: (state: string) => void;
  /** Shows the screen at a size, or at the node's own (`null`). */
  onSize: (size: { width: number; height: number } | null) => void;
  saveSize: { disabled: boolean; unavailable: string | null; onClick: () => void };
}) {
  const stateButton = useRef<HTMLButtonElement>(null);
  const [stateOpen, setStateOpen] = useState(false);
  const width = Math.round(screen.box.width);
  const height = Math.round(screen.box.height);
  const resized = width !== Math.round(node.box.width) || height !== Math.round(node.box.height);
  const stateActions: MenuAction[] = [
    {
      label: "Default",
      checked: screen.state === null,
      onSelect: () => {
        onState("");
      },
    },
    ...states.map((state, index): MenuAction => ({
      label: state,
      separated: index === 0,
      checked: screen.state === state,
      onSelect: () => {
        onState(state);
      },
    })),
  ];
  return (
    <div className="design-bar canvas-bar canvas-focus-bar">
      <button
        type="button"
        className="design-bar-text-button canvas-focus-back"
        title="Back to the canvas (Esc)"
        onClick={onBack}
      >
        <Icon name="back" size={12} />
        <span>Canvas</span>
      </button>
      <span className="canvas-focus-title" title={screen.file}>
        <span className="canvas-focus-name">{screen.name}</span>
        <span className="canvas-focus-file">{screen.file}</span>
      </span>
      {tools !== null && (
        <CanvasToolButtons activeTool={tools.activeTool} onToggleTool={tools.onToggleTool} />
      )}
      <div className="design-bar-end">
        {states.length > 0 && (
          <button
            ref={stateButton}
            type="button"
            className="design-bar-text-button"
            aria-haspopup="menu"
            aria-expanded={stateOpen}
            aria-label={`State: ${screen.state ?? "Default"}`}
            onClick={() => {
              setStateOpen((open) => !open);
            }}
          >
            <span>{screen.state ?? "Default"}</span>
            <Icon name="menu" size={12} />
          </button>
        )}
        <SizeControl
          size={sizeOf(width, height)}
          scale={1}
          onChange={(size) => {
            onSize(size.kind === "fit" ? null : { width: size.width, height: size.height });
          }}
        />
        {resized && (
          <Button
            size="small"
            disabled={saveSize.disabled}
            title={saveSize.unavailable ?? undefined}
            onClick={saveSize.onClick}
          >
            Save size to canvas
          </Button>
        )}
      </div>
      {stateOpen && (
        <MenuPopup
          label="State"
          actions={stateActions}
          anchor={stateButton}
          align="end"
          onDismiss={() => {
            setStateOpen(false);
          }}
          onCloseAll={() => {
            setStateOpen(false);
            stateButton.current?.focus();
          }}
        />
      )}
    </div>
  );
}
