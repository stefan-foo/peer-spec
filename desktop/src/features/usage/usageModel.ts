import type {
  ContextUsage,
  CostTotal,
  LimitBucket,
  LimitWindow,
  LimitsFailure,
  NonSubscriptionAuth,
  ProviderKind,
  ProviderLimits,
  UsageGap,
} from "../../generated/bindings";
import { capitalize } from "../../components/capitalize";
import { shortDate } from "../../components/localTime";
import { providerNames } from "../settings/providerState";

/**
 * What the context meter and the account limits show (SPEC-012 D9, SPEC-015 REQ-095), derived from
 * the core's readings alone. A figure the provider did not report is unavailable: it is never
 * drawn as zero, estimated, or filled in from a model table. Time passing never edits a figure;
 * the interface only compares its clock with the core's `fresh_until` and the windows' `resets_at`.
 */

/** The word for a figure that is not reported. */
export const unavailableText = "Unavailable";

const clock = new Intl.DateTimeFormat(undefined, { hour: "numeric", minute: "2-digit" });
const weekday = new Intl.DateTimeFormat(undefined, { weekday: "short" });
const dayMilliseconds = 24 * 60 * 60_000;

/** The local time of an instant for people: "10:42" today, "Mon 09:00" within a week, else "3 Oct 09:00". */
export function localInstant(instant: Date, now: Date): string {
  const time = clock.format(instant);
  const days = Math.round(
    (new Date(instant.getFullYear(), instant.getMonth(), instant.getDate()).getTime() -
      new Date(now.getFullYear(), now.getMonth(), now.getDate()).getTime()) /
      dayMilliseconds,
  );
  if (days === 0) return time;
  if (days > 0 && days < 7) return `${weekday.format(instant)} ${time}`;
  return `${shortDate(instant, now)} ${time}`;
}

/** A token count in words people scan: 950, 4.2k, 65k, 1.2M. */
export function formatTokens(count: number): string {
  if (count < 1000) return String(count);
  if (count < 999_500) {
    const thousands = count / 1000;
    return `${thousands < 10 ? String(Math.round(thousands * 10) / 10) : String(Math.round(thousands))}k`;
  }
  return `${String(Math.round(count / 100_000) / 10)}M`;
}

/** The one wording of every context reading that is absent rather than faulty. */
const notReportedText = "Not reported";

/** The text of an unavailable reading, by the core's reason. */
const gapText: Readonly<Record<UsageGap, string>> = {
  ProviderDoesNotReport: notReportedText,
  WindowUnknown: notReportedText,
  NoRunYet: notReportedText,
  // A report that arrived but could not be read is a fault, not an absence, so it keeps its own words.
  InvalidReport: "The last report could not be read",
};

/** The context reading as the pie and its popover show it. */
export interface ContextReading {
  /** "Context", or "Shared session" while the discussion continues in One session. */
  heading: string;
  /** Rounded used share of the window; may exceed 100. `null` is unavailable. */
  percent: number | null;
  /** The share to draw, clamped to 0 to 1; `null` draws no fill. */
  fraction: number | null;
  /** The figure is derived from reported counters (Claude Code). */
  approximate: boolean;
  /** "24%", "About 24%", or "Unavailable". */
  percentText: string;
  /** "65k of 272k tokens", "65k tokens, window unknown"; `null` when no footprint was reported. */
  tokensText: string | null;
  /** Why there is no percentage; `null` with one. */
  unavailableReason: string | null;
  /** The model that reported, as the provider names it. */
  model: string | null;
  /** When the core received the report, local ("10:42"). */
  reportedAt: string | null;
  /** The discussion's model changed after the report. */
  historical: boolean;
  /** The pie's accessible name: the whole reading in a sentence. */
  label: string;
  /** The pie's tooltip. */
  tooltip: string;
  /** What the provider reported the context cost; `null` when it does not report cost. */
  cost: CostReading | null;
}

/**
 * Provider-reported cost beside the meter (the core's cost ledger): never a remaining balance, an
 * account charge or an estimate. A figure with nothing reported yet says so rather than zero.
 */
export interface CostReading {
  /** "Claude Code", "OpenCode". */
  providerName: string;
  /** The session's cost rounded to cents ("$1.27"); `null` while the session reported none. */
  badge: string | null;
  /** The figures in full, as reported ("$0.0824451"), or "Not reported yet". */
  session: string;
  discussion: string;
  provider: string;
}

