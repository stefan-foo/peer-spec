import type { AgentRunStatus, RunWorkStep, RunWorkStepKind } from "../../generated/bindings";
import { pluralize } from "../../components/pluralize";
import { isActiveStatus } from "./runPresentation";

/** Display metadata for reported work; duration covers observed steps, never an inferred turn. */
export interface WorkLineModel {
  summary: string;
  active: boolean;
  /** Whether there is anything to show: a settled run without reported steps has none. */
  visible: boolean;
  steps: readonly {
    kind: RunWorkStepKind;
    label: string;
    detail: string | null;
    completion: string | null;
  }[];
}

/** Compact elapsed time, rounded down so a second is never reported before it elapsed. */
export function workDuration(milliseconds: number): string {
  const seconds = Math.floor(Math.max(0, milliseconds) / 1000);
  const minutes = Math.floor(seconds / 60);
  return minutes === 0 ? `${String(seconds)}s` : `${String(minutes)}m ${String(seconds % 60)}s`;
}

function instant(value: string | null): number | null {
  if (value === null) return null;
  const parsed = Date.parse(value);
  return Number.isFinite(parsed) ? parsed : null;
}

/** Counts only provider-reported activity. Retention notices never count as work. */
export function workLineModel(
  status: AgentRunStatus | null,
  steps: readonly RunWorkStep[] | null,
  now: number,
): WorkLineModel {
  const active = status !== null && isActiveStatus(status);
  const reported = steps ?? [];
  const starts = reported.flatMap((step) => {
    const time = instant(step.started_at);
    return time === null || step.kind === "Truncated" ? [] : [time];
  });
  const ends = reported.flatMap((step) => {
    const time = instant(step.ended_at);
    return time === null || step.kind === "Truncated" ? [] : [time];
  });
  const start = starts.length === 0 ? null : Math.min(...starts);
  const end = active ? now : ends.length === 0 ? null : Math.max(...ends);
  const duration = start === null || end === null || end < start ? null : workDuration(end - start);
  const counts: readonly [RunWorkStepKind, string, string][] = [
    ["FileRead", "read", "reads"],
    ["Search", "search", "searches"],
    ["Command", "command", "commands"],
    ["FileEdit", "edit", "edits"],
    ["ToolCall", "tool call", "tool calls"],
  ];
  const activities = counts.flatMap(([kind, one, many]) => {
    const count = reported.filter((step) => step.kind === kind).length;
    return count === 0 ? [] : [pluralize(count, one, many)];
  });
  const heading = active ? "Working" : status === "Completed" ? "Worked" : status === null ? "Work" : status;
  // Missing timing is not stated while the run works; a settled run says what was not reported, so a
  // run without a reported end never reads as a clean success.
  const timing = active
    ? duration === null
      ? heading
      : `${heading} · ${duration}`
    : duration !== null
      ? `${heading} for ${duration}`
      : ends.length === 0
        ? `${heading} · completion not reported`
        : `${heading} · duration not reported`;
  return {
    active,
    visible: active || reported.length > 0,
    summary: [timing, ...activities].join(" · "),
    steps: reported.map((step) => ({
      kind: step.kind,
      label: step.label,
      detail: step.detail,
      completion:
        step.kind === "Truncated" || step.ended_at !== null
          ? null
          : active
            ? "In progress"
            : "Completion not reported",
    })),
  };
}
