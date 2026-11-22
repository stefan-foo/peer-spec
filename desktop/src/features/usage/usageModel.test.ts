import { describe, expect, it } from "vitest";

import type {
  ContextObservation,
  ContextUsage,
  LimitBucket,
  LimitWindow,
  LimitsSnapshot,
  ProviderLimits,
  TokenCounts,
} from "../../generated/bindings";
import {
  contextReading,
  formatTokens,
  fullCostText,
  limitsModel,
  relativeReset,
  roundedCostText,
  windowLabel,
} from "./usageModel";

const now = new Date(2026, 9, 12, 10, 50, 0);
const at = (hours: number, minutes: number): string => new Date(2026, 9, 12, hours, minutes).toISOString();
const noCounts: TokenCounts = {
  input: null,
  cached_input: null,
  cache_write_input: null,
  output: null,
  reasoning_output: null,
  total: null,
};

function observation(overrides: Partial<ContextObservation> = {}): ContextObservation {
  return {
    context_id: "ctx",
    run_id: "run",
    model: { provider: "codex", model_id: "gpt-5.5" },
    observed_at: at(10, 42),
    footprint_tokens: 65_000,
    window_tokens: 272_000,
    approximate: false,
    last: noCounts,
    cumulative: null,
    session_cost: null,
    ...overrides,
  };
}

function usage(overrides: Partial<ContextUsage> = {}): ContextUsage {
  return {
    conversation_id: "c1",
    scope: "Personal",
    context_id: "ctx",
    provider: "codex",
    capabilities: null,
    state: { Reported: observation() },
    percent_used: 24,
    gap: null,
    selected_model_differs: false,
    cost: null,
    ...overrides,
  };
}

describe("the context reading", () => {
  it("shows the ledger's cost by the reporting provider, rounded on the meter and in full in the popover", () => {
    const usd = (amount: string) => [{ currency: "USD", amount }];
    const reading = contextReading(
      usage({
        provider: "claude",
        cost: { session: usd("1.2734"), discussion: usd("3.0824451"), provider: [] },
      }),
      now,
    );
    expect(reading.cost?.providerName).toBe("Claude Code");
    expect(reading.cost?.badge).toBe("$1.27");
    expect(reading.cost?.discussion).toBe("$3.0824451");
    expect(reading.cost?.provider).toBe("Not reported yet");
    expect(reading.tooltip).toContain("session cost $1.27");
    // A provider that does not report cost shows nothing, never zero.
    expect(contextReading(usage(), now).cost).toBeNull();
    expect(roundedCostText([])).toBeNull();
    expect(roundedCostText(usd("0.004"))).toBe("<$0.01");
    expect(roundedCostText([...usd("0"), { currency: "EUR", amount: "2" }])).toBe("$0.00 + €2.00");
    expect(fullCostText(usd("0.08762579999999999"))).toBe("$0.08762579999999999");
  });
  it("shows tokens of the window and the rounded share the core computed", () => {
    const reading = contextReading(usage(), now);
    expect(reading.percentText).toBe("24%");
    expect(reading.fraction).toBe(0.24);
    expect(reading.tokensText).toBe("65k of 272k tokens");
    expect(reading.model).toBe("gpt-5.5");
    expect(reading.reportedAt).toMatch(/10:42/);
    expect(reading.label).toBe("Context 24 percent used");
  });

  it("labels an approximate reading as approximate everywhere it speaks", () => {
    const reading = contextReading(usage({ state: { Reported: observation({ approximate: true }) } }), now);
    expect(reading.percentText).toBe("About 24%");
    expect(reading.tokensText).toBe("About 65k of 272k tokens");
    expect(reading.label).toBe("Context about 24 percent used");
  });

  it("draws an over-window figure clamped but keeps its number", () => {
    const reading = contextReading(
      usage({ percent_used: 112, state: { Reported: observation({ footprint_tokens: 304_640 }) } }),
      now,
    );
    expect(reading.percentText).toBe("112%");
    expect(reading.fraction).toBe(1);
    expect(reading.label).toContain("over the window");
  });

  it("never turns an unknown into zero or an estimate", () => {
    const unknownWindow = contextReading(
      usage({
        percent_used: null,
        gap: "WindowUnknown",
        state: { Reported: observation({ window_tokens: null }) },
      }),
      now,
    );
    expect(unknownWindow.percent).toBeNull();
    expect(unknownWindow.fraction).toBeNull();
    expect(unknownWindow.percentText).toBe("Unavailable");
    expect(unknownWindow.tokensText).toBe("65k tokens, window unknown");
    expect(unknownWindow.unavailableReason).toBeNull();

    for (const [state, gap] of [
      ["NoContext", "NoRunYet"],
      ["NotReportedYet", "NoRunYet"],
      ["NotReportedYet", "ProviderDoesNotReport"],
      ["Unreadable", "InvalidReport"],
    ] as const) {
      const reading = contextReading(usage({ state, gap, percent_used: null }), now);
      expect(reading.fraction).toBeNull();
      expect(reading.percentText).toBe("Unavailable");
      expect(reading.tokensText).toBeNull();
      expect(reading.label).toBe("Context usage unavailable");
    }
    expect(contextReading(null, now).fraction).toBeNull();
  });

  it("names the shared session and marks a reading from an earlier model", () => {
    const reading = contextReading(
      usage({ scope: { SharedWorker: { specification_id: "s1" } }, selected_model_differs: true }),
      now,
    );
    expect(reading.heading).toBe("Shared session");
    expect(reading.historical).toBe(true);
    expect(reading.label).toBe("Shared session 24 percent used");
    expect(reading.tooltip).toContain("an earlier model");
  });
});

