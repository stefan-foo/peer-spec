import { useCallback, useEffect, useRef, useState } from "react";

import { Button, formatBytes, InlineNotice, ModalDialog } from "../../components";
import type { StorageCategory, StorageUsage } from "../../generated/bindings";
import { describeFailure, failureCode, hasHost } from "../../ipc/host";
import { cancelOperation, newOperationId } from "../../ipc/projects";
import { clearTemporaryStorage, storageUsage } from "../../ipc/storage";
import { DiagnosticsExportRow } from "./DiagnosticsExportRow";
import { IntegrationSwitchRow } from "./IntegrationSwitchRow";
import { LocalHistoryRow } from "./LocalHistoryRow";
import { PathText } from "./PathText";
import { SettingsPage } from "./SettingsPage";
import { SettingsSection } from "./SettingsSection";

const categoryTitles: Readonly<Record<StorageCategory, string>> = {
  AgentRuns: "Agent run files",
  AgentWorkspaces: "Agent workspaces",
  TemporaryFiles: "Provider temporary files",
  SavedHistory: "Saved source and images",
  Database: "Discussions and history",
  Worktrees: "Git worktrees",
  Other: "Settings and other files",
};

const helpText =
  "Sizes are summed file lengths in this app's data directory; actual disk space recovered may differ because of filesystem sharing. Cleanup removes finished-run source copies, scratch files and debug logs, plus idle model and skill discovery and prompt-refinement files. Saved discussions, answers, drafts, proposals, source history, settings and Git worktrees are retained. Old capture copies and debug logs cannot be inspected afterward. Active runs and busy temporary files are skipped. Provider-owned history outside this data directory is not included.";

const diagnosticsInfo = {
  title: "About debug diagnostics",
  details:
    "Save startup logs and prompt copies for new runs. Off by default. Turning it off keeps existing diagnostic files; Clear temporary files removes them. The switch applies to new agent contexts.",
};

/** "1 item", "2 items". */
function countOf(count: number, singular: string, plural: string): string {
  return `${String(count)} ${count === 1 ? singular : plural}`;
}

/** How one storage request ended; a cancellation is not a failure. */
type Outcome<T> = { kind: "done"; value: T } | { kind: "cancelled" } | { kind: "failed" };

