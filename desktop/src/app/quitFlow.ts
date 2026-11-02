import type { InstallOutcome, ShutdownReport } from "../generated/bindings";
import { describeFailure } from "../ipc/host";

/**
 * The quit flow (T3.5, REQ-046.5), in the order of the native app's lifecycle gate
 * (`PeerSpecLifecycle.swift`): ask the core what quitting would interrupt, ask the person when
 * anything is in flight, stop every agent, save the window's drafts, stop again (a submission
 * admitted meanwhile), then release the data directory and exit. Every step waits on the core's
 * answer; nothing is inferred from timing, and the release waits on the core's own bound.
 *
 * Quit, Ctrl+Q (Cmd+Q) and closing the main window on Windows and Linux all start it
 * ({@link QuitFlow.request}); SPEC-013 starts the same flow before an update installs (D10), with
 * the purpose `update`: the same warning, bounded stop and draft saving, worded for the update, and
 * a last step that installs instead of only releasing and exiting.
 */

/** Why the flow runs: the person quits, or an update that is ready installs and restarts the application. */
export type QuitPurpose = "quit" | "update";

/** What the quit warning tells the person, worded from the core's report only. */
export interface QuitWarning {
  /** Running turns or editing jobs exist, so confirming stops agent sessions and pauses their queues. */
  stopsAgents: boolean;
  title: string;
  message: string;
  /** One line per kind of work that quitting stops, pauses or interrupts. */
  lines: string[];
  confirmLabel: string;
}

function count(number: number, singular: string, plural: string): string {
  return number === 1 ? `1 ${singular}` : `${String(number)} ${plural}`;
}

/** The warning for `report`, or `null` when nothing is in flight and quitting needs no question. */
export function quitWarning(report: ShutdownReport, purpose: QuitPurpose = "quit"): QuitWarning | null {
  if (!report.requires_agent_stop && report.idle) return null;
  const lines: string[] = [];
  if (report.running_turns.length > 0) {
    lines.push(`${count(report.running_turns.length, "agent turn", "agent turns")} will be stopped.`);
  }
  const runningJobs = report.editing_queues.reduce((sum, queue) => sum + queue.running_job_ids.length, 0);
  if (runningJobs > 0) {
    lines.push(
      `${count(runningJobs, "running editing request", "running editing requests")} will be stopped.`,
    );
  }
  const queuedJobs = report.editing_queues.reduce((sum, queue) => sum + queue.queued_job_ids.length, 0);
  if (queuedJobs > 0) {
    lines.push(
      `${count(queuedJobs, "queued editing request", "queued editing requests")} will be paused, not cancelled, until you resume them.`,
    );
  }
  if (report.git_checkouts.length > 0) {
    lines.push(
      `${count(report.git_checkouts.length, "Git operation", "Git operations")} will be interrupted.`,
    );
  }
  if (report.source_operations.length > 0) {
    lines.push(
      `${count(report.source_operations.length, "source change", "source changes")} being applied will be interrupted and need recovery.`,
    );
  }
  if (report.submissions_in_flight.length > 0) {
    lines.push(
      `${count(report.submissions_in_flight.length, "message", "messages")} still being sent will be interrupted.`,
    );
  }
  if (report.refinements_in_flight > 0) {
    lines.push("A prompt refinement will be cancelled.");
  }
  if (report.operations.length > 0) {
    lines.push(
      `${count(report.operations.length, "background operation", "background operations")} will be cancelled.`,
    );
  }
  if (report.unsaved_drafts.length > 0) {
    lines.push(
      `${count(report.unsaved_drafts.length, "draft", "drafts")} held only in memory will be saved if they contain text.`,
    );
  }
  const stopsAgents = report.requires_agent_stop;
  const subject = purpose === "update" ? "Installing the update quits Peer Spec and" : "Quitting";
  const action = purpose === "update" ? "update" : "quit";
  return {
    stopsAgents,
    title: stopsAgents ? "Agent sessions are still working." : "Peer Spec is still working.",
    message: stopsAgents
      ? `${subject} stops the active sessions. Your discussions and saved work will remain available.`
      : `${subject} interrupts the work below. Your discussions and saved work will remain available.`,
    lines,
    confirmLabel: stopsAgents
      ? `Stop sessions and ${action}`
      : `${purpose === "update" ? "Update" : "Quit"} anyway`,
  };
}

/** A step of the flow that failed; the application keeps running. */
export interface QuitFailure {
  title: string;
  message: string;
  /** The data directory could not be released: quitting anyway is offered, since exiting releases it. */
  mayQuitAnyway: boolean;
  /** False once the data directory is released: the application can only quit. */
  mayKeepWorking: boolean;
}

/** Where the flow is. */
export type QuitStage =
  | { kind: "idle" }
  | { kind: "checking" }
  | { kind: "confirming"; warning: QuitWarning }
  /** Stopping agents, saving drafts and releasing; `warned` when the person confirmed a warning. */
  | { kind: "quitting"; warned: boolean; purpose: QuitPurpose }
  /** Some draft text could not be saved: keep working to retry, or quit (or update) without it. */
  | { kind: "unsavedDrafts"; purpose: QuitPurpose }
  | { kind: "failed"; failure: QuitFailure };

