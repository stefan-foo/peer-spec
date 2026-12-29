import { useEffect, useMemo, useRef, useState } from "react";
import { entityKeys } from "../../app/entityCache";
import { useCoalescedRead } from "../../app/useCoalescedRead";
import { useWorkbenchData } from "../../app/workbenchData";
import type { AgentRun, CompanionState, ConversationRunWorkSteps, Message } from "../../generated/bindings";
import { conversationWorkSteps } from "../../ipc/agentRuns";
import { describeFailure } from "../../ipc/host";
import { type WorkLineModel, workLineModel } from "../agent/workLineModel";
import { isActiveStatus, isDismissibleFailure } from "../agent/runPresentation";
import { useAgentRun } from "../agent/useRunData";

/** Retained work evidence and the most recently admitted turn awaiting its posted answer. */
interface TranscriptWork {
  id: string;
  work: ReadonlyMap<string, WorkLineModel>;
  reasoning: ReadonlyMap<string, string>;
  runs: ReadonlyMap<string, ConversationRunWorkSteps>;
  runId: string | null;
  failure: string | null;
}

const noWork: ReadonlyMap<string, WorkLineModel> = new Map();
const noReasoning: ReadonlyMap<string, string> = new Map();
const noRuns: ReadonlyMap<string, ConversationRunWorkSteps> = new Map();

/**
 * The work of posted answers and the admitted personal turn awaiting its answer. `activeRunId`
 * comes from the conversation snapshot, so its run is followed before any work step is reported.
 * Batch evidence is retained on failure. A completed turn remains until its answer arrives, with
 * its actual settled state and no duplicate provisional answer. No start time is inferred.
 *
 * A turn that ended with an error stays as the failed state of its work line (`working.work.failure`,
 * with the run's `status`), and a turn followed here that stopped as its neutral "Stopped" line
 * (`working.work.stopped`, told by status, not by error), until a later turn or an answer replaces it. `latestRunId` (the snapshot's
 * newest personal run) is followed when no admitted turn is, so the failure is still shown after a
 * restart. Its live status also shows a retry that has started since the conversation snapshot. A
 * completed turn seen only through that latest identity stays with its posted answer. A remembered turn that is no
 * longer the newest (`latestRunId` moved on) and has ended is superseded and not followed.
 *
 * `second` is the discussion's second agent: `secondWorking` is its run in progress and `secondFailed`
 * its failed answer or reading. The batch holds its runs too, so they are kept apart from the main turn.
 */
export function useTranscriptWork(
  conversationId: string | null,
  messages: readonly Message[] | undefined,
  activeRunId: string | null = null,
  latestRunId: string | null = null,
  second: CompanionState | null = null,
) {
  const { cache } = useWorkbenchData();
  const knownRuns = useRef<{ id: string; ids: ReadonlySet<string> } | null>(null);
  const [state, setState] = useState<TranscriptWork | null>(null);
  const secondRunId = second?.working_run_id ?? null;
  const refresh = useCoalescedRead(conversationId, entityKeys.conversation, async (id, current) => {
    // Remember the admitted identity independently of the batch read, including while it fails.
    if (activeRunId !== null && current())
      setState((previous) =>
        previous?.id === id && previous.runId === activeRunId
          ? previous
          : {
              id,
              work: previous?.id === id ? previous.work : noWork,
              reasoning: previous?.id === id ? previous.reasoning : noReasoning,
              runs: previous?.id === id ? previous.runs : noRuns,
              runId: activeRunId,
              failure: previous?.id === id ? previous.failure : null,
            },
      );
    try {
      const batch = await conversationWorkSteps(id);
      const byRun = new Map(batch.map((run) => [run.run_id, run]));
      const entries = (messages ?? [])
        .filter((message) => message.author !== "LocalHuman" && message.author !== "PeerSpec")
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
      const running = batch.find(
        (run) => isActiveStatus(run.status) && !answered.has(run.run_id) && run.by_second_agent !== true,
      );
      if (current()) {
        knownRuns.current = { id, ids: new Set(byRun.keys()) };
        setState((previous) => {
          const prior = previous?.id === id ? previous : null;
          const runId = activeRunId ?? running?.run_id ?? prior?.runId ?? null;
          return {
            id,
            work: new Map(entries),
            reasoning,
            runs: byRun,
            runId: runId !== null && !answered.has(runId) ? runId : null,
            failure: null,
          };
        });
      }
    } catch (error: unknown) {
      if (current())
        setState((previous) => ({
          id,
          work: previous?.id === id ? previous.work : noWork,
          reasoning: previous?.id === id ? previous.reasoning : noReasoning,
          runs: previous?.id === id ? previous.runs : noRuns,
          runId: previous?.id === id ? previous.runId : activeRunId,
          failure: describeFailure(error),
        }));
    }
  });
  useEffect(() => {
    refresh();
  }, [messages, activeRunId, latestRunId, secondRunId, refresh]);
  const current = state?.id === conversationId ? state : null;
  // A remembered turn that a newer run superseded (a retry, a follow-up) is no longer followed, so
  // its stale failure leaves the transcript.
  const rememberedRunId = current?.runId ?? null;
  // An automatic answer to the second agent that ended without a message leaves the batch.
  const withdrawn =
    rememberedRunId !== null &&
    rememberedRunId !== activeRunId &&
    current?.runs.has(rememberedRunId) === false &&
    (second?.companion != null || messages?.some((message) => message.second_agent) === true);
  const remembered = withdrawn ? null : rememberedRunId;
  const rememberedStatus = remembered === null ? undefined : current?.runs.get(remembered)?.status;
  const superseded =
    remembered !== null &&
    latestRunId !== null &&
    remembered !== latestRunId &&
    (current?.runs.has(latestRunId) === false ||
      (rememberedStatus !== undefined && !isActiveStatus(rememberedStatus)));
  const admittedRunId = activeRunId ?? (superseded ? null : remembered);
  const followedRunId = admittedRunId ?? latestRunId;
  useEffect(
    () =>
      cache.observeNotices((notices) => {
        if (
          notices.some(
            ({ kind }) =>
              typeof kind === "object" &&
              "RunChanged" in kind &&
              (kind.RunChanged.run_id === followedRunId ||
                kind.RunChanged.run_id === secondRunId ||
                (knownRuns.current?.id === conversationId &&
                  knownRuns.current.ids.has(kind.RunChanged.run_id))),
          )
        )
          refresh();
      }),
    [conversationId, followedRunId, secondRunId, cache, refresh],
  );
  const { work: followed, failure } = useRunWork(conversationId, followedRunId, messages, current);
  const { work: secondRun } = useRunWork(conversationId, secondRunId, messages, current);
  // The main agent's failed automatic answer is the newest run, which `working` follows.
  const failedRunId = second?.failed_run?.run_id ?? null;
  const secondFailedId = failedRunId === latestRunId ? null : failedRunId;
  const { work: failedRun } = useRunWork(conversationId, secondFailedId, messages, current);
  return useMemo(() => {
    if (conversationId === null) return null;
    const working =
      followed !== null &&
      (followed.work.active ||
        followed.work.failure !== null ||
        (admittedRunId !== null && (followed.status === "Completed" || followed.status === "Stopped")))
        ? followed
        : null;
    const secondWorking = secondRun?.work.active === true ? secondRun : null;
    // The second agent replaces a session it cannot continue by itself, so a retry is enough.
    const secondFailed =
      failedRun === null || failedRun.work.failure === null ? null : { ...failedRun, contextRefused: false };
    if (
      current === null &&
      working === null &&
      secondWorking === null &&
      secondFailed === null &&
      failure === null
    )
      return null;
    return {
      id: conversationId,
      work: current?.work ?? noWork,
      reasoning: current?.reasoning ?? noReasoning,
      steeredMessages: new Map(
        [...(current?.runs.values() ?? [])].map((run) => [run.run_id, run.steered_messages ?? []] as const),
      ),
      questionAnswers: new Map(
        [...(current?.runs.values() ?? [])].flatMap((run) =>
          (run.question_answers ?? []).map((group) => [group.message_id, group.questions] as const),
        ),
      ),
      working,
      secondWorking,
      secondFailed,
      failure: current?.failure ?? failure,
    };
  }, [conversationId, current, admittedRunId, followed, secondRun, failedRun, failure]);
}

