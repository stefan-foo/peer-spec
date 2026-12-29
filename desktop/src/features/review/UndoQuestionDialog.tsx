import { type ReactElement, useSyncExternalStore } from "react";

import { Button, ModalDialog } from "../../components";
import { undoQuestionText } from "./reviewModel";
import type { DiscussionReview } from "./reviewStore";

import "./review.css";

/**
 * The question an Undo of a change the agent made in place asks when some of its files changed
 * after the turn, or another agent may have changed them during it (SPEC-035 D5): Keep leaves those
 * files as they are and undoes the rest, Restore puts the contents from before the turn back.
 * Shown only by the view that asked (`asker`); Cancel undoes nothing.
 */
export function UndoQuestionDialog({
  review,
  asker,
}: {
  review: DiscussionReview;
  asker: symbol;
}): ReactElement | null {
  const view = useSyncExternalStore(review.subscribe, () => review.getSnapshot());
  const question = view.undoQuestion;
  if (question?.asker !== asker) return null;
  const busy = view.deciding !== null;
  const presented = view.presentations.get(question.proposalId)?.detail.files ?? [];
  const added = new Set(presented.filter((file) => file.kind === "Added").map((file) => file.relative_path));
  const text = undoQuestionText(question.files, added);
  const dismiss = () => {
    review.dismissUndoQuestion();
  };
  return (
    <ModalDialog title={text.title} onCancel={dismiss} busy={busy}>
      <div className="dialog-form">
        <p className="dialog-note">{text.explanation}</p>
        <ul className="undo-question-files">
          {question.files.map((file) => (
            <li key={file}>{file}</li>
          ))}
        </ul>
        <div className="dialog-actions">
          <Button disabled={busy} onClick={dismiss}>
            Cancel
          </Button>
          <Button
            disabled={busy}
            onClick={() => {
              void review.answerUndo("restore");
            }}
          >
            {text.restore}
          </Button>
          <Button
            variant="prominent"
            disabled={busy}
            autoFocus
            onClick={() => {
              void review.answerUndo("keep");
            }}
          >
            {text.keep}
          </Button>
        </div>
      </div>
    </ModalDialog>
  );
}
