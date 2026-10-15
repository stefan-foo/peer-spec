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
  /**
   * `compact` for a transcript or run area, where the surrounding row already says what failed: a
   * single tinted line, the title running into the message.
   */
  density?: "regular" | "compact";
  /** A small control (for example a borderless button) shown at the end of the notice. */
  action?: ReactNode;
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
  density = "regular",
  action,
}: InlineNoticeProps): ReactElement {
  const compact = density === "compact";
  return (
    <div
      className="ps-notice"
      data-severity={severity}
      data-density={density}
      role={severity === "error" ? "alert" : "status"}
    >
      <span className="ps-notice-icon">
        <Icon name={severityIcons[severity]} size={compact ? 13 : 16} filled />
      </span>
      <div className="ps-notice-body">
        <span className="ps-notice-prefix">{severityNames[severity]}: </span>
        {title === undefined ? null : <div className="ps-notice-title">{title}</div>}
        <div className="ps-notice-message">{children}</div>
      </div>
      {action === undefined ? null : <span className="ps-notice-action">{action}</span>}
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
