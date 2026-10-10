import { type ReactNode, createContext, useContext, useEffect, useMemo, useRef, useState } from "react";

import { useWorkbenchData } from "../../app/workbenchData";
import type { AgentQuestionDraft, AgentRun } from "../../generated/bindings";
import {
  answerAgentQuestions,
  listAgentQuestionDrafts,
  readAgentQuestionDraft,
  saveAgentQuestionDraft,
} from "../../ipc/agentRuns";
import { describeFailure } from "../../ipc/host";
import { type QuestionDeps, QuestionSession, questionKey } from "./questionSession";
import { isActiveStatus } from "./runPresentation";

const hostDeps: QuestionDeps = {
  api: {
    save: saveAgentQuestionDraft,
    read: readAgentQuestionDraft,
    answer: answerAgentQuestions,
  },
  later: (action, milliseconds) => {
    const timer = window.setTimeout(action, milliseconds);
    return () => {
      window.clearTimeout(timer);
    };
  },
};

/**
 * The question sessions of this window, one per question request, kept for the window's lifetime.
 * Typed answers therefore survive navigation between discussions, panes and cards, as the native
 * app's sessions do, and every presentation of a run shows the same session.
 */
export class QuestionRegistry {
  private readonly sessions = new Map<string, QuestionSession>();

  constructor(private readonly deps: QuestionDeps = hostDeps) {}

  /** Applies the core's drafts of the active `run`: shows the sessions of its requests, creating those not seen yet. */
  sync(run: AgentRun, drafts: readonly AgentQuestionDraft[]): QuestionSession[] {
    const active = isActiveStatus(run.status);
    const known = new Set(drafts.map((draft) => questionKey(draft.run_id, draft.request.request_id)));
    for (const session of this.sessions.values()) {
      if (session.key.startsWith(`${run.run_id}/`) && !known.has(session.key)) session.runChanged(active);
    }
    return drafts.map((draft) => {
      const key = questionKey(draft.run_id, draft.request.request_id);
      let session = this.sessions.get(key);
      if (session === undefined) {
        session = new QuestionSession(draft, this.deps);
        this.sessions.set(key, session);
      }
      session.refresh(draft, active);
      return session;
    });
  }

  /** The run's provider turn ended: its requests are no longer live, and their unsaved answers stay retained. */
  runEnded(runId: string): void {
    for (const session of this.sessions.values()) {
      if (session.key.startsWith(`${runId}/`)) session.runChanged(false);
    }
  }

  /** Saves every session's unsaved answers, for a window that is going away. */
  flushAll(): Promise<unknown> {
    return Promise.all([...this.sessions.values()].map((session) => session.flush()));
  }

  /** Saves every session's answers before quitting and tells whether every answer was saved. */
  async prepareToQuit(): Promise<boolean> {
    await this.flushAll();
    return [...this.sessions.values()].every((session) => !session.getSnapshot().hasUnsavedInput);
  }
}

const QuestionRegistryContext = createContext<QuestionRegistry | null>(null);

/** The window's question sessions. */
export function useQuestionRegistry(): QuestionRegistry {
  const registry = useContext(QuestionRegistryContext);
  if (registry === null) throw new Error("useQuestionRegistry needs a QuestionSessionsProvider");
  return registry;
}

/** Provides the window's question sessions and saves them when the window hides or closes. */
export function QuestionSessionsProvider({ children }: { children: ReactNode }) {
  const registry = useMemo(() => new QuestionRegistry(), []);
  useEffect(() => {
    // Best effort: the pause's save has normally run long before; this covers the last one.
    const save = () => {
      void registry.flushAll();
    };
    const onVisibility = () => {
      if (document.visibilityState === "hidden") save();
    };
    window.addEventListener("pagehide", save);
    document.addEventListener("visibilitychange", onVisibility);
    return () => {
      window.removeEventListener("pagehide", save);
      document.removeEventListener("visibilitychange", onVisibility);
    };
  }, [registry]);
  return <QuestionRegistryContext.Provider value={registry}>{children}</QuestionRegistryContext.Provider>;
}

/**
 * The question sessions of the run `run` while its provider turn is in progress: its retained
 * requests, read again when the run's state or its live request changes. Reading a retained
 * question never restarts its provider or submits what was typed.
 */
export function useQuestionSessions(run: AgentRun | null): {
  sessions: readonly QuestionSession[];
  failure: string | null;
} {
  const registry = useContext(QuestionRegistryContext);
  if (registry === null) throw new Error("useQuestionSessions needs a QuestionSessionsProvider");
  const { ready } = useWorkbenchData();
  const [read, setRead] = useState<{
    key: string;
    sessions: readonly QuestionSession[];
    failure: string | null;
  } | null>(null);
  const latest = useRef(run);
  useEffect(() => {
    latest.current = run;
  });
  const runId = run?.run_id ?? null;
  const active = run !== null && isActiveStatus(run.status);
  const key =
    run === null || !active ? null : `${run.run_id}/${run.status}/${run.question_request?.request_id ?? ""}`;

  useEffect(() => {
    if (runId !== null && !active) registry.runEnded(runId);
  }, [registry, runId, active]);

  useEffect(() => {
    const shown = latest.current;
    if (!ready || runId === null || key === null || shown === null) return;
    let current = true;
    listAgentQuestionDrafts(runId).then(
      (drafts) => {
        if (current) setRead({ key, sessions: registry.sync(shown, drafts), failure: null });
      },
      (error: unknown) => {
        if (current) setRead({ key, sessions: [], failure: describeFailure(error) });
      },
    );
    return () => {
      current = false;
    };
  }, [ready, registry, runId, key]);

  if (key === null || read?.key !== key) return { sessions: [], failure: null };
  return { sessions: read.sessions, failure: read.failure };
}
