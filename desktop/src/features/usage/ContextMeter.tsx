import {
  type CSSProperties,
  type ReactElement,
  type RefObject,
  memo,
  useCallback,
  useEffect,
  useId,
  useRef,
  useState,
} from "react";
import { createPortal } from "react-dom";

import { Icon, IconButton, useFocusAfterBusy, useMinuteClock } from "../../components";
import { useAnchoredOverlay, useDismissOnOutsidePress } from "../../components/anchoredOverlay";
import type { ProviderKind } from "../../generated/bindings";
import { LimitsView, UsageBar } from "./LimitsView";
import {
  type ContextReading,
  type CostReading,
  contextReading,
  costNotReportedText,
  limitsModel,
} from "./usageModel";
import { useContextUsage } from "./useContextUsage";
import { useProviderLimits } from "./useProviderLimits";

import "./usage.css";

/** A small pie of the used share. An unavailable share is an empty outline, never a zero fill. */
export function UsagePie({ reading }: { reading: ContextReading }): ReactElement {
  return (
    <span
      className="usage-pie"
      data-state={reading.fraction === null ? "unavailable" : "reported"}
      data-over={reading.percent !== null && reading.percent > 100}
      data-approximate={reading.approximate}
      style={
        reading.fraction === null
          ? undefined
          : ({ "--usage-fill": `${String(reading.fraction * 100)}%` } as CSSProperties)
      }
      aria-hidden="true"
    />
  );
}

/** The cost section of the popover: every reported figure in full. */
function CostSection({ cost, shared }: { cost: CostReading; shared: boolean }): ReactElement {
  const rows: readonly [string, string][] = [
    [shared ? "Shared session" : "This session", cost.session],
    ["This discussion", cost.discussion],
    [`All ${cost.providerName} sessions`, cost.provider],
  ];
  return (
    <section className="usage-cost" aria-label="Reported cost">
      <header className="usage-limits-header">
        <b>Reported cost</b>
        <span className="usage-muted">{cost.providerName}</span>
      </header>
      <dl className="usage-cost-rows">
        {rows.map(([label, value]) => (
          <div key={label} className="usage-cost-row">
            <dt>{label}</dt>
            <dd data-unavailable={value === costNotReportedText}>{value}</dd>
          </div>
        ))}
      </dl>
    </section>
  );
}

/** The popover of the context meter: the context reading, the reported cost and the account limits. */
function UsagePopover({
  reading,
  provider,
  popover,
}: {
  reading: ContextReading;
  provider: ProviderKind | null;
  popover: RefObject<HTMLDivElement | null>;
}): ReactElement {
  // Opening the popover refreshes the limits once; closing it ends a refresh it started.
  const limits = useProviderLimits(provider, true);
  const now = useMinuteClock();
  const model = provider === null ? null : limitsModel(provider, limits.limits, now);
  const titleId = useId();
  const refreshing = limits.refreshing;
  // Refresh limits is disabled while it reads; focus returns to it (or the card) afterwards.
  useFocusAfterBusy(refreshing);
  return (
    <div
      ref={popover}
      className="usage-popover"
      role="dialog"
      aria-labelledby={titleId}
      data-tauri-drag-region="false"
      tabIndex={-1}
    >
      <h2 id={titleId} className="usage-visually-hidden">
        Context and usage
      </h2>
      <section className="usage-context" aria-label={reading.heading}>
        <div className="usage-context-row">
          <b>{reading.heading}</b>
          <UsageBar fraction={reading.fraction} />
          <span className="usage-window-value" data-unavailable={reading.percent === null}>
            {reading.percentText}
          </span>
        </div>
        <div className="usage-context-sub">
          <span className="usage-muted" data-unavailable={reading.tokensText === null}>
            {reading.tokensText ?? reading.unavailableReason}
          </span>
        </div>
        {reading.tokensText !== null && reading.unavailableReason !== null && (
          <p className="usage-muted" data-unavailable="true">
            {reading.unavailableReason}
          </p>
        )}
        {reading.model !== null && reading.reportedAt !== null && (
          <p className="usage-muted">
            {reading.model} · reported {reading.reportedAt}
            {reading.historical && " · an earlier model than the one selected"}
          </p>
        )}
      </section>
      {reading.cost !== null && <CostSection cost={reading.cost} shared={reading.heading !== "Context"} />}
      <section className="usage-limits-section" aria-label="Account limits">
        <header className="usage-limits-header">
          <b>Account limits</b>
          {model !== null && <span className="usage-muted">{model.providerName}</span>}
          <span className="usage-spacer" />
          {model !== null && (
            <IconButton
              size="small"
              label={
                model.refreshUnavailable !== null
                  ? `Refresh limits: ${model.refreshUnavailable}`
                  : refreshing
                    ? "Refreshing limits"
                    : "Refresh limits"
              }
              icon={
                refreshing ? (
                  <span className="usage-spinner" aria-hidden="true" />
                ) : (
                  <Icon name="refresh" size={14} />
                )
              }
              disabled={!model.canRefresh || refreshing}
              onClick={limits.refresh}
            />
          )}
        </header>
        {provider === null ? (
          <p className="usage-limits-absence" data-unavailable="true">
            Unavailable until a model is chosen
          </p>
        ) : (
          <LimitsView provider={provider} state={limits} />
        )}
      </section>
    </div>
  );
}

