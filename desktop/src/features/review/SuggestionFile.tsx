import type { ReactElement } from "react";

import { Button, Icon } from "../../components";
import type { ProposalPresentation } from "../../generated/bindings";
import { ProposalDiffBlock } from "./ProposalDiff";
import { entryKindLabel, type ReviewEntry, wholeFileBlockId } from "./reviewEntries";
import { decisionHelp } from "./reviewModel";
import type { DiscussionReview } from "./reviewStore";

/**
 * One affected file of a suggestion (`InlineProposalFile`): its path and each changed passage as a
 * diff, starting at the actual changes, with distant passages as separate boxes. An added or
 * deleted file is one block showing the whole text, and a rename is one block with both names.
 * Where the surface offers decisions, a small Accept under each block accepts only that block; the
 * core's decisions say whether it can, and the tooltip says why not.
 */
export function SuggestionFile({
  entry,
  presentation,
  review,
  showsDecisions,
  acceptUnavailable,
  busy,
  fontSize,
}: {
  entry: ReviewEntry;
  presentation: ProposalPresentation;
  review: DiscussionReview;
  showsDecisions: boolean;
  /** The core's reason why accepting cannot be carried out here, or `null`. */
  acceptUnavailable: string | null;
  /** A decision is in flight. */
  busy: boolean;
  fontSize?: number | undefined;
}): ReactElement {
  const availability = presentation.decisions.accept_block;
  const blocked = availability !== "Available" || acceptUnavailable !== null;
  const help = acceptUnavailable ?? decisionHelp(availability, "Accept only this changed block");
  const { file } = entry;
  const kind = entryKindLabel(entry);
  const accept = (blockId: string): ReactElement | null =>
    showsDecisions ? (
      <div className="proposal-block-actions">
        <Button
          size="small"
          disabled={blocked || busy}
          title={help}
          onClick={() => {
            void review.decide(presentation, { kind: "acceptBlock", relativePath: entry.path, blockId });
          }}
        >
          <Icon name="check" size={12} />
          Accept
        </Button>
      </div>
    ) : null;
  const wholeFileId = entry.kind === "Modified" ? null : wholeFileBlockId(entry);
  const text =
    entry.kind === "Added" ? file.after_source : entry.kind === "Deleted" ? file.before_source : null;
  return (
    <div className="proposal-file">
      <p className="proposal-file-path">
        <Icon name="document" size={12} />
        <span>{entry.path}</span>
        {kind !== null && <span className="proposal-file-kind">{kind}</span>}
      </p>
      {entry.kind === "Modified" &&
        file.blocks.map((block) => (
          <div key={block.id} className="proposal-file">
            <ProposalDiffBlock
              rows={block.rows}
              label={`Changed lines of ${entry.path}`}
              fontSize={fontSize}
            />
            {accept(block.id)}
          </div>
        ))}
      {text !== null && (
        <pre
          className="proposal-source proposal-whole-file"
          data-change={entry.kind}
          tabIndex={0}
          aria-label={entry.kind === "Added" ? `New text of ${entry.path}` : `Removed text of ${entry.path}`}
          style={fontSize === undefined ? undefined : { fontSize }}
        >
          {text}
        </pre>
      )}
      {wholeFileId !== null && accept(wholeFileId)}
    </div>
  );
}
