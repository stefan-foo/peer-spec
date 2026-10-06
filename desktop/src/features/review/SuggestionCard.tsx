import { type ReactElement, useEffect, useRef, useState } from "react";

import { Button, Icon, IconButton, InlineNotice } from "../../components";
import type { ProposalDetail, ProposalPresentation, ProposalRow } from "../../generated/bindings";
import { fileCount, sourceNotes, statusLabels, suggestionTitle } from "./reviewModel";
import { DecisionButtons } from "./DecisionButtons";
import type { DiscussionReview, ReviewView } from "./reviewStore";
import { SuggestionFile } from "./SuggestionFile";
import { SuggestionFailure, SuggestionUnavailable } from "./SuggestionStatus";

/** Changes the discussion's resolution from a suggestion, as the thread header does. */
export interface SuggestionResolution {
  resolved: boolean;
  busy: boolean;
  onToggle: () => void;
}

/**
 * The source notes of a suggestion (`ProposalSourceNotice`): how many blocks were accepted and a
 * warning about affected files that changed since it was made. Then the run's diagnostic (a
 * conflict or reconciliation outcome the core recorded) and, when the core refused an acceptance
 * as unavailable, that accepting is unavailable here with its reason (SCN-217).
 */
export function SuggestionNotices({
  detail,
  diagnostic,
  acceptUnavailable,
}: {
  detail: ProposalDetail;
  diagnostic: string | null;
  acceptUnavailable: string | null;
}): ReactElement {
  const notes = sourceNotes(detail);
  return (
    <>
      {notes.accepted !== null && <p className="proposal-caption">{notes.accepted}</p>}
      {notes.warning !== null && <InlineNotice severity="warning">{notes.warning}</InlineNotice>}
      {diagnostic !== null && <InlineNotice severity="warning">{diagnostic}</InlineNotice>}
      {acceptUnavailable !== null && (
        <InlineNotice severity="warning" title="Accepting was refused">
          {acceptUnavailable}
        </InlineNotice>
      )}
    </>
  );
}

/**
 * One suggestion in a discussion (`InlineProposalSuggestion`, `conversations-review.md` §11.1).
 * The header toggles it and names its state and file count; Full review opens the whole
 * suggestion. Expanded, it shows the rationale, the source notes, each file's changed passages
 * with Accept per block, and, while the core says the transcript offers decisions, Refresh, Reject
 * and Accept all. The core's presentation decides whether it starts collapsed and which decisions
 * are possible; the person's own choice wins until deciding or continuing the discussion collapses
 * it again. A decided suggestion is read only when it is expanded.
 */
export function SuggestionCard({
  row,
  view,
  review,
  resolution,
  onFullReview,
}: {
  row: ProposalRow;
  view: ReviewView;
  review: DiscussionReview;
  resolution: SuggestionResolution | null;
  onFullReview: (proposalId: string) => void;
}): ReactElement {
  const id = row.proposal_id;
  const presentation: ProposalPresentation | undefined = view.presentations.get(id);
  const readFailure = view.readFailures.get(id) ?? null;
  const [userExpansion, setUserExpansion] = useState<boolean | null>(null);
  const expanded =
    userExpansion ??
    (presentation === undefined ? row.is_outstanding : !presentation.transcript.starts_collapsed);
  const needsPresentation = row.is_outstanding || expanded;
  useEffect(() => {
    if (needsPresentation) review.want(id);
  }, [needsPresentation, review, id]);

  // Deciding or continuing the discussion collapses the suggestion again; the reader may reopen it.
  const startsCollapsed = presentation?.transcript.starts_collapsed;
  const previousCollapsed = useRef(startsCollapsed);
  useEffect(() => {
    if (previousCollapsed.current === false && startsCollapsed === true) setUserExpansion(null);
    previousCollapsed.current = startsCollapsed;
  }, [startsCollapsed]);

  const title = suggestionTitle(row.status);
  const status = statusLabels[row.status];
  const busy = view.deciding !== null;
  const offersDecisions = presentation?.transcript.offers_inline_decisions === true;
  const acceptUnavailable = view.acceptUnavailable.get(id) ?? null;
  const failure = view.failure?.proposalId === id ? view.failure.message : null;

  return (
    <section className="proposal-card" aria-label={`${title}, ${status}`}>
      <div className="proposal-card-header">
        <button
          type="button"
          className="proposal-card-toggle"
          aria-expanded={expanded}
          aria-label={`${expanded ? "Collapse" : "Expand"} ${title.toLowerCase()}, ${status}`}
          onClick={() => {
            setUserExpansion(!expanded);
          }}
        >
          <Icon name={expanded ? "disclosureExpanded" : "disclosure"} size={12} />
          <span>{title}</span>
          <span className="proposal-secondary">{status}</span>
          <span className="proposal-secondary">· {fileCount(row.affected_paths.length)}</span>
        </button>
        <IconButton
          variant="borderless"
          size="small"
          label="Full review"
          title="Full diff, source and preview"
          icon={<Icon name="openExternally" size={14} />}
          onClick={() => {
            onFullReview(id);
          }}
        />
      </div>
      {expanded && (
        <>
          {presentation !== undefined && (
            <>
              <p className="proposal-rationale">{presentation.detail.summary.rationale}</p>
              <SuggestionNotices
                detail={presentation.detail}
                diagnostic={null}
                acceptUnavailable={acceptUnavailable}
              />
              {presentation.detail.files.map((file) => (
                <SuggestionFile
                  key={file.relative_path}
                  file={file}
                  presentation={presentation}
                  review={review}
                  showsDecisions={offersDecisions}
                  acceptUnavailable={acceptUnavailable}
                  busy={busy}
                />
              ))}
              {offersDecisions && (
                <DecisionButtons
                  presentation={presentation}
                  review={review}
                  busy={busy}
                  acceptUnavailable={acceptUnavailable}
                  layout="inline"
                />
              )}
              {resolution !== null && (
                <div className="proposal-decisions">
                  <span className="proposal-decisions-spacer" />
                  <Button
                    size="small"
                    disabled={resolution.busy}
                    title="Change discussion status without accepting or rejecting source changes"
                    onClick={resolution.onToggle}
                  >
                    <Icon name={resolution.resolved ? "reopen" : "selected"} size={12} />
                    {resolution.resolved ? "Reopen" : "Resolve"}
                  </Button>
                </div>
              )}
              {row.diagnostic !== null && <InlineNotice severity="warning">{row.diagnostic}</InlineNotice>}
            </>
          )}
          {presentation === undefined && (
            <SuggestionUnavailable
              proposalId={id}
              review={review}
              readFailure={readFailure}
              busy={busy}
              size="small"
            />
          )}
          {failure !== null && <SuggestionFailure message={failure} review={review} />}
        </>
      )}
    </section>
  );
}
