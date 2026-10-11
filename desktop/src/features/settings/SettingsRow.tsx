import type { ReactElement, ReactNode } from "react";

import { Button, Icon, InfoButton, InlineNotice } from "../../components";
import type { RowStatus } from "./savedChoice";
import { Searchable } from "./Searchable";

/** Props of {@link SettingsRow}. */
export interface SettingsRowProps {
  /** The visible label at the start of the row. */
  label: string;
  /** A short state tag after the label, such as "Not sandboxed". */
  tag?: string | undefined;
  /** Optional explanation behind a small info icon (the row stays concise). */
  info?: { title: string; details: string } | undefined;
  /** The control, at the end of the row. */
  children: ReactNode;
  /** The save status of the row's control; leave out for a row that saves nothing. */
  status?: RowStatus;
  /** Writes the failed choice again; shown as Retry under a failed row. */
  onRetry?: () => void;
}

/** The row status: a spinner while writing, then "Saved". The region stays mounted so it is announced. */
function RowStatusView({ status }: { status: RowStatus }): ReactElement {
  return (
    <span className="settings-row-status" aria-live="polite">
      {status.kind === "writing" && <span className="settings-spinner" aria-hidden="true" />}
      {status.kind === "saved" && (
        <>
          <Icon name="check" size={12} />
          Saved
        </>
      )}
    </span>
  );
}

/**
 * One setting: its label at the start, the control at the end, an info column and a status column
 * of fixed width (so a status appearing never moves the control). A failed write shows its notice
 * and Retry under the row. A row whose label the Settings search does not match is not rendered (`Searchable`).
 */
export function SettingsRow({
  label,
  tag,
  info,
  children,
  status = { kind: "idle" },
  onRetry,
}: SettingsRowProps): ReactElement {
  return (
    <Searchable terms={[label]}>
      <div className="settings-row">
        <span className="settings-row-label">
          {label}
          {tag !== undefined && <span className="settings-tag">{tag}</span>}
        </span>
        <div className="settings-row-control">{children}</div>
        <span className="settings-row-info">
          {info !== undefined && <InfoButton title={info.title} details={info.details} />}
        </span>
        <RowStatusView status={status} />
        {status.kind === "failed" && (
          <div className="settings-row-notice">
            <InlineNotice>{status.message}</InlineNotice>
            {onRetry !== undefined && <Button onClick={onRetry}>Retry</Button>}
          </div>
        )}
      </div>
    </Searchable>
  );
}