/** Whether two lists of run identifiers are the same. */
function sameRuns(a: readonly string[], b: readonly string[]): boolean {
  return a.length === b.length && a.every((id, index) => id === b[index]);
}

/**
 * The context meter (SPEC-015 REQ-095, SPEC-012 D9): a small pie beside the model chip showing how
 * full the discussion's agent context is, and the popover it opens. The reading is the core's
 * `context_usage`; in One session it is the shared session's. Opening the popover is the one
 * thing that refreshes the account limits; the pie alone reads stored reports and starts nothing.
 * `runIds` are the runs whose notices can change the reading; `fallbackProvider` names the provider
 * of the limits while no run reported (the discussion's selected model).
 */
export const ContextMeter = memo(
  function ContextMeter({
    conversationId,
    runIds,
    fallbackProvider,
    align = "end",
  }: {
    conversationId: string | null;
    runIds: readonly string[];
    fallbackProvider: ProviderKind | null;
    align?: "start" | "end";
  }): ReactElement {
    const { usage } = useContextUsage(conversationId, runIds);
    const now = useMinuteClock();
    const reading = contextReading(usage, now);
    const [open, setOpen] = useState(false);
    const button = useRef<HTMLButtonElement>(null);
    const popover = useRef<HTMLDivElement>(null);
    const close = useCallback(() => {
      setOpen(false);
    }, []);
    useDismissOnOutsidePress(open, popover, button, close);
    useAnchoredOverlay(open, popover, button, align, 8);
    // Focus only follows an explicit open action, never a data update.
    useEffect(() => {
      if (open) popover.current?.focus();
    }, [open]);
    return (
      <span
        className="usage-meter"
        onKeyDown={(event) => {
          if (event.key === "Escape" && open && !event.defaultPrevented) {
            event.preventDefault();
            event.stopPropagation();
            close();
            button.current?.focus();
          }
        }}
      >
        <button
          ref={button}
          type="button"
          className="usage-meter-button"
          aria-haspopup="dialog"
          aria-expanded={open}
          aria-label={reading.label}
          title={`${reading.tooltip} · click for usage`}
          onClick={() => {
            setOpen((shown) => !shown);
          }}
        >
          <UsagePie reading={reading} />
          {reading.cost?.badge != null && <span className="usage-meter-cost">{reading.cost.badge}</span>}
        </button>
        {open &&
          // A portal: an ancestor with a transform (the floating comment composer) would otherwise
          // become the containing block of the fixed popover and shift it.
          createPortal(
            <UsagePopover
              reading={reading}
              provider={usage?.provider ?? fallbackProvider}
              popover={popover}
            />,
            document.body,
          )}
      </span>
    );
  },
  (before, after) =>
    before.conversationId === after.conversationId &&
    before.fallbackProvider === after.fallbackProvider &&
    before.align === after.align &&
    sameRuns(before.runIds, after.runIds),
);