/** The text of a cost with nothing reported yet. */
export const costNotReportedText = "Not reported yet";

/** `Intl.NumberFormat` formats a decimal string exactly; the ES2022 typings accept only numbers. */
interface DecimalFormat {
  format(value: string): string;
}

/** A currency format with at least cents. The narrow symbol, so English locales outside the US read "$" rather than "US$". */
function currencyFormat(currency: string, maximumFractionDigits: number): Intl.NumberFormat & DecimalFormat {
  return new Intl.NumberFormat(undefined, {
    style: "currency",
    currencyDisplay: "narrowSymbol",
    currency,
    minimumFractionDigits: 2,
    maximumFractionDigits,
  }) as unknown as Intl.NumberFormat & DecimalFormat;
}

/** "$1.27", or "<$0.01" for a positive cost below a cent, per currency, joined with " + ". */
export function roundedCostText(totals: readonly CostTotal[]): string | null {
  if (totals.length === 0) return null;
  return totals
    .map(({ currency, amount }) => {
      const format = currencyFormat(currency, 2);
      const value = Number(amount);
      return value > 0 && value < 0.005 ? `<${format.format(0.01)}` : format.format(value);
    })
    .join(" + ");
}

/** Every reported digit ("$0.0824451"), per currency, joined with " + "; "Not reported yet" when empty. */
export function fullCostText(totals: readonly CostTotal[]): string {
  if (totals.length === 0) return costNotReportedText;
  return totals.map(({ currency, amount }) => currencyFormat(currency, 20).format(amount)).join(" + ");
}

/** The cost reading of `usage`; `null` when its provider does not report cost. */
function costReading(usage: ContextUsage): CostReading | null {
  if (usage.cost === null || usage.provider === null) return null;
  return {
    providerName: providerNames[usage.provider],
    badge: roundedCostText(usage.cost.session),
    session: fullCostText(usage.cost.session),
    discussion: fullCostText(usage.cost.discussion),
    provider: fullCostText(usage.cost.provider),
  };
}

/** The reading of `usage`; `null` (not read yet) reads as unavailable. */
export function contextReading(usage: ContextUsage | null, now: Date): ContextReading {
  const heading = usage?.scope !== undefined && usage.scope !== "Personal" ? "Shared session" : "Context";
  if (usage === null) return unavailableReading(heading, notReportedText);
  if (usage.state === "NoContext") return unavailableReading(heading, notReportedText);
  if (usage.state === "NotReportedYet" || usage.state === "Unreadable") {
    return { ...unavailableReading(heading, gapText[usage.gap ?? "NoRunYet"]), cost: costReading(usage) };
  }
  const observation = usage.state.Reported;
  const approximate = observation.approximate;
  const percent = usage.percent_used;
  const window = observation.window_tokens;
  const footprint = formatTokens(observation.footprint_tokens);
  const tokensText =
    window === null
      ? `${approximate ? "About " : ""}${footprint} tokens, window unknown`
      : `${approximate ? "About " : ""}${footprint} of ${formatTokens(window)} tokens`;
  const percentText =
    percent === null ? unavailableText : `${approximate ? "About " : ""}${String(percent)}%`;
  // "65k tokens, window unknown" already says what is missing; only a fault adds a reason.
  const unavailableReason = percent === null && usage.gap === "InvalidReport" ? gapText.InvalidReport : null;
  const reportedAt = localInstant(new Date(observation.observed_at), now);
  const historical = usage.selected_model_differs;
  const cost = costReading(usage);
  const sentence =
    percent === null
      ? `${heading} usage unavailable`
      : `${heading} ${approximate ? "about " : ""}${String(percent)} percent used${percent > 100 ? ", over the window" : ""}`;
  const costPart = cost?.badge == null ? "" : ` · session cost ${cost.badge}`;
  return {
    heading,
    percent,
    fraction: percent === null ? null : Math.min(percent, 100) / 100,
    approximate,
    percentText,
    tokensText,
    unavailableReason,
    model: observation.model.model_id,
    reportedAt,
    historical,
    label: `${sentence}${costPart}`,
    tooltip: `${sentence} · ${tokensText}${historical ? " · an earlier model" : ""} · reported ${reportedAt}${costPart}`,
    cost,
  };
}