/** What the flow calls; the host commands and the window's sessions in the application. */
export interface QuitDeps {
  prepareShutdown: () => Promise<ShutdownReport>;
  stopAllAgents: () => Promise<unknown>;
  /** Saves the window's drafts and answers; resolves whether nothing would be lost. */
  prepareDrafts: () => Promise<boolean>;
  /** Releases the data directory and exits; settles only when the release failed. */
  releaseAndQuit: () => Promise<unknown>;
  /**
   * Prepares the installer of the ready update, releases the data directory, starts the installer
   * and exits. Rejects when the installer could not be prepared or the release failed (storage
   * stays open); resolves `not_started` when the installer did not start after the release.
   */
  installUpdate: () => Promise<InstallOutcome>;
  /** Exits at once; the process exit releases the data directory. */
  quitNow: () => Promise<unknown>;
}

const notStopped = (error: unknown): QuitFailure => ({
  title: "The agent has not confirmed it stopped.",
  message: describeFailure(error),
  mayQuitAnyway: false,
  mayKeepWorking: true,
});

/** The quit flow of the main window. A view reads {@link getSnapshot} through `subscribe`. */
export class QuitFlow {
  private stage: QuitStage = { kind: "idle" };
  private purpose: QuitPurpose = "quit";
  private readonly listeners = new Set<() => void>();

  constructor(private readonly deps: QuitDeps) {}

  readonly subscribe = (listener: () => void): (() => void) => {
    this.listeners.add(listener);
    return () => {
      this.listeners.delete(listener);
    };
  };

  readonly getSnapshot = (): QuitStage => this.stage;

  private set(stage: QuitStage): void {
    this.stage = stage;
    for (const listener of this.listeners) listener();
  }

  /** Starts the flow; a request while it runs or asks is the same request, whatever its purpose. */
  request(purpose: QuitPurpose = "quit"): void {
    if (this.stage.kind !== "idle") return;
    this.purpose = purpose;
    void this.check();
  }

  private async check(): Promise<void> {
    this.set({ kind: "checking" });
    let report: ShutdownReport;
    try {
      report = await this.deps.prepareShutdown();
    } catch (error: unknown) {
      this.set({
        kind: "failed",
        failure: {
          title: "Unable to check active sessions",
          message: describeFailure(error),
          mayQuitAnyway: false,
          mayKeepWorking: true,
        },
      });
      return;
    }
    const warning = quitWarning(report, this.purpose);
    if (warning === null) {
      await this.stopAndSave(false);
    } else {
      this.set({ kind: "confirming", warning });
    }
  }

  /** The person confirmed the warning. */
  confirm(): void {
    if (this.stage.kind !== "confirming") return;
    void this.stopAndSave(true);
  }

  /** Keep working: leaves the warning or failure; nothing was stopped by asking. */
  cancel(): void {
    if (
      this.stage.kind === "confirming" ||
      this.stage.kind === "unsavedDrafts" ||
      (this.stage.kind === "failed" && this.stage.failure.mayKeepWorking)
    ) {
      this.set({ kind: "idle" });
    }
  }

  /** Quit without the draft text that could not be saved. */
  quitWithoutSaving(): void {
    if (this.stage.kind !== "unsavedDrafts") return;
    void this.release(true);
  }

  /** Quit although the data directory could not be released. */
  quitAnyway(): void {
    if (this.stage.kind !== "failed" || !this.stage.failure.mayQuitAnyway) return;
    this.set({ kind: "quitting", warned: true, purpose: this.purpose });
    void this.deps.quitNow();
  }

  private async stopAndSave(warned: boolean): Promise<void> {
    this.set({ kind: "quitting", warned, purpose: this.purpose });
    try {
      await this.deps.stopAllAgents();
    } catch (error: unknown) {
      this.set({ kind: "failed", failure: notStopped(error) });
      return;
    }
    const saved = await this.deps.prepareDrafts().catch(() => false);
    // A submission admitted while the drafts were saved may have started a turn: stop it too.
    try {
      await this.deps.stopAllAgents();
    } catch (error: unknown) {
      this.set({ kind: "failed", failure: notStopped(error) });
      return;
    }
    if (!saved) {
      this.set({ kind: "unsavedDrafts", purpose: this.purpose });
      return;
    }
    await this.release(warned);
  }

  private async release(warned: boolean): Promise<void> {
    this.set({ kind: "quitting", warned, purpose: this.purpose });
    const installing = this.purpose === "update";
    try {
      if (!installing) {
        await this.deps.releaseAndQuit();
        return;
      }
      const outcome = await this.deps.installUpdate();
      if (outcome.kind === "not_started") {
        this.set({
          kind: "failed",
          failure: {
            title: "The update could not be installed.",
            message: `${outcome.message} Peer Spec closed its data folder and needs to quit.`,
            mayQuitAnyway: true,
            mayKeepWorking: false,
          },
        });
      }
    } catch (error: unknown) {
      this.set({
        kind: "failed",
        failure: {
          title: installing
            ? "The update could not be installed."
            : "Peer Spec could not finish closing its data folder.",
          message: `${describeFailure(error)} Quitting releases the folder.`,
          mayQuitAnyway: true,
          mayKeepWorking: true,
        },
      });
    }
  }
}
