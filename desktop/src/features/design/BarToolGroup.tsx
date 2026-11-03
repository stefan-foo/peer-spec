import { Icon, IconButton } from "../../components";

import "./design.css";

/** The tools of the design and canvas bars that act on the design under the pointer (REQ-178.1). */
export type BarTool = "select" | "area";

/**
 * The tools of a design or canvas bar as one segmented group (SPEC-024 REQ-178.1, D66): Interact
 * (no tool: the design runs as in a browser), Select and the pointing tool, one of them on. Each
 * names itself and its shortcut in its tooltip. With `unavailable` set, Select and pointing are
 * off with that reason and Interact shows as the one that is on.
 */
export function BarToolGroup({
  activeTool,
  onToggleTool,
  unavailable = null,
  interact = true,
  pointing,
}: {
  /** The tool that is on, or `null` for none (Interact). */
  activeTool: BarTool | null;
  /** Turns `tool` on, or off when it is on. */
  onToggleTool: (tool: BarTool) => void;
  /** Why Select and pointing are off, or `null`. */
  unavailable?: string | null;
  /** Whether the group has Interact; a canvas with no tool on arranges its screens, so it has none. */
  interact?: boolean;
  /** The pointing tool's name and shortcut: "Point or area" on a design, "Area" on a canvas. */
  pointing: { label: string; shortcut: string };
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
      <IconButton
        size="small"
        label="Select"
        shortcut="V"
        icon={<Icon name="select" size={14} />}
        aria-pressed={activeTool === "select" && !off}
        disabled={off}
        unavailable={unavailable}
        onClick={() => {
          onToggleTool("select");
        }}
      />
      <IconButton
        size="small"
        label={pointing.label}
        shortcut={pointing.shortcut}
        icon={<Icon name="area" size={14} />}
        aria-pressed={activeTool === "area" && !off}
        disabled={off}
        unavailable={unavailable}
        onClick={() => {
          onToggleTool("area");
        }}
      />
    </div>
  );
}
