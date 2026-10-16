import { useEffect, useMemo, useRef, useState } from "react";
import { entityKeys } from "../../app/entityCache";
import { useCoalescedRead } from "../../app/useCoalescedRead";
import { useWorkbenchData } from "../../app/workbenchData";
import type { Message } from "../../generated/bindings";
import { conversationWorkSteps } from "../../ipc/agentRuns";
import { describeFailure } from "../../ipc/host";
import { type WorkLineModel, workLineModel } from "../agent/workLineModel";
import { isActiveStatus } from "../agent/runPresentation";
import { useAgentRun } from "../agent/useRunData";

/**
 * The work lines of a transcript's agent answers. Local answers use their run identity as message
 * identity (core output commit); peers have no local run. `working` is your agent's turn in
 * progress that has not answered yet (no message has its run's identity), shown as the message its
 * answer will become (SPEC-018 REQ-114.7); `null` when none is. `reasoning` is the
 * reasoning level of each of your own agent's answers, by message identity (REQ-113.3).
 */
export function useTranscriptWork(conversationId: string | null, messages: readonly Message[] | undefined) {
  const { cache } = useWorkbenchData();
  const runs = useRef<{ id: string; ids: ReadonlySet<string> } | null>(null);
  const [state, setState] = useState<{
    id: string;
    work: ReadonlyMap<string, WorkLineModel>;
    reasoning: ReadonlyMap<string, string>;
    working: { runId: string; work: WorkLineModel } | null;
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
      const reasoning = new Map(
        (messages ?? []).flatMap((message) => {
          const run =
            message.person.is_self && message.author !== "LocalHuman" ? byRun.get(message.id) : undefined;
          return run === undefined ? [] : [[message.id, run.reasoning_effort] as const];
        }),
      );
      const answered = new Set((messages ?? []).map((message) => message.id));
      const running = batch.find((run) => isActiveStatus(run.status) && !answered.has(run.run_id));
      const working =
        running === undefined
          ? null
          : { runId: running.run_id, work: workLineModel(running.status, running.steps, Date.now()) };
      if (current()) {
        runs.current = { id, ids: new Set(byRun.keys()) };
        setState({ id, work: new Map(entries), reasoning, working, failure: null });
      }
    } catch (error: unknown) {
      if (current())
        setState({
          id,
          work: new Map(),
          reasoning: new Map(),
          working: null,
          failure: describeFailure(error),
        });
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
  const current = state?.id === conversationId ? state : null;
  const { run, failure } = useAgentRun(current?.working?.runId ?? null);
  return useMemo(() => {
    if (current === null) return null;
    const working = current.working;
    if (working === null || run === null || run.run_id !== working.runId)
      return failure === null ? current : { ...current, failure: current.failure ?? failure };
    return {
      ...current,
      failure: current.failure ?? failure,
      working: {
        ...working,
        work: {
          ...working.work,
          interim:
            isActiveStatus(run.status) && run.provisional_text.trim() !== "" ? run.provisional_text : null,
        },
      },
    };
  }, [current, run, failure]);
}
