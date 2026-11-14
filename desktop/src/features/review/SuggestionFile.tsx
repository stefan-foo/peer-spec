import type { ReactElement } from "react";

import { Button, Icon } from "../../components";
import type { ProposalPresentation } from "../../generated/bindings";
import { ChangeDiff, type DiffLayout } from "./ChangeDiff";
import type { ReviewEntry, WholeFileEntry } from "./reviewEntries";
import { decisionHelp } from "./reviewModel";
import type { DiscussionReview } from "./reviewStore";
import { WholeFileText } from "./WholeFileText";

/**
 * The small Accept of one changed block (the passage of a modified file, or the whole of an added,
 * deleted or renamed one). The core's decisions say whether it can; the tooltip says why not.
 */
export function AcceptBlockButton({
  presentation,
  review,
  relativePath,
  blockId,
  busy,
  acceptUnavailable,
}: {
  presentation: ProposalPresentation;
  review: DiscussionReview;
  relativePath: string;
  blockId: string;
  /** A decision is in flight. */
  busy: boolean;
  /** The core's reason why accepting cannot be carried out here, or `null`. */
  acceptUnavailable: string | null;
}): ReactElement {
  const availability = presentation.decisions.accept_block;
  const blocked = availability !== "Available" || acceptUnavailable !== null;
  return (
    <span className="proposal-block-actions">
      <Button
        size="small"
        disabled={blocked || busy}
        title={acceptUnavailable ?? decisionHelp(availability, "Accept only this changed block")}
        onClick={() => {
          void review.decide(presentation, { kind: "acceptBlock", relativePath, blockId });
        }}
      >
        <Icon name="check" size={12} />
        Accept
      </Button>
    </span>
  );
}

/** The text a whole-file entry shows: the deleted file's, or the added (or renamed) file's. */
function wholeFileSource(entry: WholeFileEntry): string | null {
  // The core sends a rename's added half with the old file's bytes unchanged (REQ-104.7).
  return entry.kind === "Deleted" ? entry.file.before_source : entry.file.after_source;
}

/**
 * The changes of one affected file of a suggestion on the review page: a modified file's changed
 * passages (unified or side by side, the unchanged lines between them folded), or an added,
 * deleted or renamed file's whole text. Where the page offers decisions, a small Accept on each
 * passage accepts only that passage; an added, deleted or renamed file is accepted from the file
 * header.
 */
export function SuggestionFile({
  entry,
  presentation,
  review,
  showsDecisions,
  acceptUnavailable,
  busy,
  fontSize,
  layout,
  activeBlockId,
}: {
  entry: ReviewEntry;
  presentation: ProposalPresentation;
  review: DiscussionReview;
  showsDecisions: boolean;
  acceptUnavailable: string | null;
  busy: boolean;
  fontSize: number;
  layout: DiffLayout;
  /** The block the keyboard stepped to, or `null`. */
  activeBlockId: string | null;
}): ReactElement | null {
  if (!entry.file.text_diff_available) {
    return <p className="proposal-caption">No text diff available for this file.</p>;
  }
  if (entry.kind === "Modified") {
    return (
      <ChangeDiff
        file={entry.file}
        path={entry.path}
        layout={layout}
        fontSize={fontSize}
        activeBlockId={activeBlockId}
        blockActions={
          showsDecisions
            ? (blockId) => (
                <AcceptBlockButton
                  presentation={presentation}
                  review={review}
                  relativePath={entry.path}
                  blockId={blockId}
                  busy={busy}
                  acceptUnavailable={acceptUnavailable}
                />
              )
            : null
        }
      />
    );
  }
  const text = wholeFileSource(entry);
  return text === null ? null : (
    <WholeFileText change={entry.kind} path={entry.path} source={text} fontSize={fontSize} />
  );
}
