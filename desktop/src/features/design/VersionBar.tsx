import { Button } from "../../components";
import { viewingTime } from "./versionHistoryModel";

/**
 * The strip under the design bar while a kept version is shown (SPEC-024 REQ-240.2): when the
 * version was recorded, Back to current and Restore this version. The design is read only meanwhile.
 */
export function VersionBar({
  recordedAt,
  working,
  restoreUnavailable,
  onBack,
  onRestore,
}: {
  /** When the viewed version was recorded; `null` for the oldest kept version. */
  recordedAt: string | null;
  /** A restore is being written. */
  working: boolean;
  /** Why Restore is off (an agent's result waits on this screen, D51), or `null`. */
  restoreUnavailable: string | null;
  onBack: () => void;
  onRestore: () => void;
}) {
  return (
    <div className="version-bar" role="status">
      <span className="version-bar-text">
        {recordedAt === null ? "Viewing the oldest kept version" : `Viewing ${viewingTime(recordedAt, new Date())}`}
      </span>
      <Button size="small" onClick={onBack}>
        Back to current
      </Button>
      <Button
        size="small"
        variant="prominent"
        disabled={restoreUnavailable !== null}
        title={restoreUnavailable ?? undefined}
        aria-disabled={working}
        onClick={working ? undefined : onRestore}
      >
        Restore this version
      </Button>
    </div>
  );
}
