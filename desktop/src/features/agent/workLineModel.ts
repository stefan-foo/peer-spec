import type {
  AgentRunStatus,
  LookedPicture,
  ProviderKind,
  ProvisionalStep,
  RunCorrection,
  RunWorkStep,
  RunWorkStepKind,
  RunSubagent,
  RunSubagentStatus,
} from "../../generated/bindings";
import { pluralize } from "../../components/pluralize";
import { plainReasoning } from "./plainReasoning";
import { isActiveStatus, isDismissibleFailure, isProvisionalPlaceholder } from "./runPresentation";

/** One reported step, of the run or of one of its subagents. */
export interface WorkStepModel {
  id: string | null;
  kind: RunWorkStepKind;
  /** The first available observation of this step, for placing it among transcript messages. */
  observedAt: number | null;
  /** The verb column of the step list ("Thought", "Read", "Searched", "Ran", "Edited"); empty for a notice and commentary. */
  verb: string;
  label: string;
  detail: string | null;
  /** A thought's or commentary's text as the core rendered it from Markdown; `null` for other kinds. */
  html: string | null;
  completion: string | null;
  /** The image returned by this call, when the core could match its receipt. */
  picture: LookedPicture | null;
  /** The step the agent is on now: the last reported step of an active run that has not ended. */
  live: boolean;
  /**
   * Child identities a tool call named and their last explicit provider report, never inferred from the
   * parent. A child with a row of its own is not repeated here.
   */
  subagents: readonly { threadId: string; status: string }[] | null;
  /** The subagent of a `Subagent` step, whose `label` is its name. */
  subagent: SubagentModel | null;
}

/** What one subagent did, does now and how long it has worked. */
export interface SubagentModel {
  state: "running" | "failed" | "ended";
  /** Its current or last reported activity while it runs, then how it ended. */
  now: string;
  /** When its running clock started (epoch milliseconds); `null` once it does not run. */
  startedAt: number | null;
  /** How long it worked, once it ended. */
  duration: string | null;
  steps: readonly WorkStepModel[];
  /** Older steps that were not kept. */
  omitted: number;
}

/** Display metadata for reported work; duration covers observed steps, never an inferred turn. */
export interface WorkLineModel {
  summary: string;
  /** The reported working time: a clock ("0:42") while active, "41s" once settled; `null` when unreported. */
  elapsed: string | null;
  /** When the first reported step began (epoch milliseconds), from which a running clock counts; `null` before one did. */
  startedAt: number | null;
  active: boolean;
  /** The provider is still preparing the session. Its identity is available from the run detail. */
  starting: boolean;
  startingProvider: ProviderKind | null;
  /** The run waits for the person's answer or approval (`WaitingForAnswers`): the line reads "Waiting for you" and runs no clock. */
  waiting: boolean;
  /**
   * An active automatic fix of a validator's problems, which the running line reads instead of
   * "Cooking" ("Fixing problems (attempt 2 of 3)"); `null` for any other turn and once the fix settled.
   */
  fixing: RunCorrection | null;
  /**
   * The automatic retry an active run is waiting for or starting ("Retrying (attempt 2)"), which the
   * running line reads until the attempt reports anything of its own; `null` for any other turn.
   */
  retrying: number | null;
  /**
   * The failed state: the run's error once its provider turn ended without a result for a reason other
   * than the person's own Stop or withdrawal (failed or interrupted, {@link isDismissibleFailure}),
   * which the line states as its last row with what the person can do about it; `null` while the run
   * works, for a stopped run and for a run that ended without an error.
   */
  failure: string | null;
  /**
   * A stopped run's line, "Stopped after 41s", or "Stopped" when no duration was reported or it was
   * under a second: stopping is a regular way for a turn to end, not a failure, so it is told by
   * status alone and in a neutral tone; `null` for any other status.
   */
  stopped: string | null;
  /**
   * Whether the line starts expanded: while the agent works, on a failure, which needs the person,
   * and once stopped with reported steps, so the person sees how far it got (SPEC-034 D5).
   */
  open: boolean;
  /** Whether there is anything to show: a settled run without reported steps, a failure or a stop has none. */
  visible: boolean;
  steps: readonly WorkStepModel[];
  /**
   * The agent's interim message of a running turn, shown in chat outside the folded steps, and the
   * partial answer a stopped turn kept, shown muted under its line; `null` once any other turn
   * settles (the transcript then owns the answer) or while none is streamed.
   */
  interim: string | null;
  /**
   * The interim message as the core rendered it (Markdown, like a posted message), which the
   * transcript shows as it streams; `null` under the same conditions as `interim`.
   */
  interimHtml: string | null;
  /** The interim message as a step, for placing it before a steering message sent after it began. */
  interimStep: WorkStepModel | null;
}