function unavailableReading(heading: string, reason: string): ContextReading {
  return {
    heading,
    percent: null,
    fraction: null,
    approximate: false,
    percentText: unavailableText,
    tokensText: null,
    unavailableReason: reason,
    model: null,
    reportedAt: null,
    historical: false,
    label: `${heading} usage unavailable`,
    tooltip: `${heading} usage unavailable · ${reason}`,
    cost: null,
  };
}

/** The label of a window by its length: "5-hour", "Weekly", "3-day". */
export function windowLabel(window: LimitWindow): string {
  const minutes = window.duration_minutes;
  if (minutes === null || minutes <= 0) {
    return window.slot === "Primary"
      ? "Primary window"
      : window.slot === "Secondary"
        ? "Secondary window"
        : "Window";
  }
  if (minutes === 10_080) return "Weekly";
  if (minutes === 1440) return "Daily";
  if (minutes % 1440 === 0) return `${String(minutes / 1440)}-day`;
  if (minutes % 60 === 0) return `${String(minutes / 60)}-hour`;
  return `${String(minutes)}-minute`;
}

/** "in 12 min", "in 2 h 10 min", "in 3 d 4 h": the time from `now` to `at`. */
export function relativeReset(at: Date, now: Date): string {
  const minutes = Math.round((at.getTime() - now.getTime()) / 60_000);
  if (minutes < 1) return "in under a minute";
  if (minutes < 60) return `in ${String(minutes)} min`;
  const hours = Math.floor(minutes / 60);
  if (hours < 24) {
    const rest = minutes % 60;
    return rest === 0 ? `in ${String(hours)} h` : `in ${String(hours)} h ${String(rest)} min`;
  }
  const days = Math.floor(hours / 24);
  const restHours = hours % 24;
  return restHours === 0 ? `in ${String(days)} d` : `in ${String(days)} d ${String(restHours)} h`;
}

/** One window of a bucket. */
export interface WindowRow {
  key: string;
  label: string;
  /** Used share, 0 to 100 as reported; `null` is unavailable. */
  percent: number | null;
  /** The share to draw (0 to 1); `null` draws an empty track. */
  fraction: number | null;
  /** "34%" or "Unavailable". */
  percentText: string;
  /** "Resets in 2 h 10 min · 13:40", "Reset time passed · 13:40", or "Reset time unavailable". */
  resetText: string;
  /** Claude Code's own `utilization`, as reported, when no percentage is known. */
  reportedNote: string | null;
}

/** One bucket: the provider's own limit with its windows. */
export interface BucketRow {
  key: string;
  /** The bucket's name when the provider reports one. */
  heading: string | null;
  /** "Plus plan", or `null`. */
  plan: string | null;
  /** "Limit reached" or "Near the limit"; `null` when the provider reports neither. */
  statusText: string | null;
  /** "as of 10:42": when this bucket was last read or reported. */
  asOf: string;
  windows: WindowRow[];
}

/** What the limits view shows for one provider. */
export interface LimitsModel {
  provider: ProviderKind;
  providerName: string;
  /** Why there are no buckets ("Not signed in"), or `null` with a snapshot. */
  absence: string | null;
  buckets: BucketRow[];
  /** "Updated 10:42", "Last reported 10:42" or the stale words; `null` when nothing was read or each bucket carries its own time. */
  freshness: string | null;
  /** The limits come from the user's runs (Claude Code), so every bucket shows when it was reported. */
  perBucketTime: boolean;
  /** The held snapshot is old: stale, or past `fresh_until`. */
  stale: boolean;
  /** The latest refresh's failure, in words; `null` when it did not fail. */
  failure: string | null;
  /** A refresh is running. */
  refreshing: boolean;
  /** Whether Refresh limits may be offered. */
  canRefresh: boolean;
  /** Why Refresh limits is unavailable; `null` when it is offered. */
  refreshUnavailable: string | null;
}

const nonSubscriptionText: Readonly<Record<NonSubscriptionAuth, string>> = {
  ApiKey: "Signed in with an API key: no allowance to show",
  AmazonBedrock: "Signed in through Amazon Bedrock: no allowance to show",
  NoOpenAiAuth: "The configured model provider needs no sign-in: no allowance to show",
};

/** The failure in words, with the core's own bounded detail. */
function failureText(failure: LimitsFailure, now: Date): string {
  const lead =
    failure.kind === "Disabled"
      ? "Turned off in Settings"
      : failure.kind === "NotInstalled"
        ? "Not installed"
        : "The last refresh failed";
  return `${lead} (${localInstant(new Date(failure.at), now)}): ${failure.detail}`;
}