it("does not offer an OpenCode limits refresh or imply remaining account credits", () => {
  const model = limitsModel(
    "opencode",
    limits(null, {
      provider: "opencode",
      state: "Unsupported",
      refresh: { Unavailable: { reason: "NotOfferedByProvider" } },
    }),
    now,
  );
  expect(model.canRefresh).toBe(false);
  expect(model.absence).toBe("This provider reports no account limits");
  expect(model.refreshUnavailable).toBe("This provider reports no account limits");
});

describe("token counts", () => {
  it("are spelled short and never round up past their unit", () => {
    expect([950, 4200, 65_000, 999_400, 999_600, 1_250_000].map(formatTokens)).toEqual([
      "950",
      "4.2k",
      "65k",
      "999k",
      "1M",
      "1.3M",
    ]);
  });
});

function window(overrides: Partial<LimitWindow> = {}): LimitWindow {
  return {
    slot: "Primary",
    used_percent: 34,
    duration_minutes: 300,
    resets_at: at(13, 40),
    reported_utilization: null,
    ...overrides,
  };
}

describe("limit windows", () => {
  it("are named by their length, else by their slot", () => {
    expect(windowLabel(window({ duration_minutes: 300 }))).toBe("5-hour");
    expect(windowLabel(window({ duration_minutes: 10_080 }))).toBe("Weekly");
    expect(windowLabel(window({ duration_minutes: 4320 }))).toBe("3-day");
    expect(windowLabel(window({ duration_minutes: 45 }))).toBe("45-minute");
    expect(windowLabel(window({ duration_minutes: null, slot: "Secondary" }))).toBe("Secondary window");
    expect(windowLabel(window({ duration_minutes: null, slot: "Reported" }))).toBe("Window");
  });

  it("count down to a reset in words", () => {
    const from = (minutes: number): Date => new Date(now.getTime() + minutes * 60_000);
    expect(relativeReset(from(0), now)).toBe("in under a minute");
    expect(relativeReset(from(12), now)).toBe("in 12 min");
    expect(relativeReset(from(130), now)).toBe("in 2 h 10 min");
    expect(relativeReset(from(180), now)).toBe("in 3 h");
    expect(relativeReset(from(3 * 1440 + 240), now)).toBe("in 3 d 4 h");
  });
});

function bucket(overrides: Partial<LimitBucket> = {}): LimitBucket {
  return {
    id: "codex",
    label: "Codex",
    plan_type: "plus",
    status: null,
    observed_at: at(10, 48),
    windows: [window(), window({ slot: "Secondary", used_percent: 61, duration_minutes: 10_080 })],
    ...overrides,
  };
}

function limits(
  snapshot: Partial<LimitsSnapshot> | null,
  overrides: Partial<ProviderLimits> = {},
): ProviderLimits {
  return {
    provider: "codex",
    scope: "AccountWide",
    state:
      snapshot === null
        ? "Unread"
        : {
            Read: {
              source: "AccountRead",
              read_at: at(10, 49),
              fresh_until: at(10, 55),
              stale: null,
              ordinary_usage_allowed: null,
              buckets: [bucket()],
              ...snapshot,
            },
          },
    last_failure: null,
    refresh: "Available",
    refreshing: false,
    ...overrides,
  };
}

