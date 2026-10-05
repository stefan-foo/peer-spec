import { type ReactNode, createContext, useContext, useEffect, useMemo, useSyncExternalStore } from "react";

import type { Draft, SubmitReceipt } from "../../generated/bindings";
import {
  composerState,
  composerStateForDraft,
  locateSkillMentions,
  readDraft,
  refinePrompt,
  saveComposerPreferences,
  saveDraft,
  submissionReceipt,
  submitAndAct,
  validateSkillMentions,
} from "../../ipc/composer";
import { conversationSnapshot } from "../../ipc/discussions";
import { cancelOperation } from "../../ipc/projects";
import {
  type ComposerApi,
  type ComposerDeps,
  type ComposerSnapshot,
  ComposerSession,
} from "./composerSession";

const hostApi: ComposerApi = {
  submitAndAct,
  submissionReceipt,
  saveDraft,
  readDraft,
  saveComposerPreferences,
  composerState,
  composerStateForDraft,
  activeRunId: async (conversationId) => (await conversationSnapshot(conversationId)).active_run_id,
  locateSkillMentions,
  validateSkillMentions,
  refinePrompt,
  cancelOperation,
};

const hostDeps: ComposerDeps = {
  api: hostApi,
  newId: () => crypto.randomUUID(),
  later: (action, milliseconds) => {
    const timer = window.setTimeout(action, milliseconds);
    return () => {
      window.clearTimeout(timer);
    };
  },
};

/**
 * The composer sessions of this window, one per draft, kept for the window's lifetime. Unsent
 * text, a running refinement and a retained submission therefore survive navigation between
 * discussions, panes and cards, as the native app's sessions do.
 */
export class ComposerRegistry {
  private readonly sessions = new Map<string, ComposerSession>();
  private readonly observers = new Set<(draftId: string, receipt: SubmitReceipt) => void>();
  private readonly deps: ComposerDeps;

  constructor(deps: ComposerDeps = hostDeps) {
    this.deps = {
      ...deps,
      posted: (draftId, receipt) => {
        for (const observer of this.observers) observer(draftId, receipt);
      },
    };
  }

  /** Has `observer` told about every submission any session of this window had recorded. Returns what removes it. */
  observePosted(observer: (draftId: string, receipt: SubmitReceipt) => void): () => void {
    this.observers.add(observer);
    return () => {
      this.observers.delete(observer);
    };
  }

  /** The session of `draft`, created (and its saved text read) on first use. */
  session(draft: Draft): ComposerSession {
    let found = this.sessions.get(draft.id);
    if (found === undefined) {
      found = new ComposerSession(draft, this.deps, draft.specification_id);
      this.sessions.set(draft.id, found);
      void found.load();
    }
    return found;
  }

  /** The state of the session of `draftId`, if one was opened in this window. */
  peek(draftId: string): ComposerSnapshot | undefined {
    return this.sessions.get(draftId)?.getSnapshot();
  }

  /** Saves what every session holds unsaved, for a window that is going away. */
  saveAll(): Promise<unknown> {
    return Promise.all([...this.sessions.values()].map((session) => session.save()));
  }
}

const ComposerRegistryContext = createContext<ComposerRegistry | null>(null);

/** Provides the window's composer sessions and saves them when the window hides or closes. */
export function ComposerSessionsProvider({ children }: { children: ReactNode }) {
  const registry = useMemo(() => new ComposerRegistry(), []);
  useEffect(() => {
    // Best effort: the autosave has normally saved long before; this covers the last pause.
    const save = () => {
      void registry.saveAll();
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
  return <ComposerRegistryContext.Provider value={registry}>{children}</ComposerRegistryContext.Provider>;
}

/** The window's composer sessions. */
export function useComposerRegistry(): ComposerRegistry {
  const registry = useContext(ComposerRegistryContext);
  if (registry === null) throw new Error("useComposerRegistry needs a ComposerSessionsProvider");
  return registry;
}

/** The composer session of `draft`. */
export function useComposerSession(draft: Draft): ComposerSession {
  return useComposerRegistry().session(draft);
}

/** The session's current state, rendered again whenever it changes. */
export function useComposerSnapshot(session: ComposerSession): ComposerSnapshot {
  return useSyncExternalStore(session.subscribe, session.getSnapshot);
}