function windowRow(window: LimitWindow, index: number, now: Date): WindowRow {
  const percent = window.used_percent;
  const reset = window.resets_at === null ? null : new Date(window.resets_at);
  let resetText = "Reset time unavailable";
  if (reset !== null) {
    resetText =
      reset.getTime() <= now.getTime()
        ? `Reset time passed · ${localInstant(reset, now)}`
        : `Resets ${relativeReset(reset, now)} · ${localInstant(reset, now)}`;
  }
  return {
    key: `${window.slot}:${String(index)}`,
    label: windowLabel(window),
    percent,
    fraction: percent === null ? null : Math.min(percent, 100) / 100,
    percentText: percent === null ? unavailableText : `${String(percent)}%`,
    resetText,
    reportedNote:
      percent === null && window.reported_utilization !== null
        ? `Reported utilization ${String(window.reported_utilization)}`
        : null,
  };
}

/** A provider identifier (`five_hour`) as words ("Five hour"). */
function spoken(identifier: string): string {
  const words = identifier.replace(/[_-]+/g, " ").trim();
  return capitalize(words);
}

function bucketRow(bucket: LimitBucket, index: number, now: Date): BucketRow {
  const status = bucket.status;
  return {
    key: `${bucket.id ?? "bucket"}:${String(index)}`,
    heading: bucket.label ?? (bucket.id === null ? null : spoken(bucket.id)),
    plan: bucket.plan_type === null ? null : `${capitalize(bucket.plan_type)} plan`,
    statusText:
      status === null || status === "Allowed"
        ? null
        : status === "Warning"
          ? "Near the limit"
          : "Limit reached",
    asOf: `as of ${localInstant(new Date(bucket.observed_at), now)}`,
    windows: bucket.windows.map((window, position) => windowRow(window, position, now)),
  };
}

/**
 * The limits of `provider` for display. `limits` is `null` until the first read. Claude Code's
 * limits come only from the user's runs, so each bucket carries the time it was reported.
 */
export function limitsModel(provider: ProviderKind, limits: ProviderLimits | null, now: Date): LimitsModel {
  const base = {
    provider,
    providerName: providerNames[provider],
    buckets: [] as BucketRow[],
    freshness: null as string | null,
    perBucketTime: false,
    stale: false,
    failure: null as string | null,
    refreshing: limits?.refreshing ?? false,
    canRefresh: limits?.refresh === "Available",
    refreshUnavailable:
      limits === null || limits.refresh === "Available"
        ? null
        : limits.state === "Unsupported"
          ? "This provider reports no account limits"
          : limits.refresh.Unavailable.reason === "NotOfferedByProvider"
            ? `${providerNames[provider]} reports limits during your runs`
            : "Not available yet",
  };
  if (limits === null) return { ...base, absence: unavailableText };
  const failure = limits.last_failure === null ? null : failureText(limits.last_failure, now);
  const state = limits.state;
  if (state === "Unread") {
    return {
      ...base,
      absence: limits.refresh === "Available" ? unavailableText : "Unavailable until a run reports them",
      failure,
    };
  }
  if (state === "Unsupported")
    return { ...base, absence: "This provider reports no account limits", failure };
  if (state === "NotSignedIn") return { ...base, absence: "Not signed in", failure };
  if ("NotSubscription" in state)
    return { ...base, absence: nonSubscriptionText[state.NotSubscription], failure };
  const snapshot = state.Read;
  const readAt = new Date(snapshot.read_at);
  const past = now.getTime() > new Date(snapshot.fresh_until).getTime();
  const time = localInstant(readAt, now);
  let freshness: string | null;
  if (snapshot.stale === "RefreshFailed") freshness = `Stale: the refresh failed. Last read ${time}`;
  else if (snapshot.stale === "ProviderSettingsChanged")
    freshness = `Stale: settings changed. Last read ${time}`;
  else if (snapshot.source === "ReportedInRuns") freshness = null;
  else freshness = past ? `Last reported ${time}` : `Updated ${time}`;
  return {
    ...base,
    absence: snapshot.buckets.length === 0 ? "The provider reported no limit buckets" : null,
    buckets: snapshot.buckets.map((bucket, index) => bucketRow(bucket, index, now)),
    freshness,
    perBucketTime: snapshot.source === "ReportedInRuns",
    stale: snapshot.stale !== null || (snapshot.source === "AccountRead" && past),
    failure,
  };
}
