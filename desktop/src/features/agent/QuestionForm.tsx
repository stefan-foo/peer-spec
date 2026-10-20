import {
  type KeyboardEvent,
  type ReactElement,
  useEffect,
  useId,
  useRef,
  useState,
  useSyncExternalStore,
} from "react";

import { Button, Icon, IconButton, InlineNotice } from "../../components";
import type { AgentQuestion } from "../../generated/bindings";
import { ImeGuard } from "../composer/imeGuard";
import { ApprovalCard } from "./ApprovalCard";
import type { QuestionSession } from "./questionSession";
import { allowsOtherAnswer, questionTitle } from "./runPresentation";

/**
 * The agent's question form (`agent.md` §5, `conversations-review.md` §8): one question at a time
 * with its position, the provider's options as numbered rows (choosing one marks it; Next
 * advances), "Something else…" and a free-text answer where the question allows one, Previous and
 * Next, then the explicit Send answers (or Post
 * answers, when the turn that asked has ended and the answers become a comment). Editing saves
 * the answers after a pause and never delivers them; the delivery caption and a failed save's
 * Retry save say where the answers stand. The form is the same session in every presentation.
 */
export function QuestionForm({
  session,
  onStop,
  stopDisabled,
}: {
  session: QuestionSession;
  /** Stops the discussion's turn in progress. */
  onStop: () => void;
  stopDisabled: boolean;
}): ReactElement | null {
  const state = useSyncExternalStore(session.subscribe, session.getSnapshot);
  const titleId = useId();
  const content = useRef<HTMLDivElement>(null);
  const [guard] = useState(() => new ImeGuard());
  const [otherQuestion, setOtherQuestion] = useState<string | null>(null);
  const { saved, values, questionIndex } = state;
  const questions = saved.request.questions;
  const question: AgentQuestion | undefined = questions[questionIndex];

  // Moving to another question replaces its content, so a focused option or answer would drop focus
  // to the page; focus goes to the new question, which a screen reader then reads from the start.
  const shownIndex = useRef(questionIndex);
  useEffect(() => {
    if (shownIndex.current === questionIndex) return;
    shownIndex.current = questionIndex;
    const active = document.activeElement;
    const lost =
      active === null || active === document.body || (active instanceof HTMLButtonElement && active.disabled);
    if (lost) content.current?.focus({ preventScroll: true });
  }, [questionIndex]);

  if (!state.showsForm) return null;
  const approval = saved.request.approval;
  if (approval != null && question !== undefined)
    return <ApprovalCard session={session} question={question} approval={approval} />;

  const advanceOnEnter = (event: KeyboardEvent<HTMLInputElement>) => {
    if (event.key !== "Enter" || guard.owns(event.nativeEvent)) return;
    event.preventDefault();
    session.advanceAnswered();
  };

  const answers = question === undefined ? [] : (values[question.id] ?? []);
  const fieldCount = Math.max(1, answers.length);
  // "Something else…" is the row after the provider's options when the question takes free text.
  const offersOther = question !== undefined && allowsOtherAnswer(question) && question.options.length > 0;
  const chooseOther = (questionId: string) => {
    setOtherQuestion(questionId);
    session.setAnswer(questionId, 0, "");
    // The answer field appears with this render; it takes the focus once drawn.
    requestAnimationFrame(() => content.current?.querySelector<HTMLInputElement>("input")?.focus());
  };

  return (
    <section className="agent-question" aria-labelledby={titleId}>
      <h3 className="agent-question-title" id={titleId}>
        {questionTitle(saved.request, state.live)}
        <span className="agent-question-position" role="status">
          {questionIndex + 1} of {questions.length}
        </span>
      </h3>
      {question !== undefined && (
        <>
          <div
            key={question.id}
            ref={content}
            className="agent-question-content"
            role="group"
            tabIndex={-1}
            aria-label={`Question ${String(questionIndex + 1)}`}
            onKeyDown={(event) => {
              if (
                !state.canEdit ||
                guard.owns(event.nativeEvent) ||
                event.ctrlKey ||
                event.altKey ||
                event.metaKey ||
                event.target instanceof HTMLInputElement
              )
                return;
              if (!/^[1-9]$/.test(event.key)) return;
              const index = Number(event.key) - 1;
              const option = question.options[index];
              if (option !== undefined) {
                event.preventDefault();
                session.selectOption(question.id, option.label);
                setOtherQuestion(null);
              } else if (offersOther && index === question.options.length) {
                event.preventDefault();
                chooseOther(question.id);
              }
            }}
          >
            {question.header !== "" && <p className="agent-question-header">{question.header}</p>}
            <p className="agent-question-text">{question.question}</p>
            {question.options.map((option, index) => {
              const selected = answers.length === 1 && answers[0] === option.label;
              return (
                <button
                  key={option.label}
                  type="button"
                  className="agent-question-option"
                  aria-pressed={selected}
                  disabled={!state.canEdit}
                  aria-keyshortcuts={index < 9 ? String(index + 1) : undefined}
                  onClick={() => {
                    session.selectOption(question.id, option.label);
                    setOtherQuestion(null);
                  }}
                >
                  <span className="agent-question-option-mark">
                    <kbd>{String(index + 1)}</kbd>
                  </span>
                  <span className="agent-question-option-text">
                    <span className="agent-question-option-label">{option.label}</span>
                    {option.description !== "" && (
                      <span className="agent-question-option-description">{option.description}</span>
                    )}
                  </span>
                </button>
              );
            })}
            {offersOther && (
              <button
                type="button"
                className="agent-question-option"
                aria-pressed={
                  otherQuestion === question.id ||
                  answers.some((answer) => !question.options.some((option) => option.label === answer))
                }
                disabled={!state.canEdit}
                aria-keyshortcuts={
                  question.options.length < 9 ? String(question.options.length + 1) : undefined
                }
                onClick={() => {
                  chooseOther(question.id);
                }}
              >
                <span className="agent-question-option-mark">
                  <kbd>{question.options.length + 1}</kbd>
                </span>
                <span>Something else…</span>
              </button>
            )}
            {(question.options.length === 0 ||
              (allowsOtherAnswer(question) &&
                (otherQuestion === question.id ||
                  answers.some((answer) => !question.options.some((option) => option.label === answer))))) &&
              Array.from({ length: fieldCount }, (_, index) => (
                <input
                  // The fields are positional, as the answers are.
                  key={index}
                  type={question.is_secret ? "password" : "text"}
                  className="agent-question-field"
                  autoComplete="off"
                  aria-label={question.options.length === 0 ? "Your answer" : "Other answer"}
                  placeholder={question.options.length === 0 ? "Your answer" : "Other answer"}
                  disabled={!state.canEdit}
                  value={answers[index] ?? ""}
                  onChange={(event) => {
                    session.setAnswer(question.id, index, event.target.value);
                  }}
                  onCompositionStart={() => {
                    guard.start();
                  }}
                  onCompositionEnd={(event) => {
                    guard.end(event.timeStamp);
                  }}
                  onKeyDown={advanceOnEnter}
                />
              ))}
          </div>
        </>
      )}
      <div className="agent-question-footer">
        <Button
          size="small"
          disabled={questionIndex === 0}
          onClick={() => {
            session.previous();
          }}
        >
          Previous
        </Button>
        {state.deliveryLabel !== null && (
          <span className="agent-question-delivery">{state.deliveryLabel}</span>
        )}
        {state.failure !== null && (
          <IconButton
            size="small"
            label="Retry save"
            title="Retry saving these answers"
            icon={<Icon name="refresh" size={12} />}
            onClick={() => {
              session.retrySave();
            }}
          />
        )}
        <span className="agent-question-spacer" />
        {state.live && (
          <Button size="small" disabled={stopDisabled} title="Stop the active agent turn" onClick={onStop}>
            <span className="agent-stop-glyph" aria-hidden="true" />
            Stop
          </Button>
        )}
        {state.canEdit && questionIndex + 1 < questions.length && (
          <Button
            size="small"
            variant="prominent"
            disabled={answers.every((answer) => answer.trim() === "")}
            onClick={() => {
              session.advanceAnswered();
            }}
          >
            Next
          </Button>
        )}
        {state.canEdit && questionIndex + 1 >= questions.length && (
          <Button
            size="small"
            variant="prominent"
            disabled={!state.canSubmit}
            title={
              state.postsWithoutAgent
                ? "Post these answers as a comment. This does not start the agent."
                : "Send these saved answers to the current question"
            }
            onClick={() => {
              void session.submit();
            }}
          >
            <Icon name="send" size={12} />
            {state.postsWithoutAgent ? "Post answers" : "Send answers"}
          </Button>
        )}
      </div>
      {state.failure !== null && <InlineNotice>{state.failure}</InlineNotice>}
    </section>
  );
}
