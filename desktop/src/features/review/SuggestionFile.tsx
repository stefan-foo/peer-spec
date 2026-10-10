import type { ReactElement } from "react";

import { Button, Icon } from "../../components";
import type { ProposalFile, ProposalPresentation } from "../../generated/bindings";
import { ProposalDiffBlock } from "./ProposalDiff";
import { decisionHelp } from "./reviewModel";
import type { DiscussionReview } from "./reviewStore";

/**
 * One affected file of a suggestion (`InlineProposalFile`): its path and each changed passage as a
 * diff, starting at the actual changes, with distant passages as separate boxes. Where the surface
 * offers decisions, a small Accept under each passage accepts only that block; the core's
 * decisions say whether it can, and the tooltip says why not.
 */
export function SuggestionFile({
  file,
  presentation,
  review,
  showsDecisions,
  acceptUnavailable,
  busy,
  fontSize,
}: {
  file: ProposalFile;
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
  return (
    <div className="proposal-file">
      <p className="proposal-file-path">
        <Icon name="document" size={12} />
        <span>{file.relative_path}</span>
      </p>
      {file.blocks.map((block) => (
        <div key={block.id} className="proposal-file">
          <ProposalDiffBlock
            rows={block.rows}
            label={`Changed lines of ${file.relative_path}`}
            fontSize={fontSize}
          />
          {showsDecisions && (
            <div className="proposal-block-actions">
              <Button
                size="small"
                disabled={blocked || busy}
                title={help}
                onClick={() => {
                  void review.decide(presentation, {
                    kind: "acceptBlock",
                    relativePath: file.relative_path,
                    blockId: block.id,
                  });
                }}
              >
                <Icon name="check" size={12} />
                Accept
              </Button>
            </div>
          )}
        </div>
      ))}
    </div>
  );
}
