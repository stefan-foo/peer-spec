import type { ReactElement, ReactNode } from "react";

import { Button, Icon, InfoButton, InlineNotice } from "../../components";
import type { RowStatus } from "./savedChoice";
import { Searchable } from "./Searchable";

/** Props of {@link SettingsRow}. */
export interface SettingsRowProps {
  /** The visible label at the start of the row. */
  label: string;
  /** A short form description below the label, when the setting needs one. */
  description?: string | undefined;
  /** Model defaults share one table; ordinary preferences are standalone form rows. */
  layout?: "form" | "table";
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
 * One setting: its label at the start with its info icon and save status after it, and the control
 * flush with the end of the row, so a status appearing never moves the control. A failed write
 * shows its notice and Retry under the row. A row whose label the Settings search does not match is not rendered (`Searchable`).
 */
export function SettingsRow({
  label,
  description,
  layout = "form",
  tag,
  info,
  children,
  status = { kind: "idle" },
  onRetry,
}: SettingsRowProps): ReactElement {
  return (
    <Searchable terms={[label]}>
      <div className="settings-row" role={layout === "table" ? "row" : undefined}>
        <div className="settings-row-heading" role={layout === "table" ? "cell" : undefined}>
          <span className="settings-row-label">
            {label}
            {tag !== undefined && <span className="settings-tag">{tag}</span>}
            {description !== undefined && <span className="settings-row-description">{description}</span>}
          </span>
          {info !== undefined && <InfoButton title={info.title} details={info.details} />}
          <RowStatusView status={status} />
        </div>
        <div className="settings-row-control" role={layout === "table" ? "cell" : undefined}>
          {children}
        </div>
        {status.kind === "failed" && (
          <div className="settings-row-notice" role={layout === "table" ? "cell" : undefined}>
            <InlineNotice>{status.message}</InlineNotice>
            {onRetry !== undefined && <Button onClick={onRetry}>Retry</Button>}
          </div>
        )}
      </div>
    </Searchable>
  );
}
