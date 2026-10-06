import type {
  AgentAction,
  AgentRun,
  ChangeNotice,
  ConversationSnapshot,
  DiscussionScope,
  ProposalSummary,
} from "../../generated/bindings";
import { describeFailure } from "../../ipc/host";
import { completionDetail, isActiveStatus } from "./runPresentation";

/** What the notification inbox reads from the core. */
export interface NotificationApi {
  agentRun: (runId: string) => Promise<AgentRun>;
  agentAction: (runId: string) => Promise<AgentAction>;
  agentRunProposal: (runId: string) => Promise<ProposalSummary | null>;
  conversationSnapshot: (conversationId: string) => Promise<ConversationSnapshot>;
  /** The title of a registered specification, or `null` once the catalog no longer holds it. */
  specificationTitle: (specificationId: string) => Promise<string | null>;
}

/** A confirmed agent result kept for the window's lifetime; reading it accepts nothing (`AgentNotifications.swift`). */
export interface AgentNotification {
  /** The run that finished. */
  id: string;
  conversationId: string;
  specificationId: string;
  /** The specification's title; `null` when the catalog no longer holds the specification. */
  specificationTitle: string | null;
  scope: DiscussionScope;
  /** The discussion's title. */
  title: string;
  /** What the run produced. */
  detail: string;
  /** When this window recorded the result, in milliseconds since the Unix epoch. */
  recordedAt: number;
}

/** The inbox for its view. A new object whenever anything in it changed. */
export interface NotificationsSnapshot {
  notifications: readonly AgentNotification[];
  /** Why the inbox could not read a finished run; the next change reads again. */
  failure: string | null;
  /** The newest result in words, for a polite announcement; unchanged by clearing. */
  announcement: string;
}

/**
 * The app-wide completion inbox (`conversations-review.md` §1, `agent.md` §9): when a turn the
 * window saw working finishes with a result, and no presentation of its discussion is open, one
 * notification names the discussion and what the run produced (an answer, a suggestion, no changes,
 * a worker request). There are no system notifications, as in the native app. It follows the
 * change feed's run notices (`observeRuns`) and the turns this window started (`watch`); it never
 * polls and never records a run it did not see working, so runs that ended before the window
 * opened stay quiet. A result is recorded once per run, and opening its discussion dismisses it.
 */
export class AgentNotificationStore {
  private current: NotificationsSnapshot = { notifications: [], failure: null, announcement: "" };
  private readonly listeners = new Set<() => void>();
  /** Runs seen working or queued, whose end is a notification. */
  private readonly watched = new Set<string>();
  /** Runs seen ended, or already recorded: never read again. */
  private readonly settled = new Set<string>();
  private reading: { runs: Set<string>; again: Set<string> } | null = null;
  private isShown: (conversationId: string) => boolean = () => false;

  constructor(
    private readonly api: NotificationApi,
    private readonly now: () => number = Date.now,
  ) {}

  readonly subscribe = (listener: () => void): (() => void) => {
    this.listeners.add(listener);
    return () => {
      this.listeners.delete(listener);
    };
  };

  readonly getSnapshot = (): NotificationsSnapshot => this.current;

  /** Tells the inbox which discussions have a presentation open, so their results are not announced. */
  setShown(isShown: (conversationId: string) => boolean): void {
    this.isShown = isShown;
  }

  /**
   * A turn this window started: its end is a notification even when it ends before the first
   * notice for it is read.
   */
  watch(runId: string): void {
    if (this.settled.has(runId)) return;
    this.watched.add(runId);
    this.request(runId);
  }

  /** The change feed's next batch: reads each run it names, one read at a time. */
  observeRuns(notices: readonly ChangeNotice[]): void {
    const runs = new Set<string>();
    for (const notice of notices) {
      if (typeof notice.kind === "object" && notice.kind.RunChanged !== undefined) {
        runs.add(notice.kind.RunChanged.run_id);
      }
    }
    for (const runId of runs) if (!this.settled.has(runId)) this.request(runId);
  }

  /** Dismisses the results of a discussion that is open now. */
  clearFor(conversationId: string): void {
    if (!this.current.notifications.some((entry) => entry.conversationId === conversationId)) return;
    this.set({
      notifications: this.current.notifications.filter((entry) => entry.conversationId !== conversationId),
    });
  }

