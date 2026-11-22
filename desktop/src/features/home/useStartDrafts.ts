import { useCallback, useEffect, useMemo, useRef, useState } from "react";

import { useWorkbenchData } from "../../app/workbenchData";
import type { Draft } from "../../generated/bindings";
import { listDrafts, projectOwner, startChatDraft } from "../../ipc/composer";
import { describeFailure } from "../../ipc/host";

/** How many saved composers the core returns per page (`list_drafts`); fewer means the last page. */
const draftPageSize = 50;

/** The start composer of one project: its unposted project discussion, or why it could not be opened. */
export type StartDraft = { kind: "ready"; draft: Draft } | { kind: "failed"; failure: string };

/** The start composers of the projects chosen on Home, for the window's lifetime. */
export interface StartDrafts {
  /** The project's start composer, `undefined` while it is being opened (after {@link open}). */
  of: (projectId: string) => StartDraft | undefined;
  /** Opens the project's saved or new composer, retrying a previous failure when explicitly opened. */
  open: (projectId: string) => void;
  /** The project's start composer posted: the next start is a new unposted discussion. */
  posted: (projectId: string, draftId: string) => void;
}

/**
 * The start composer of each project chosen on Home (REQ-076.4): an unposted project discussion,
 * so its text is the core's draft and survives navigation and restart. Opening a project's
 * composer takes the unposted project discussion the core lists first (`list_drafts`, unposted
 * ones first), and starts a new one (`start_chat_draft`) only when there is none. A new composer
 * is not saved until it has text. After posting, the discussion keeps its draft as its reply
 * composer and the project's next start is a new unposted discussion.
 */
export function useStartDrafts(): StartDrafts {
  const { ready } = useWorkbenchData();
  const [drafts, setDrafts] = useState<ReadonlyMap<string, StartDraft>>(() => new Map());
  const opening = useRef(new Set<string>());
  const [requested, setRequested] = useState<ReadonlySet<string>>(() => new Set());

  useEffect(() => {
    if (!ready) return;
    for (const projectId of requested) {
      if (drafts.has(projectId) || opening.current.has(projectId)) continue;
      opening.current.add(projectId);
      void openStartDraft(projectId).then((result) => {
        opening.current.delete(projectId);
        setDrafts((held) => new Map(held).set(projectId, result));
      });
    }
  }, [ready, requested, drafts]);

  const of = useCallback((projectId: string) => drafts.get(projectId), [drafts]);
  const open = useCallback((projectId: string) => {
    setDrafts((held) => {
      if (held.get(projectId)?.kind !== "failed") return held;
      const next = new Map(held);
      next.delete(projectId);
      return next;
    });
    setRequested((held) => (held.has(projectId) ? held : new Set(held).add(projectId)));
  }, []);
  const posted = useCallback((projectId: string, draftId: string) => {
    setDrafts((held) => {
      const current = held.get(projectId);
      if (current?.kind !== "ready" || current.draft.id !== draftId) return held;
      const next = new Map(held);
      next.delete(projectId);
      return next;
    });
  }, []);
  return useMemo(() => ({ of, open, posted }), [of, open, posted]);
}

async function openStartDraft(projectId: string): Promise<StartDraft> {
  const owner = projectOwner(projectId);
  try {
    let after = "";
    for (;;) {
      const page = await listDrafts(owner, after);
      const unposted = page.find((draft) => draft.conversation_id === null);
      if (unposted !== undefined) return { kind: "ready", draft: unposted };
      const last = page.at(-1);
      if (last === undefined || page.length < draftPageSize) break;
      after = last.id;
    }
    return { kind: "ready", draft: await startChatDraft(owner, crypto.randomUUID()) };
  } catch (error: unknown) {
    return { kind: "failed", failure: `The composer could not be opened: ${describeFailure(error)}` };
  }
}