/** The verb the step list shows for each kind of reported work (prototype `.wk-steps .v`). */
const stepVerbs: Readonly<Record<RunWorkStepKind, string>> = {
  ReasoningSummary: "Thought",
  FileRead: "Read",
  Search: "Searched",
  Command: "Ran a command",
  FileEdit: "Edited",
  ToolCall: "Used",
  WebSearch: "Searched the web",
  WebFetch: "Fetched",
  ViewedImage: "Requested an image",
  Subagent: "Subagent",
  Commentary: "",
  Truncated: "",
  Notice: "",
};

/** What the agent is doing now, in the present tense the Home and Agent work rows use. */
const stepActivities: Readonly<Record<RunWorkStepKind, string>> = {
  ReasoningSummary: "thinking",
  FileRead: "reading",
  Search: "searching",
  Command: "running",
  FileEdit: "editing",
  ToolCall: "using",
  WebSearch: "searching the web for",
  WebFetch: "fetching",
  ViewedImage: "requesting an image of",
  Subagent: "running subagent",
  Commentary: "writing",
  Truncated: "",
  Notice: "",
};

const subagentStatus: Readonly<Record<RunSubagentStatus, string>> = {
  PendingInit: "starting",
  Running: "running",
  Interrupted: "interrupted",
  Completed: "completed",
  Errored: "failed",
  Shutdown: "closed",
  NotFound: "not found",
};

/** Retention and run notices state a fact about the record; they are not agent activity. */
function isNotice(kind: RunWorkStepKind): boolean {
  return kind === "Truncated" || kind === "Notice";
}

function stepVerb(step: RunWorkStep, active: boolean): string {
  if (step.kind === "Command" && step.ended_at === null) return active ? "Running a command" : "Command";
  if (step.kind === "ViewedImage" && step.picture != null) return "Image returned";
  return stepVerbs[step.kind];
}

/**
 * The caption of a running agent's latest reported step ("reading storage.rs"), or `null` when it
 * reported none yet or the latest is a retention notice. A reasoning step reads "thinking", a
 * message the agent wrote "writing".
 */
export function currentActivity(steps: readonly RunWorkStep[] | null): string | null {
  const latest = steps?.at(-1);
  if (latest === undefined || isNotice(latest.kind)) return null;
  const activity = stepActivities[latest.kind];
  return latest.kind === "ReasoningSummary" || latest.kind === "Commentary"
    ? activity
    : `${activity} ${latest.label}`;
}

/** Settled elapsed time ("41s", "1m 12s"), rounded down so a second is never reported early. */
export function workDuration(milliseconds: number): string {
  const seconds = Math.floor(Math.max(0, milliseconds) / 1000);
  const minutes = Math.floor(seconds / 60);
  return minutes === 0 ? `${String(seconds)}s` : `${String(minutes)}m ${String(seconds % 60)}s`;
}

/** Running elapsed time as a clock ("0:05", "12:40"), rounded down. */
export function workClock(milliseconds: number): string {
  const seconds = Math.floor(Math.max(0, milliseconds) / 1000);
  return `${String(Math.floor(seconds / 60))}:${String(seconds % 60).padStart(2, "0")}`;
}

function instant(value: string | null): number | null {
  if (value === null) return null;
  const parsed = Date.parse(value);
  return Number.isFinite(parsed) ? parsed : null;
}

/** What a running subagent does now, or did last while it reports nothing newer. */
function subagentActivity(steps: readonly RunWorkStep[]): string {
  const latest = steps.at(-1);
  if (latest === undefined) return "Starting";
  if (latest.kind === "Commentary") return plainReasoning(latest.detail ?? "").split("\n", 1)[0] ?? "";
  if (latest.kind === "ReasoningSummary") return "Thinking";
  if (latest.ended_at === null) return sentence(`${stepActivities[latest.kind]} ${latest.label}`);
  return `${latest.kind === "Command" ? "Ran" : stepVerbs[latest.kind]} ${latest.label}`;
}

function sentence(text: string): string {
  return text.charAt(0).toUpperCase() + text.slice(1);
}

