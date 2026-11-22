import type { ReactElement } from "react";

import { useMinuteClock } from "../../components";
import type { ProviderKind } from "../../generated/bindings";
import { type WindowRow, limitsModel } from "./usageModel";
import type { ProviderLimitsState } from "./useProviderLimits";

import "./usage.css";

/** A used share as a thin bar; an unavailable share is an empty track, never a zero fill. */
export function UsageBar({ fraction }: { fraction: number | null }): ReactElement {
  return (
    <span className="usage-bar" data-unavailable={fraction === null} aria-hidden="true">
      <i style={{ width: `${String(Math.round((fraction ?? 0) * 100))}%` }} />
    </span>
  );
}

function WindowLine({ row }: { row: WindowRow }): ReactElement {
  return (
    <li className="usage-window">
      <span className="usage-window-label">{row.label}</span>
      <UsageBar fraction={row.fraction} />
      <span className="usage-window-value" data-unavailable={row.percent === null}>
        {row.percentText}
      </span>
      <span className="usage-window-reset">
        {row.resetText}
        {row.reportedNote !== null && ` · ${row.reportedNote}`}
      </span>
    </li>
  );
}

/**
 * One provider's account limits: the buckets with their windows (used share, bar, local and
 * relative reset), then when they were read and any failure. The popover of the context meter and
 * Settings › Providers show the same rows (SPEC-012 D9). Unknown values read "Unavailable"; a stale
 * snapshot is marked and keeps its last good figures.
 */
export function LimitsView({
  provider,
  state,
}: {
  provider: ProviderKind;
  state: ProviderLimitsState;
}): ReactElement {
  const now = useMinuteClock();
  const model = limitsModel(provider, state.limits, now);
  const notice = state.failure === null ? model.failure : { text: state.failure, tone: "error" };
  const heading = model.buckets.length > 1;
  // Nothing was read yet and a read is running: say so instead of "Unavailable".
  const reading = state.refreshing && (state.limits === null || state.limits.state === "Unread");
  return (
    <div className="usage-limits" data-stale={model.stale}>
      {model.absence !== null && (
        <p className="usage-limits-absence" data-unavailable="true">
          {reading ? "Reading limits…" : model.absence}
        </p>
      )}
      {model.buckets.map((bucket) => (
        <section key={bucket.key} className="usage-bucket">
          {(heading || bucket.statusText !== null) && (
            <header className="usage-bucket-header">
              {heading && <b>{bucket.heading ?? "Limit"}</b>}
              {bucket.statusText !== null && <span className="usage-bucket-status">{bucket.statusText}</span>}
            </header>
          )}
          <ul className="usage-windows">
            {bucket.windows.length === 0 ? (
              <li className="usage-window-none" data-unavailable="true">
                No windows reported
              </li>
            ) : (
              bucket.windows.map((row) => <WindowLine key={row.key} row={row} />)
            )}
          </ul>
          <p className="usage-bucket-footer">
            {[bucket.plan, model.perBucketTime ? bucket.asOf : null]
              .filter((part) => part !== null)
              .join(" · ")}
          </p>
        </section>
      ))}
      {model.freshness !== null && (
        <p className="usage-limits-freshness" data-stale={model.stale}>
          {model.freshness}
        </p>
      )}
      {notice !== null && (
        <p className="usage-limits-notice" data-tone={notice.tone} role="status">
          {notice.text}
        </p>
      )}
    </div>
  );
}
