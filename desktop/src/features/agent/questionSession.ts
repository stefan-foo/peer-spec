import type { AgentAnswer, AgentQuestionDraft } from "../../generated/bindings";
import { describeFailure } from "../../ipc/host";
import { deliveryLabel, isAsyncMessageRequest } from "./runPresentation";

/** The commands a question session uses, so a test can stand in for the host. */
export interface QuestionApi {
  save: (
    runId: string,
    requestId: string,
    expectedRevision: number,
    answers: AgentAnswer[],
  ) => Promise<AgentQuestionDraft>;
  read: (runId: string, requestId: string) => Promise<AgentQuestionDraft>;
  answer: (runId: string, requestId: string, expectedDraftRevision: number) => Promise<unknown>;
}

/** What a session needs from its surroundings. */
export interface QuestionDeps {
  api: QuestionApi;
  /** Runs `action` after `milliseconds`; returns what cancels it. */
  later: (action: () => void, milliseconds: number) => () => void;
}

/** How long typing pauses before the answers are saved (the native form's 150 ms). */
export const answerSaveMilliseconds = 150;

type Values = Readonly<Record<string, readonly string[]>>;

/** One question request's state for its form. A new object whenever anything in it changed. */
export interface QuestionSnapshot {
  /** The request and the answers as the core last confirmed them; `revision` is the save's compare-and-set token. */
  saved: AgentQuestionDraft;
  /** The answers as shown, which may be ahead of `saved`. */
  values: Values;
  /** The provider turn that asked is still waiting for (or accepting) the answers. */
  live: boolean;
  questionIndex: number;
  saving: boolean;
  submitting: boolean;
  failure: string | null;
  /** Unanswered live requests and retained asynchronous questions keep their form. */
  showsForm: boolean;
  /** Answers can be edited. */
  canEdit: boolean;
  /** Every question has a nonempty answer, and nothing is being sent. */
  canSubmit: boolean;
  deliveryLabel: string | null;
  /** Local answers that the core has not confirmed. */
  hasUnsavedInput: boolean;
}

function valuesOf(draft: AgentQuestionDraft): Values {
  return Object.fromEntries(draft.answers.map((answer) => [answer.question_id, answer.answers]));
}

function sameValues(a: Values, b: Values): boolean {
  const keys = Object.keys(a);
  if (keys.length !== Object.keys(b).length) return false;
  return keys.every((key) => {
    const left = a[key];
    const right = b[key];
    return (
      right !== undefined &&
      left !== undefined &&
      left.length === right.length &&
      left.every((value, index) => value === right[index])
    );
  });
}

const isAnswered = (answers: readonly string[] | undefined): boolean =>
  answers !== undefined && answers.length > 0 && answers.every((answer) => answer.trim() !== "");

/**
 * One question request's local answers (`agent.md` §5): shared by every presentation of the run,
 * saved after a pause through `save_agent_question_draft` guarded by the draft revision, and
 * delivered only by an explicit submit of exactly the saved revision. Whether the request is still
 * live and what may be sent are the core's answers (`is_live`, the draft's delivery state); this
 * class keeps what the person typed, which question is shown and the save and send in flight.
 * Edits never submit, a failed save keeps the input, and a save whose answer was lost is settled
 * by reading the draft's head.
 */
export class QuestionSession {
  private current: QuestionSnapshot;
  private readonly listeners = new Set<() => void>();
  private saved: AgentQuestionDraft;
  private values: Values;
  private live: boolean;
  private index = 0;
  private saving: Promise<void> | null = null;
  private cancelSave: (() => void) | null = null;
  private submitting = false;
  private failure: string | null = null;

  constructor(
    draft: AgentQuestionDraft,
    private readonly deps: QuestionDeps,
  ) {
    this.saved = draft;
    this.values = valuesOf(draft);
    this.live = draft.is_live;
    this.current = this.build();
  }

  /** The request's identity, with its run. */
  get key(): string {
    return questionKey(this.saved.run_id, this.saved.request.request_id);
  }

  readonly subscribe = (listener: () => void): (() => void) => {
    this.listeners.add(listener);
    return () => {
      this.listeners.delete(listener);
    };
  };

  readonly getSnapshot = (): QuestionSnapshot => this.current;

  /**
   * Takes the core's newest draft and the run's liveness. Local answers, a save or send in flight
   * and a newer draft (a read that started before a save or send finished) are never overwritten.
   */
  refresh(draft: AgentQuestionDraft, runActive: boolean): void {
    const older = draft.revision < this.saved.revision || (this.saved.submitted && !draft.submitted);
    if (!older && !this.hasUnsavedInput() && this.saving === null && !this.submitting) {
      this.saved = draft;
      this.values = valuesOf(draft);
    }
    this.live = runActive && draft.is_live;
    this.publish();
  }

  /** The run ended or changed: a request is live only while its own run's turn is. */
  runChanged(runActive: boolean): void {
    this.live = this.live && runActive;
    this.publish();
  }

  setAnswer(questionId: string, index: number, text: string): void {
    if (!this.build().canEdit || !this.knows(questionId)) return;
    const answers = [...(this.values[questionId] ?? [""])];
    if (answers.length === 0) answers.push("");
    if (index < 0 || index >= answers.length) return;
    answers[index] = text;
    this.values = { ...this.values, [questionId]: answers };
    this.scheduleSave();
    this.publish();
  }