/** `active` is whether the run still works: a child without a reported end then still runs. */
function subagentModel(step: RunWorkStep, child: RunSubagent, active: boolean): SubagentModel {
  const steps = child.steps ?? [];
  const started = instant(step.started_at);
  const ended = instant(step.ended_at);
  const running = ended === null && active;
  return {
    state: running ? "running" : child.status === "Errored" ? "failed" : "ended",
    now: running
      ? subagentActivity(steps)
      : ended === null
        ? "Completion not reported"
        : child.status === null || child.status === "Completed"
          ? "Done"
          : sentence(subagentStatus[child.status]),
    startedAt: running ? started : null,
    duration: started === null || ended === null ? null : workDuration(ended - started),
    steps: stepModels(steps, running, `${child.thread_id}/`),
    omitted: child.omitted_steps ?? 0,
  };
}

/** `active` is whether whoever reported `steps` still works; `scope` keeps a child's identities apart. */
function stepModels(steps: readonly RunWorkStep[], active: boolean, scope = ""): WorkStepModel[] {
  const rows = new Set(
    steps
      .flatMap((step) => (step.kind === "Subagent" ? (step.subagents ?? []) : []))
      .map((child) => child.thread_id),
  );
  return steps.map((step, index) => {
    const child = step.kind === "Subagent" ? step.subagents?.[0] : undefined;
    const named =
      child === undefined ? step.subagents?.filter((agent) => !rows.has(agent.thread_id)) : undefined;
    return {
      id: step.id == null ? null : `${scope}${step.id}`,
      kind: step.kind,
      observedAt: instant(step.started_at) ?? instant(step.ended_at),
      verb: stepVerb(step, active),
      label: step.label,
      detail:
        step.kind === "Command" && step.detail?.startsWith(`${step.label}\n`) === true
          ? step.detail.slice(step.label.length + 1)
          : step.kind === "ReasoningSummary" && step.detail !== null
            ? plainReasoning(step.detail)
            : step.detail,
      html: step.html ?? null,
      picture: step.picture ?? null,
      subagent: child === undefined ? null : subagentModel(step, child, active),
      subagents:
        named === undefined || named.length === 0
          ? null
          : named.map((agent) => ({
              threadId: agent.thread_id,
              status:
                agent.status === null
                  ? "Status not reported"
                  : `Last reported: ${subagentStatus[agent.status]}`,
            })),
      live: active && index === steps.length - 1 && step.ended_at === null && !isNotice(step.kind),
      completion:
        isNotice(step.kind) || step.ended_at !== null
          ? null
          : active
            ? "In progress"
            : "Completion not reported",
    };
  });
}

function interimStepOf(text: string, place: ProvisionalStep): RunWorkStep {
  const at = place.started_at ?? null;
  return {
    id: place.id,
    kind: "Commentary",
    label: text,
    detail: null,
    html: place.html ?? null,
    started_at: at,
    ended_at: at ?? "",
    subagents: null,
  };
}

/**
 * The current message among the work that followed it, as the commentary step it becomes if a later
 * message begins, so it never moves; `null` while no step followed it.
 */
function stepsAroundInterim(
  steps: readonly RunWorkStep[],
  text: string,
  place: ProvisionalStep,
): readonly RunWorkStep[] | null {
  if (steps.some((step) => step.id === place.id)) return steps;
  if (place.position >= steps.length) return null;
  return [...steps.slice(0, place.position), interimStepOf(text, place), ...steps.slice(place.position)];
}

/**
 * Counts only provider-reported activity. Retention notices never count as work.
 *
 * `interimText` is the run's streamed provisional answer, shown after every reported step, or where
 * it began once work followed it (`interimStep`, `AgentRun.provisional_step`). A stopped run keeps
 * what it streamed (never the core's in-progress placeholder), any other settled run has none.
 *
 * `interimHtml` is the run's rendered preview (`AgentRun.provisional_html`), shown the same way.
 *
 * `correction` is the run's automatic fix (`AgentRun.correction`), if it is one.
 *
 * `retry` is the run's automatic retry, if it is one: its attempt (`AgentRun.retry_attempt`) and
 * whether it still counts down.
 *
 * `error` is the run's error (`AgentRun.error`); a failed or interrupted run that ended with one is the
 * failed state. A stopped run is not a failure whatever its error: it is told by its status
 * (`stopped`).
 * A reasoning step's text is plain prose ({@link plainReasoning}); the transcript shows its rendered
 * `html` instead.
 *
 * Commentary remains in its reported position while the turn runs. Providers expose only the
 * current unrecorded message as their preview, so earlier commentary is not repeated below it.
 */
