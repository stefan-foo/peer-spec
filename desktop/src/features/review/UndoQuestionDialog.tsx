import { type ReactElement, useSyncExternalStore } from "react";

import { Button, ModalDialog } from "../../components";
import type { DiscussionReview } from "./reviewStore";

/**
 * The question an Undo of a change the agent made in place asks when the person edited some of
 * its files after the turn (SPEC-035 D5): Keep mine leaves those files as they are and undoes the
 * rest, Restore puts the contents from before the turn back. Shown only by the view that asked
 * (`asker`); Cancel undoes nothing.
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
  const dismiss = () => {
    review.dismissUndoQuestion();
  };
  return (
    <ModalDialog title="Keep your edits?" onCancel={dismiss} busy={busy}>
      <div className="dialog-form">
        <p className="dialog-note">
          You changed {question.files.join(", ")} after the agent’s turn. Keep your version, or restore the contents
          from before the turn?
        </p>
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
            Restore
          </Button>
          <Button
            variant="prominent"
            disabled={busy}
            autoFocus
            onClick={() => {
              void review.answerUndo("keepMine");
            }}
          >
            Keep mine
          </Button>
        </div>
      </div>
    </ModalDialog>
  );
}
