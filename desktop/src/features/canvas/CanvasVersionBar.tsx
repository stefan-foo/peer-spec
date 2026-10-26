import { Button } from "../../components";
import { viewingTime } from "../design/versionHistoryModel";

/**
 * The strip under the canvas bar while a kept version of the canvas is chosen in Version history
 * (SPEC-024 REQ-240): which version, Cancel and Restore this version. The canvas keeps showing the
 * current arrangement (a canvas version is not drawn), so the strip asks rather than says
 * "Viewing".
 */
export function CanvasVersionBar({
  recordedAt,
  working,
  onCancel,
  onRestore,
}: {
  /** When the chosen version was recorded; `null` for the oldest kept version. */
  recordedAt: string | null;
  working: boolean;
  onCancel: () => void;
  onRestore: () => void;
}) {
  return (
    <div className="version-bar" role="status">
      <span className="version-bar-text">
        {recordedAt === null
          ? "Restore the oldest kept version?"
          : `Restore the version from ${viewingTime(recordedAt, new Date())}?`}
      </span>
      <Button size="small" onClick={onCancel}>
        Cancel
      </Button>
      <Button
        size="small"
        variant="prominent"
        aria-disabled={working}
        onClick={working ? undefined : onRestore}
      >
        Restore this version
      </Button>
    </div>
  );
}