describe("the account limits", () => {
  it("show each window's share, its reset in words, and the plan", () => {
    const model = limitsModel("codex", limits({}), now);
    const [row] = model.buckets;
    expect(row?.windows.map((w) => [w.label, w.percentText])).toEqual([
      ["5-hour", "34%"],
      ["Weekly", "61%"],
    ]);
    expect(row?.windows[0]?.resetText).toMatch(/^Resets in 2 h 50 min · /);
    expect(row?.plan).toBe("Plus plan");
    expect(model.freshness).toMatch(/^Updated /);
    expect(model.stale).toBe(false);
    expect(model.canRefresh).toBe(true);
  });

  it("call a read past its fresh time last reported, and a failed refresh stale with the last good figures", () => {
    const late = limitsModel("codex", limits({ fresh_until: at(10, 49) }), now);
    expect(late.freshness).toMatch(/^Last reported /);
    expect(late.stale).toBe(true);

    const failed = limitsModel(
      "codex",
      limits(
        { stale: "RefreshFailed" },
        { last_failure: { kind: "ProviderFailed", detail: "Codex did not answer in time.", at: at(10, 49) } },
      ),
      now,
    );
    expect(failed.freshness).toMatch(/^Stale: the refresh failed\. Last read /);
    expect(failed.stale).toBe(true);
    expect(failed.buckets[0]?.windows[0]?.percentText).toBe("34%");
    expect(failed.failure?.tone).toBe("error");
    expect(failed.failure?.text).toContain("The last refresh failed");
    expect(failed.failure?.text).toContain("Codex did not answer in time.");
  });

  it.each(["Disabled", "NotInstalled"] as const)("shows the %s setup reason as information", (kind) => {
    const detail =
      kind === "Disabled" ? "Codex is turned off in Settings." : "The codex program was not found.";
    const model = limitsModel("codex", limits(null, { last_failure: { kind, detail, at: at(10, 49) } }), now);
    expect(model.failure).toEqual({ text: expect.stringContaining(detail), tone: "information" });
  });

  it("show an unreported figure as unavailable, never zero", () => {
    const model = limitsModel(
      "codex",
      limits({
        buckets: [
          bucket({ windows: [window({ used_percent: null, resets_at: null, duration_minutes: null })] }),
        ],
      }),
      now,
    );
    const row = model.buckets[0]?.windows[0];
    expect(row?.percentText).toBe("Unavailable");
    expect(row?.fraction).toBeNull();
    expect(row?.resetText).toBe("Reset time unavailable");
    expect(row?.label).toBe("Primary window");
  });

  it("say a window already reset instead of counting down", () => {
    const model = limitsModel(
      "codex",
      limits({ buckets: [bucket({ windows: [window({ resets_at: at(9, 0) })] })] }),
      now,
    );
    expect(model.buckets[0]?.windows[0]?.resetText).toMatch(/^Reset time passed · /);
  });

  it("give Claude Code's run-reported limits their observation time, with no percentage invented", () => {
    const claude = limits(
      {
        source: "ReportedInRuns",
        buckets: [
          bucket({
            id: "five_hour",
            label: null,
            plan_type: null,
            status: "Warning",
            windows: [
              window({
                slot: "Reported",
                used_percent: null,
                duration_minutes: null,
                reported_utilization: 0.42,
              }),
            ],
          }),
        ],
      },
      { provider: "claude", refresh: { Unavailable: { reason: "NotOfferedByProvider" } } },
    );
    const model = limitsModel("claude", claude, now);
    const row = model.buckets[0];
    expect(row?.heading).toBe("Five hour");
    expect(row?.statusText).toBe("Near the limit");
    expect(row?.asOf).toMatch(/^as of .*10:48/);
    expect(model.perBucketTime).toBe(true);
    expect(model.freshness).toBeNull();
    expect(row?.windows[0]?.percentText).toBe("Unavailable");
    expect(row?.windows[0]?.reportedNote).toBe("Reported utilization 0.42");
    expect(model.canRefresh).toBe(false);
    expect(model.refreshUnavailable).toBe("Claude Code reports limits during your runs");
  });

  it("explain a missing snapshot by the provider's own state", () => {
    expect(limitsModel("codex", limits(null), now).absence).toBe("Unavailable");
    expect(
      limitsModel(
        "claude",
        limits(null, { refresh: { Unavailable: { reason: "NotOfferedByProvider" } } }),
        now,
      ).absence,
    ).toBe("Unavailable until a run reports them");
    expect(limitsModel("codex", limits(null, { state: "NotSignedIn" }), now).absence).toBe("Not signed in");
    expect(limitsModel("codex", limits(null, { state: { NotSubscription: "ApiKey" } }), now).absence).toBe(
      "Signed in with an API key: no allowance to show",
    );
    expect(limitsModel("codex", null, now).absence).toBe("Unavailable");
  });
});
