import type { ReactElement, ReactNode } from "react";

import { Icon, type IconName } from "./icons/Icon";

import "./InlineNotice.css";

/** Failed actions, cautions and retained informational diagnostics. */
export type NoticeSeverity = "error" | "warning" | "information";

/** Props of {@link InlineNotice}. */
export interface InlineNoticeProps {
  severity?: NoticeSeverity;
  /** A short headline in semibold, for example "Couldn't open specification". */
  title?: string;
  /** The full message; it stays selectable and fully wrapped. */
  children: ReactNode;
  /** When given, shows a dismiss button that calls it. */
  onDismiss?: () => void;
}

const severityIcons: Readonly<Record<NoticeSeverity, IconName>> = {
  error: "error",
  warning: "warning",
  information: "information",
};

const severityNames: Readonly<Record<NoticeSeverity, string>> = {
  error: "Error",
  warning: "Warning",
  information: "Information",
};

/**
 * Nonmodal feedback shown inline. Severity is conveyed by an icon, a color and a spoken prefix,
 * never color alone. Errors are announced immediately (alert); warnings and information are polite
 * status updates. Defaults to the error severity, like the native notice.
 */
export function InlineNotice({
  severity = "error",
  title,
  children,
  onDismiss,
}: InlineNoticeProps): ReactElement {
  return (
    <div className="ps-notice" data-severity={severity} role={severity === "error" ? "alert" : "status"}>
      <span className="ps-notice-icon">
        <Icon name={severityIcons[severity]} filled />
      </span>
      <div className="ps-notice-body">
        <span className="ps-notice-prefix">{severityNames[severity]}: </span>
        {title === undefined ? null : <div className="ps-notice-title">{title}</div>}
        <div className="ps-notice-message">{children}</div>
      </div>
      {onDismiss === undefined ? null : (
        <button
          type="button"
          className="ps-notice-dismiss"
          aria-label="Dismiss"
          title="Dismiss"
          onClick={onDismiss}
        >
          <Icon name="close" size={12} />
        </button>
      )}
    </div>
  );
}
