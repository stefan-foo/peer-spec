import { type ReactNode, createContext, useContext, useEffect, useMemo, useSyncExternalStore } from "react";

import type { AgentRun, Draft, SubmitReceipt } from "../../generated/bindings";
import {
  addDraftExcerptReply,
  composerStateForDraft,
  locateExtensionCommands,
  locatePeerTokens,
  locateReferences,
  locateSkillMentions,
  readDraft,
  refinePrompt,
  removeDraftExcerptReply,
  saveComposerPreferences,
  saveDraft,
  setDraftVisibility,
  submissionReceipt,
  submitAndAct,
  submitDesignScreen,
  prepareSkillMentions,
  updateDraftExcerptReplyNote,
} from "../../ipc/composer";
import {
  agentAction,
  beginAgentAction,
  compactAgentContext,
  dismissRunFailure,
  findAgentRun,
  latestHumanMessage,
  resetAgentContext,
  stopAgent,
} from "../../ipc/agentRuns";
import { addDraftAttachment, removeDraftAttachment } from "../../ipc/attachments";
import { conversationSnapshot } from "../../ipc/discussions";
import { editFollowUp, queueFollowUp } from "../../ipc/followUps";
import { takeBackQueuedEdit } from "../../ipc/editingActivity";
import { cancelOperation } from "../../ipc/projects";
import {
  type ComposerApi,
  type ComposerDeps,
  type ComposerSnapshot,
  ComposerSession,
  draftOwner,
} from "./composerSession";

const hostApi: ComposerApi = {
  submitAndAct,
  submitDesignScreen,
  submissionReceipt,
  queueFollowUp,
  editFollowUp,
  takeBackQueuedEdit,
  saveDraft,
  addDraftAttachment,
  removeDraftAttachment,
  addDraftExcerptReply,
  updateDraftExcerptReplyNote,
  removeDraftExcerptReply,
  readDraft,
  saveComposerPreferences,
  setDraftVisibility,
  composerStateForDraft,
  conversationSnapshot,
  latestHumanMessage,
  beginAgentAction,
  findAgentRun,
  agentAction,
  dismissRunFailure,
  resetAgentContext,
  compactAgentContext,
  stopAgent,
  locateSkillMentions,
  locateExtensionCommands,
  locatePeerTokens,
  locateReferences,
  prepareSkillMentions,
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
  private readonly admissionObservers = new Set<(draftId: string, run: AgentRun) => void>();
  private readonly deps: ComposerDeps;

  constructor(deps: ComposerDeps = hostDeps) {
    this.deps = {
      ...deps,
      posted: (draftId, receipt) => {
        for (const observer of this.observers) observer(draftId, receipt);
      },
      admitted: (draftId, run) => {
        for (const observer of this.admissionObservers) observer(draftId, run);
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

  /** Has `observer` told about every turn any session of this window had the core admit for Continue conversation. */
  observeAdmitted(observer: (draftId: string, run: AgentRun) => void): () => void {
    this.admissionObservers.add(observer);
    return () => {
      this.admissionObservers.delete(observer);
    };
  }

  /** The session of `draft`, created (and its saved text read) on first use. */
  session(draft: Draft): ComposerSession {
    let found = this.sessions.get(draft.id);
    if (found === undefined) {
      found = new ComposerSession(draft, this.deps, draftOwner(draft));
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

  /**
   * Saves every session before quitting and tells whether nothing would be lost: no unsaved text or
   * choice, no submission whose outcome is unknown, no file still being added and no explicit agent action the core has not
   * acknowledged (what the native app checks before it quits).
   */
  async prepareToQuit(): Promise<boolean> {
    await this.saveAll();
    return [...this.sessions.values()].every((session) => {
      const snapshot = session.getSnapshot();
      return (
        !snapshot.unsaved &&
        !snapshot.submissionPending &&
        snapshot.pendingAction === null &&
        snapshot.pendingAttachments.length === 0
      );
    });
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