export function workLineModel(
  status: AgentRunStatus | null,
  steps: readonly RunWorkStep[] | null,
  now: number,
  interimText = "",
  error: string | null = null,
  interimHtml: string | null = null,
  correction: RunCorrection | null = null,
  requestedProvider: ProviderKind | null = null,
  retry: { attempt: number; countingDown: boolean } | null = null,
  interimStep: ProvisionalStep | null = null,
): WorkLineModel {
  const active = status !== null && isActiveStatus(status);
  const failure = status !== null && isDismissibleFailure(status) ? error : null;
  const stopped = status === "Stopped";
  // A stopped turn keeps the partial answer it streamed; the placeholder is not the agent's text.
  const hasInterim =
    (active || stopped) && interimText.trim() !== "" && !isProvisionalPlaceholder(interimText);
  const reported = steps ?? [];
  const around =
    hasInterim && interimStep !== null ? stepsAroundInterim(reported, interimText, interimStep) : null;
  const keepsInterim = hasInterim && around === null;
  const starts = reported.flatMap((step) => {
    const time = instant(step.started_at);
    return time === null || isNotice(step.kind) ? [] : [time];
  });
  const ends = reported.flatMap((step) => {
    const time = instant(step.ended_at);
    return time === null || isNotice(step.kind) ? [] : [time];
  });
  const start = starts.length === 0 ? null : Math.min(...starts);
  const end = active ? now : ends.length === 0 ? null : Math.max(...ends);
  const elapsed = start === null || end === null || end < start ? null : end - start;
  const duration = elapsed === null ? null : active ? workClock(elapsed) : workDuration(elapsed);
  const counts: readonly [RunWorkStepKind, string, string][] = [
    ["FileRead", "file", "files"],
    ["Search", "search", "searches"],
    ["Command", "command", "commands"],
    ["FileEdit", "edit", "edits"],
    ["ToolCall", "tool call", "tool calls"],
    ["Subagent", "subagent", "subagents"],
  ];
  const activities = counts.flatMap(([kind, one, many]) => {
    const count = reported.filter((step) => step.kind === kind).length;
    return count === 0 ? [] : [pluralize(count, one, many)];
  });
  const starting = status === "Preparing";
  const waiting = status === "WaitingForAnswers";
  const heading = starting
    ? "Starting"
    : waiting
      ? "Waiting for you"
      : status === "Applying"
        ? "Applying"
        : active
          ? "Working"
          : status === "Completed"
            ? "Worked"
            : status === null
              ? "Work"
              : status;
  // Missing timing is not stated while the run works or once it failed (the failure is its end); a
  // settled run says what was not reported, so a run without a reported end never reads as a clean success.
  const timing = active
    ? duration === null || waiting
      ? heading
      : `${heading} · ${duration}`
    : duration !== null
      ? `${heading} ${stopped ? "after" : "for"} ${duration}`
      : failure !== null
        ? heading
        : ends.length === 0
          ? `${heading} · completion not reported`
          : `${heading} · duration not reported`;
  return {
    active,
    starting,
    startingProvider: starting ? requestedProvider : null,
    waiting,
    fixing: active ? correction : null,
    retrying:
      active && retry !== null && (retry.countingDown || (reported.length === 0 && interimText.trim() === ""))
        ? retry.attempt
        : null,
    elapsed: duration,
    startedAt: start,
    failure,
    stopped: stopped
      ? elapsed === null || elapsed < 1000 || duration === null
        ? heading
        : `${heading} after ${duration}`
      : null,
    open: active || failure !== null || (stopped && reported.length > 0),
    visible: active || reported.length > 0 || failure !== null || stopped,
    // While the agent works the line reads "Working · 0:05"; the counts follow once it settles.
    summary: active ? timing : [timing, ...activities].join(" · "),
    interim: keepsInterim ? interimText : null,
    interimHtml: keepsInterim && interimHtml !== null && interimHtml.trim() !== "" ? interimHtml : null,
    interimStep:
      keepsInterim && interimStep !== null
        ? (stepModels([interimStepOf(interimText, interimStep)], active)[0] ?? null)
        : null,
    steps: stepModels(around ?? reported, active),
  };
}
