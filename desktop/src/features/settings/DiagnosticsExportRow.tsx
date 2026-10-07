import { type ReactElement, useCallback, useEffect, useRef, useState } from "react";

import { Button, InlineNotice } from "../../components";
import type { DiagnosticsExport } from "../../generated/bindings";
import { exportDiagnostics, revealDiagnosticsExport } from "../../ipc/diagnostics";
import { describeFailure } from "../../ipc/host";
import { PathText } from "./PathText";
import { type RowStatus } from "./savedChoice";
import { SettingsRow } from "./SettingsRow";

const info = {
  title: "About the diagnostics bundle",
  details:
    "Writes one file to the diagnostics folder in the data directory: versions, settings without secrets and redacted application logs. It never includes specifications, discussions or prompts, and exporting starts no agent and makes no network request. Review the file before you share it.",
};

/** What the export row shows. */
type ExportState =
  | { kind: "idle" }
  | { kind: "exporting" }
  | { kind: "done"; bundle: DiagnosticsExport }
  | { kind: "failed"; message: string };

/** Props of {@link DiagnosticsExportRow}; the calls default to the host's commands. */
export interface DiagnosticsExportRowProps {
  exportBundle?: () => Promise<DiagnosticsExport>;
  reveal?: (path: string) => Promise<void>;
}

/**
 * The diagnostics export: one button that asks the core for a redacted bundle, then names the file
 * and offers Show in folder. A failed export keeps its text and a Retry under the row.
 */
export function DiagnosticsExportRow({
  exportBundle = exportDiagnostics,
  reveal = revealDiagnosticsExport,
}: DiagnosticsExportRowProps): ReactElement {
  const [state, setState] = useState<ExportState>({ kind: "idle" });
  const [revealFailure, setRevealFailure] = useState<string | null>(null);
  const mounted = useRef(true);
  const exportButton = useRef<HTMLButtonElement>(null);
  const exporting = state.kind === "exporting";

  useEffect(() => {
    mounted.current = true;
    return () => {
      mounted.current = false;
    };
  }, []);

  const start = useCallback(async () => {
    setRevealFailure(null);
    setState({ kind: "exporting" });
    try {
      const bundle = await exportBundle();
      if (mounted.current) setState({ kind: "done", bundle });
    } catch (error: unknown) {
      if (mounted.current) setState({ kind: "failed", message: describeFailure(error) });
    }
  }, [exportBundle]);

  const show = useCallback(
    async (path: string) => {
      setRevealFailure(null);
      try {
        await reveal(path);
      } catch (error: unknown) {
        if (mounted.current) setRevealFailure(describeFailure(error));
      }
    },
    [reveal],
  );

  const status: RowStatus =
    state.kind === "exporting"
      ? { kind: "writing" }
      : state.kind === "failed"
        ? { kind: "failed", message: state.message }
        : { kind: "idle" };

  return (
    <>
      <SettingsRow
        label="Diagnostics bundle"
        info={info}
        status={status}
        onRetry={() => {
          // Retry leaves with the failure notice; focus moves to the button that stays.
          exportButton.current?.focus();
          void start();
        }}
      >
        {/* aria-disabled, not disabled: focus stays on the button while the export runs. */}
        <Button
          ref={exportButton}
          aria-disabled={exporting}
          onClick={() => {
            if (!exporting) void start();
          }}
        >
          Export diagnostics…
        </Button>
      </SettingsRow>
      {state.kind === "done" && (
        <div className="settings-export-result">
          <PathText path={state.bundle.path} />
          <Button
            onClick={() => {
              void show(state.bundle.path);
            }}
          >
            Show in folder
          </Button>
        </div>
      )}
      {revealFailure !== null && <InlineNotice>{revealFailure}</InlineNotice>}
      {/* One live region, always mounted, so the result is announced. */}
      <div className="settings-status settings-secondary" role="status">
        {exporting && <p>Exporting diagnostics…</p>}
        {state.kind === "done" && <p>Diagnostics exported.</p>}
      </div>
    </>
  );
}