/** The Storage pane: the data directory, what uses its space, and explicit cleanup. */
export function StorageSettings({ dataDirectory }: { dataDirectory: string | null }) {
  const [usage, setUsage] = useState<StorageUsage | null>(null);
  // The first measurement starts when the pane opens.
  const [working, setWorking] = useState(hasHost);
  const [failure, setFailure] = useState<string | null>(null);
  const [completion, setCompletion] = useState<string | null>(null);
  const [confirming, setConfirming] = useState(false);
  const operation = useRef<string | null>(null);

  /** Runs one storage request under an identifier Cancel can reach. */
  const run = useCallback(async <T,>(request: (operationId: string) => Promise<T>): Promise<Outcome<T>> => {
    const operationId = newOperationId();
    operation.current = operationId;
    setWorking(true);
    setFailure(null);
    try {
      return { kind: "done", value: await request(operationId) };
    } catch (error: unknown) {
      if (failureCode(error) === "cancelled") {
        return { kind: "cancelled" };
      }
      setFailure(describeFailure(error));
      return { kind: "failed" };
    } finally {
      if (operation.current === operationId) {
        operation.current = null;
      }
      setWorking(false);
    }
  }, []);

  const measure = useCallback(async () => {
    // A cancelled or failed measurement leaves the sizes unmeasured.
    const outcome = await run(storageUsage);
    setUsage(outcome.kind === "done" ? outcome.value : null);
  }, [run]);

  const clear = useCallback(async () => {
    setConfirming(false);
    setCompletion(null);
    const outcome = await run(clearTemporaryStorage);
    if (outcome.kind === "done") {
      setUsage(outcome.value.usage);
      setCompletion(
        `Cleared ${formatBytes(outcome.value.removed_bytes)} from ${countOf(outcome.value.removed_items, "item", "items")}.`,
      );
      return;
    }
    if (outcome.kind === "cancelled") {
      setCompletion("Cleanup was cancelled. Files already removed stay removed.");
    }
    // After a cancelled or failed cleanup, what remains is measured again.
    setUsage(null);
    await measure();
  }, [run, measure]);

  // Leaving the pane stops a running request; the first measurement is started here.
  useEffect(() => {
    if (!hasHost()) {
      return;
    }
    let current = true;
    const operationId = newOperationId();
    operation.current = operationId;
    storageUsage(operationId)
      .then((measured) => {
        if (current) {
          setUsage(measured);
        }
      })
      .catch((error: unknown) => {
        if (current && failureCode(error) !== "cancelled") {
          setFailure(describeFailure(error));
        }
      })
      .finally(() => {
        if (operation.current === operationId) {
          operation.current = null;
        }
        if (current) {
          setWorking(false);
        }
      });
    return () => {
      current = false;
      if (operation.current !== null) {
        void cancelOperation(operation.current);
      }
    };
  }, []);

  const canClear = !working && (usage?.reclaimable_bytes ?? 0) > 0;
  const runs = usage?.rows.find((row) => row.category === "AgentRuns");

  // One live region, always mounted, so a status that appears is announced.
  const statusText = usage === null && working ? "Measuring storage…" : completion;

  return (
    <SettingsPage title="Storage and diagnostics">
      <SettingsSection
        title="Local storage"
        description="What Peer Spec keeps on this computer. Specifications, discussions and history are never cleared."
        info={{ title: "About storage cleanup", details: helpText }}
      >
        {dataDirectory !== null && (
          <dl className="settings-facts">
            <dt>Data directory</dt>
            <dd>
              <PathText path={dataDirectory} />
            </dd>
          </dl>
        )}
        {usage !== null ? (
          <>
            <div className="storage-totals">
              <span className="storage-total">{formatBytes(usage.total_bytes)}</span>
              <span className="settings-secondary">
                {formatBytes(usage.reclaimable_bytes)} available to clear
              </span>
            </div>
            <table className="storage-table">
              <thead>
                <tr>
                  <th scope="col">Category</th>
                  <th scope="col">Size</th>
                  <th scope="col">Available to clear</th>
                </tr>
              </thead>
              <tbody>
                {usage.rows.map((row) => (
                  <tr key={row.category}>
                    <td>{categoryTitles[row.category]}</td>
                    <td className="storage-number">{formatBytes(row.bytes)}</td>
                    <td className="storage-number settings-secondary">
                      {row.removable_items > 0 ? formatBytes(row.reclaimable_bytes) : "Retained"}
                    </td>
                  </tr>
                ))}
              </tbody>
            </table>
            {runs !== undefined && runs.retained_items > 0 && (
              <p className="settings-caption">
                {countOf(
                  runs.retained_items,
                  "active or protected run folder",
                  "active or protected run folders",
                )}{" "}
                retained.
              </p>
            )}
            {usage.temporary_files_busy && (
              <p className="settings-caption">
                Provider temporary files are in use. Refresh after discovery or refinement finishes.
              </p>
            )}
          </>
        ) : null}
        <div className="settings-actions">
          <Button
            aria-disabled={working}
            onClick={() => {
              if (!working) void measure();
            }}
          >
            Refresh
          </Button>
          <span className="settings-spacer" />
          {working && (
            <Button
              title="Stop measuring or clearing"
              onClick={() => {
                if (operation.current !== null) {
                  void cancelOperation(operation.current);
                }
              }}
            >
              Cancel
            </Button>
          )}
          {/* aria-disabled, not disabled: focus stays on the button while a request runs. */}
          <Button
            aria-disabled={!canClear}
            onClick={() => {
              if (canClear) setConfirming(true);
            }}
          >
            Clear temporary files…
          </Button>
        </div>
        <div className="settings-status settings-secondary" role="status">
          {statusText !== null && <p>{statusText}</p>}
        </div>
        {failure !== null && <InlineNotice>{failure}</InlineNotice>}
      </SettingsSection>
      {confirming && (
        <ModalDialog
          title="Clear temporary files?"
          onCancel={() => {
            setConfirming(false);
          }}
          dismissOnOutsidePress
        >
          <div className="dialog-form">
            <p className="dialog-note">
              Remove finished-run working copies, scratch files and debug logs. Those files cannot be
              recovered. Specifications, discussions, answers, drafts, proposals and saved source history stay
              available. Active work is skipped.
            </p>
            <div className="dialog-actions">
              <Button
                onClick={() => {
                  setConfirming(false);
                }}
              >
                Cancel
              </Button>
              <Button
                variant="prominent"
                onClick={() => {
                  void clear();
                }}
              >
                Clear temporary files
              </Button>
            </div>
          </div>
        </ModalDialog>
      )}
      <SettingsSection title="Local history">
        <LocalHistoryRow />
      </SettingsSection>
      <SettingsSection title="Diagnostics" description="Troubleshooting output and a bundle to share.">
        <IntegrationSwitchRow label="Debug diagnostics" field="debug_diagnostics" info={diagnosticsInfo} />
        <DiagnosticsExportRow />
      </SettingsSection>
    </SettingsPage>
  );
}