  selectOption(questionId: string, label: string): void {
    if (!this.build().canEdit || !this.knows(questionId)) return;
    this.values = { ...this.values, [questionId]: [label] };
    this.scheduleSave();
    this.publish();
  }

  /** Chooses `label` for the request's only question and sends it in one step (an approval's Allow or Deny). */
  async decide(label: string): Promise<void> {
    const question = this.saved.request.questions[0];
    if (question === undefined) return;
    this.selectOption(question.id, label);
    await this.submit();
  }

  previous(): void {
    if (this.index === 0) return;
    this.index -= 1;
    this.publish();
  }

  next(): void {
    if (this.index + 1 >= this.saved.request.questions.length) return;
    this.index += 1;
    this.publish();
  }

  /** Enter or choosing an option advances only a nonempty answer, without delivering the request. */
  advanceAnswered(): void {
    const question = this.saved.request.questions[this.index];
    if (!this.build().canEdit || question === undefined || !isAnswered(this.values[question.id])) return;
    this.next();
  }

  /** Tries the save again after a failure. */
  retrySave(): void {
    this.failure = null;
    this.scheduleSave();
    this.publish();
  }

  /** Saves what is unsaved now; resolves when nothing is left or a save failed (shown as the failure). */
  flush(): Promise<void> {
    this.cancelSave?.();
    this.cancelSave = null;
    this.saving ??= this.saveUntilSettled().finally(() => {
      this.saving = null;
      this.publish();
    });
    this.publish();
    return this.saving;
  }

  /** Sends exactly the saved answers; the form shows the delivery the core recorded. */
  async submit(): Promise<void> {
    if (!this.build().canSubmit || this.submitting) return;
    this.submitting = true;
    this.publish();
    try {
      await this.flush();
      if (this.hasUnsavedInput()) return;
      if (!this.live && !isAsyncMessageRequest(this.saved.request)) {
        this.failure = "This question is no longer live. Your draft is retained.";
        return;
      }
      const { run_id: runId, request, revision } = this.saved;
      try {
        await this.deps.api.answer(runId, request.request_id, revision);
        this.saved = await this.deps.api.read(runId, request.request_id);
        this.failure = null;
      } catch (error: unknown) {
        this.failure = describeFailure(error);
      }
    } finally {
      this.submitting = false;
      this.publish();
    }
  }

  // --- internals ----------------------------------------------------------------------------

  private knows(questionId: string): boolean {
    return this.saved.request.questions.some((question) => question.id === questionId);
  }

  private hasUnsavedInput(): boolean {
    return !sameValues(this.values, valuesOf(this.saved));
  }

  private scheduleSave(): void {
    if (this.cancelSave !== null || this.saving !== null || !this.hasUnsavedInput()) return;
    this.cancelSave = this.deps.later(() => {
      this.cancelSave = null;
      void this.flush();
    }, answerSaveMilliseconds);
  }

  private async saveUntilSettled(): Promise<void> {
    const { api } = this.deps;
    while (this.hasUnsavedInput()) {
      const captured = this.values;
      const expected = this.saved.revision;
      const answers: AgentAnswer[] = Object.keys(captured)
        .sort()
        .map((questionId) => ({ question_id: questionId, answers: [...(captured[questionId] ?? [])] }));
      try {
        this.saved = await api.save(this.saved.run_id, this.saved.request.request_id, expected, answers);
        this.failure = null;
        this.publish();
      } catch (error: unknown) {
        const saveFailure = describeFailure(error);
        try {
          // A save whose answer was lost may still have landed: the draft's head decides.
          const head = await api.read(this.saved.run_id, this.saved.request.request_id);
          if (head.revision === expected + 1 && sameValues(valuesOf(head), captured)) {
            this.saved = head;
            this.failure = null;
            continue;
          }
          this.failure = `Answers not saved: ${saveFailure} Your input is retained.`;
        } catch (readError: unknown) {
          this.failure = `Answer save could not be reconciled: ${describeFailure(readError)} Your input is retained.`;
        }
        return;
      }
    }
  }

  private build(): QuestionSnapshot {
    const { saved, values, live } = this;
    const canEdit = (live || isAsyncMessageRequest(saved.request)) && !saved.submitted && !this.submitting;
    return {
      saved,
      values,
      live,
      questionIndex: Math.min(this.index, Math.max(0, saved.request.questions.length - 1)),
      saving: this.saving !== null,
      submitting: this.submitting,
      failure: this.failure,
      showsForm:
        ((live || isAsyncMessageRequest(saved.request)) && !saved.submitted) ||
        saved.continuation_pending === true,
      canEdit,
      canSubmit:
        (saved.continuation_pending === true && !this.submitting) ||
        (canEdit && saved.request.questions.every((question) => isAnswered(values[question.id]))),
      deliveryLabel: saved.continuation_pending
        ? "Answers retained · continuation needed"
        : deliveryLabel(saved.delivery),
      hasUnsavedInput: this.hasUnsavedInput(),
    };
  }

  private publish(): void {
    this.current = this.build();
    for (const listener of this.listeners) listener();
  }
}

/** The identity of one question request across run reads. */
export function questionKey(runId: string, requestId: string): string {
  return `${runId}/${requestId}`;
}
