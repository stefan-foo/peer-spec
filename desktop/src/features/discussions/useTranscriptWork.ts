import { useEffect, useRef, useState } from "react";
import { entityKeys } from "../../app/entityCache";
import { useCoalescedRead } from "../../app/useCoalescedRead";
import { useWorkbenchData } from "../../app/workbenchData";
import type { Message } from "../../generated/bindings";
import { conversationWorkSteps } from "../../ipc/agentRuns";
import { describeFailure } from "../../ipc/host";
import { type WorkLineModel, workLineModel } from "../agent/workLineModel";

/** Local answers use their run identity as message identity (core output commit); peers have no local run. */
export function useTranscriptWork(conversationId: string | null, messages: readonly Message[] | undefined) {
  const { cache } = useWorkbenchData();
  const runs = useRef<{ id: string; ids: ReadonlySet<string> } | null>(null);
  const [state, setState] = useState<{
    id: string;
    work: ReadonlyMap<string, WorkLineModel>;
    failure: string | null;
  } | null>(null);
  const refresh = useCoalescedRead(conversationId, entityKeys.conversation, async (id, current) => {
    try {
      const batch = await conversationWorkSteps(id);
      const byRun = new Map(batch.map((run) => [run.run_id, run]));
      const entries = (messages ?? [])
        .filter((message) => message.author !== "LocalHuman")
        .map((message) => {
          const run = message.person.is_self ? byRun.get(message.id) : undefined;
          return [message.id, workLineModel(run?.status ?? null, run?.steps ?? null, Date.now())] as const;
        });
      if (current()) {
        runs.current = { id, ids: new Set(byRun.keys()) };
        setState({ id, work: new Map(entries), failure: null });
      }
    } catch (error: unknown) {
      if (current()) setState({ id, work: new Map(), failure: describeFailure(error) });
    }
  });
  useEffect(() => {
    refresh();
  }, [messages, refresh]);
  useEffect(
    () =>
      cache.observeNotices((notices) => {
        if (
          notices.some(
            ({ kind }) =>
              typeof kind === "object" &&
              "RunChanged" in kind &&
              runs.current?.id === conversationId &&
              runs.current.ids.has(kind.RunChanged.run_id),
          )
        )
          refresh();
      }),
    [conversationId, cache, refresh],
  );
  return state?.id === conversationId ? state : null;
}
