import type { ReactElement, ReactNode } from "react";

/** Props of {@link DetailRow}. */
export interface DetailRowProps {
  label: string;
  /** The value, one line that shortens before it wraps. */
  value: ReactNode;
  /** Buttons at the end of the row. */
  actions?: ReactNode;
}

/** One fact of a provider's details: its label, its value and the buttons that act on it. */
export function DetailRow({ label, value, actions }: DetailRowProps): ReactElement {
  return (
    <div className="provider-detail-row">
      <span className="provider-detail-label">{label}</span>
      <span className="provider-detail-value">{value}</span>
      <span className="provider-detail-actions">{actions}</span>
    </div>
  );
}
