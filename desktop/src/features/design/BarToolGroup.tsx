import { Icon, IconButton } from "../../components";

import "./design.css";

/**
 * The design bar's tool that acts on the design under the pointer (REQ-178.1): Point, which points
 * at an element (its component goes with it) or draws an area.
 */
export type DesignBarTool = "point";

/** The canvas bars' tools (REQ-232.5): Select and Area. */
export type CanvasBarTool = "select" | "area";

/** One tool of a bar's group: its name, shortcut and icon. */
export interface BarToolChoice<T extends string> {
  tool: T;
  label: string;
  shortcut: string;
  icon: "select" | "area";
}

/** The design bar's tool (design §6): Point, V (A and R choose it too). */
export const designTools: readonly BarToolChoice<DesignBarTool>[] = [
  { tool: "point", label: "Point", shortcut: "V", icon: "select" },
];

/** The canvas bars' tools: Select (V) and Area (R). */
export const canvasTools: readonly BarToolChoice<CanvasBarTool>[] = [
  { tool: "select", label: "Select", shortcut: "V", icon: "select" },
  { tool: "area", label: "Area", shortcut: "R", icon: "area" },
];

/**
 * The tools of a design or canvas bar as one segmented group (SPEC-024 REQ-178.1, D66): Interact
 * (no tool: the design runs as in a browser) and the bar's tools, one of them on. Each names
 * itself and its shortcut in its tooltip. With `unavailable` set, the tools are off with that
 * reason and Interact shows as the one that is on.
 */
export function BarToolGroup<T extends string>({
  activeTool,
  onToggleTool,
  unavailable = null,
  interact = true,
  tools,
}: {
  /** The tool that is on, or `null` for none (Interact). */
  activeTool: T | null;
  /** Turns `tool` on, or off when it is on. */
  onToggleTool: (tool: T) => void;
  /** Why the tools are off, or `null`. */
  unavailable?: string | null;
  /** Whether the group has Interact; a canvas with no tool on arranges its screens, so it has none. */
  interact?: boolean;
  tools: readonly BarToolChoice<T>[];
}) {
  const off = unavailable !== null;
  const interacting = activeTool === null || off;
  return (
    <div className="design-tools" role="group" aria-label="Tools">
      {interact && (
        <IconButton
          size="small"
          label="Interact"
          icon={<Icon name="interact" size={14} />}
          aria-pressed={interacting}
          onClick={() => {
            if (activeTool !== null && !off) onToggleTool(activeTool);
          }}
        />
      )}
      {tools.map((choice) => (
        <IconButton
          key={choice.tool}
          size="small"
          label={choice.label}
          shortcut={choice.shortcut}
          icon={<Icon name={choice.icon} size={14} />}
          aria-pressed={activeTool === choice.tool && !off}
          disabled={off}
          unavailable={unavailable}
          onClick={() => {
            onToggleTool(choice.tool);
          }}
        />
      ))}
    </div>
  );
}
