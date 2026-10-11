import { useEffect, useState } from "react";
import { entityKeys } from "../../app/entityCache";
import { useCoalescedRead } from "../../app/useCoalescedRead";
import { useWorkbenchData } from "../../app/workbenchData";
import type { Message } from "../../generated/bindings";
import { findAgentRun, runWorkSteps } from "../../ipc/agentRuns";
import { describeFailure } from "../../ipc/host";
import { type WorkLineModel, workLineModel } from "../agent/workLineModel";

/** Local answers use their run identity as message identity (core output commit); peers have no local run. */
export function useTranscriptWork(conversationId: string | null, messages: readonly Message[] | undefined) {
  const { cache } = useWorkbenchData();
  const [state, setState] = useState<{
    id: string;
    work: ReadonlyMap<string, WorkLineModel>;
    failure: string | null;
  } | null>(null);
  const refresh = useCoalescedRead(conversationId, entityKeys.conversation, async (id, current) => {
    try {
      const entries = await Promise.all(
        (messages ?? [])
          .filter((message) => message.author !== "LocalHuman")
          .map(async (message) => {
            const run = message.person.is_self ? await findAgentRun(message.id) : null;
            const steps = run === null ? null : await runWorkSteps(run.run_id);
            return [message.id, workLineModel(run?.status ?? null, steps, Date.now())] as const;
          }),
      );
      if (current()) setState({ id, work: new Map(entries), failure: null });
    } catch (error: unknown) {
      if (current()) setState({ id, work: new Map(), failure: describeFailure(error) });
    }
  });
  useEffect(() => {
    refresh();
    const stops = (messages ?? [])
      .filter((message) => message.author !== "LocalHuman" && message.person.is_self)
      .map((message) => cache.subscribe(entityKeys.run(message.id), refresh));
    return () => {
      for (const stop of stops) stop();
    };
  }, [messages, cache, refresh]);
  return state?.id === conversationId ? state : null;
}