/** The work of the run `runId` until its answer is among `messages`, and why the run could not be read. */
function useRunWork(
  conversationId: string | null,
  runId: string | null,
  messages: readonly Message[] | undefined,
  current: TranscriptWork | null,
) {
  const { run: latest, failure } = useAgentRun(runId);
  const [shownRun, setShownRun] = useState<AgentRun | null>(null);
  const evidence = runId === null ? undefined : current?.runs.get(runId);
  const steps = evidence?.steps ?? null;
  // The run can be read before the steps that hold its previous message. That message stays until they
  // arrive, unless they cannot be read.
  const ahead =
    latest?.provisional_step != null &&
    steps !== null &&
    latest.provisional_step.position > steps.length &&
    current?.failure === null;
  const run =
    ahead && shownRun?.run_id === latest.run_id && shownRun.status === latest.status ? shownRun : latest;
  if (run !== shownRun) setShownRun(run);
  const work = useMemo(
    () =>
      conversationId === null || runId === null || messages?.some((message) => message.id === runId) === true
        ? null
        : runWork(conversationId, runId, run, evidence),
    [conversationId, runId, messages, run, evidence],
  );
  return { work, failure };
}

/** The work of the run `runId` from its two reads; `null` before its status is known. */
function runWork(
  conversationId: string,
  runId: string,
  run: AgentRun | null,
  evidence: ConversationRunWorkSteps | undefined,
) {
  const ownRun = run?.run_id === runId && run.conversation_id === conversationId ? run : null;
  // The two reads refresh independently. A settled run cannot start again under the same id:
  // retries get a new id. A retained live snapshot must not revive its finished work line.
  const batchEnded =
    evidence !== undefined && evidence.status !== "Queued" && !isActiveStatus(evidence.status);
  const detailStillPending = ownRun !== null && (ownRun.status === "Queued" || isActiveStatus(ownRun.status));
  const status =
    batchEnded && detailStillPending ? evidence.status : (ownRun?.status ?? evidence?.status ?? null);
  if (status === null) return null;
  const error = !isDismissibleFailure(status)
    ? null
    : ownRun?.status === status
      ? ownRun.error
      : "Run details are unavailable.";
  return {
    runId,
    status,
    model: ownRun?.requested_model ?? null,
    contextRefused: ownRun?.context_refused === true,
    failureKind: ownRun?.failure_kind ?? null,
    work: workLineModel(
      status,
      evidence?.steps ?? null,
      Date.now(),
      ownRun?.provisional_text,
      error,
      ownRun?.provisional_html,
      ownRun?.correction,
      ownRun?.requested_model.provider,
      ownRun?.retry_attempt
        ? { attempt: ownRun.retry_attempt, countingDown: ownRun.capacity_retry != null }
        : null,
      ownRun?.provisional_step,
    ),
  };
}