  /** Dismisses one result without opening its discussion. */
  dismiss(id: string): void {
    if (!this.current.notifications.some((entry) => entry.id === id)) return;
    this.set({ notifications: this.current.notifications.filter((entry) => entry.id !== id) });
  }

  /** Clears the inbox without forgetting which results were already recorded. */
  clearAll(): void {
    if (this.current.notifications.length > 0) this.set({ notifications: [] });
  }

  /** Reads the named runs one after another, and a run named while it is read once more after. */
  private request(runId: string): void {
    if (this.reading !== null) {
      this.reading.again.add(runId);
      return;
    }
    const reading = { runs: new Set([runId]), again: new Set<string>() };
    this.reading = reading;
    void this.drain(reading);
  }

  private async drain(reading: { runs: Set<string>; again: Set<string> }): Promise<void> {
    try {
      for (;;) {
        const next = reading.runs.values().next();
        if (next.done === true) {
          if (reading.again.size === 0) break;
          for (const runId of reading.again) reading.runs.add(runId);
          reading.again.clear();
          continue;
        }
        reading.runs.delete(next.value);
        await this.read(next.value);
      }
    } finally {
      this.reading = null;
    }
  }

  private async read(runId: string): Promise<void> {
    if (this.settled.has(runId)) return;
    const wasWatched = this.watched.has(runId);
    try {
      const run = await this.api.agentRun(runId);
      if (isActiveStatus(run.status) || run.status === "Queued") {
        this.watched.add(runId);
        return;
      }
      this.watched.delete(runId);
      this.settled.add(runId);
      if (!wasWatched || run.status !== "Completed") return;
      if (this.isShown(run.conversation_id)) return;
      const [action, proposal, discussion, specificationTitle] = await Promise.all([
        this.api.agentAction(runId),
        this.api.agentRunProposal(runId),
        this.api.conversationSnapshot(run.conversation_id),
        this.api.specificationTitle(run.specification_id),
      ]);
      const notification: AgentNotification = {
        id: runId,
        conversationId: run.conversation_id,
        specificationId: run.specification_id,
        specificationTitle,
        scope: discussion.conversation.scope,
        title: discussion.conversation.title,
        detail: completionDetail(action.intent, action.intent === "RequestEdit" ? proposal : null),
        recordedAt: this.now(),
      };
      this.set({
        notifications: [notification, ...this.current.notifications],
        failure: null,
        announcement: `${notification.detail}: ${notification.title}`,
      });
    } catch (error: unknown) {
      // A run seen working whose end was not read stays watched: the next notice for it reads again.
      if (wasWatched) {
        this.settled.delete(runId);
        this.watched.add(runId);
      }
      this.set({ failure: `A finished agent run could not be read: ${describeFailure(error)}` });
    }
  }

  private set(change: Partial<NotificationsSnapshot>): void {
    this.current = { ...this.current, ...change };
    for (const listener of this.listeners) listener();
  }
}

const minuteMilliseconds = 60_000;
const hourMilliseconds = 60 * minuteMilliseconds;
const dayMilliseconds = 24 * hourMilliseconds;

/** Local midnight of an instant, in milliseconds since the Unix epoch. */
function startOfLocalDay(instant: number): number {
  const date = new Date(instant);
  return new Date(date.getFullYear(), date.getMonth(), date.getDate()).getTime();
}

/**
 * How long ago a result was recorded, in words ("Just now", "5 minutes ago", "3 hours ago",
 * "Yesterday", "2 days ago"), for the row; its full date and time is the tooltip. From a day on,
 * days are calendar days, as the message headers count them.
 */
export function notificationAge(recordedAt: number, now: number): string {
  const elapsed = Math.max(0, now - recordedAt);
  const words = new Intl.RelativeTimeFormat(undefined, { numeric: "auto" });
  const sentence = (text: string) => text.charAt(0).toLocaleUpperCase() + text.slice(1);
  if (elapsed < minuteMilliseconds) return "Just now";
  if (elapsed < hourMilliseconds) return words.format(-Math.floor(elapsed / minuteMilliseconds), "minute");
  if (elapsed < dayMilliseconds) return words.format(-Math.floor(elapsed / hourMilliseconds), "hour");
  // Rounded: a day across a daylight saving change is 23 or 25 hours long.
  const days = Math.round((startOfLocalDay(now) - startOfLocalDay(recordedAt)) / dayMilliseconds);
  return sentence(words.format(-days, "day"));
}
