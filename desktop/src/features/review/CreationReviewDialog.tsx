import { type ReactElement, useCallback, useEffect, useId, useMemo, useState } from "react";

import {
  Button,
  Icon,
  InfoButton,
  InlineNotice,
  LoadingStatus,
  ModalDialog,
  SegmentedControl,
  SelectableList,
} from "../../components";
import type {
  CreationPlan,
  CreationProposalDetail,
  CreationProposalFile,
  CreationProposalSummary,
} from "../../generated/bindings";
import { listDocuments } from "../../ipc/documents";
import { describeFailure } from "../../ipc/host";
import {
  createSpecificationFromProposal,
  previewCreationProposal,
  rejectCreationProposal,
} from "../../ipc/review";
import { useDiscussionActions } from "../discussions/DiscussionsContext";
import { ContentSurface } from "../reader/ContentSurface";
import { useReaderControls } from "../reader/ReaderControls";
import { LazySourceView } from "../reader/LazySourceView";
import {
  createdSpecificationDocument,
  creationFileItems,
  creationStatusLabels,
  isDecidable,
} from "./creationModel";
import type { CreationView, DiscussionCreations } from "./creationStore";
import { fileCount } from "./reviewModel";

// The folder field and the destination preview share Add specification's styles.
import "../projects/projects.css";

/** How long typing in the folder field pauses before the core checks the destination again. */
const previewDelayMs = 150;

/** The part of a proposal identity the header shows. */
const shownIdentityCharacters = 8;

type Preview =
  | { kind: "idle" }
  | { kind: "checking" }
  | { kind: "planned"; plan: CreationPlan }
  | { kind: "failed"; message: string };

type Presentation = "read" | "source";

/**
 * The creation review (SPEC-014 T8, REQ-080.5, REQ-081.3): one creation proposal as a modal panel.
 * Its header names the proposed specification, revision, file count, state and short identity,
 * then the agent's rationale. The proposed files are listed as the document switcher groups a
 * specification's documents (folders as sections); the chosen file shows rendered (Read, the
 * shared renderer) or as exact source (Source). For a Pending proposal the destination follows:
 * the folder name (proposed by the agent, editable), checked again by the core while it is typed
 * (`preview_creation_proposal`, debounced; an answer for older input is never shown) with the
 * resolved path, the parent folders it creates and any conflict naming the folder. Create
 * specification writes only from the current plan; Reject records the decision. Superseded,
 * Rejected and Created proposals are read-only. After Create the window selects the new
 * specification at `requirements.md` (else its first Markdown file) with the moved discussion
 * selected in its list. The core decides every state, path and conflict.
 */
export function CreationReviewDialog({
  row,
  revision,
  view,
  store,
  onClose,
}: {
  row: CreationProposalSummary;
  revision: number;
  view: CreationView;
  store: DiscussionCreations;
  onClose: () => void;
}): ReactElement {
  const id = row.proposal_id;
  const detail = view.details.get(id);
  const readFailure = view.readFailures.get(id) ?? null;
  useEffect(() => {
    store.want(id);
  }, [store, id]);
  const { openCreatedSpecification } = useDiscussionActions();
  const decidable = isDecidable(row.status);

  const [folder, setFolder] = useState(row.folder);
  const [replans, setReplans] = useState(0);
  const [busy, setBusy] = useState<"creating" | "rejecting" | null>(null);
  const [failure, setFailure] = useState<{ title: string; message: string } | null>(null);
  const folderId = useId();

  // The preview belongs to the input it was asked for; other input shows "Checking…" until its own
  // answer arrives, so an older plan is never shown or created.
  const [answer, setAnswer] = useState<{ inputs: string; result: Preview } | null>(null);
  const inputs = JSON.stringify([id, folder, replans]);
  const planned = decidable && folder.trim() !== "";
  const preview: Preview = !planned
    ? { kind: "idle" }
    : answer?.inputs === inputs
      ? answer.result
      : { kind: "checking" };
  useEffect(() => {
    if (!planned) return;
    let current = true;
    const timer = setTimeout(() => {
      previewCreationProposal(id, folder).then(
        (plan) => {
          if (current) setAnswer({ inputs, result: { kind: "planned", plan } });
        },
        (error: unknown) => {
          if (current) setAnswer({ inputs, result: { kind: "failed", message: describeFailure(error) } });
        },
      );
    }, previewDelayMs);
    return () => {
      current = false;
      clearTimeout(timer);
    };
  }, [planned, inputs, id, folder]);

  const create = async () => {
    if (preview.kind !== "planned" || busy !== null) return;
    setBusy("creating");
    setFailure(null);
    try {
      const specification = await createSpecificationFromProposal(id, folder, preview.plan.plan_id);
      if (openCreatedSpecification !== null) {
        // The specification exists now; without its inventory it opens at its discussions instead.
        const path = await listDocuments(specification.id).then(createdSpecificationDocument, () => null);
        openCreatedSpecification(specification.id, row.conversation_id, path);
      }
      onClose();
    } catch (error: unknown) {
      setFailure({ title: "Couldn’t create the specification", message: describeFailure(error) });
      // The destination may have changed: plan again so Create works only from a current plan.
      setReplans((count) => count + 1);
    } finally {
      setBusy(null);
    }
  };

  const reject = async () => {
    if (busy !== null) return;
    setBusy("rejecting");
    setFailure(null);
    try {
      await rejectCreationProposal(id);
      await store.refresh();
    } catch (error: unknown) {
      setFailure({ title: "Couldn’t reject the proposal", message: describeFailure(error) });
    } finally {
      setBusy(null);
    }
  };

  const status = creationStatusLabels[row.status];
  return (
    <ModalDialog
      title="Review proposed specification"
      onCancel={onClose}
      busy={busy !== null}
      className="proposal-review creation-review"
    >
      <div className="proposal-review-header">
        <h3 className="proposal-review-title" title={row.title}>
          <Icon name="specification" size={16} />
          <span className="creation-review-name">{row.title}</span>
        </h3>
        <span className="proposal-caption">
          {[
            `Revision ${String(revision)}`,
            ...(detail === undefined ? [] : [fileCount(detail.files.length)]),
          ].join(" · ")}
        </span>
        <span className="proposal-decisions-spacer" />
        <span className="proposal-caption creation-review-status" data-status={row.status}>
          {status}
        </span>
        <span className="proposal-review-id">{id.slice(0, shownIdentityCharacters)}</span>
      </div>
      {row.rationale !== "" && (
        <p className="proposal-review-rationale" title={row.rationale}>
          {row.rationale}
        </p>
      )}
      {detail === undefined && readFailure === null && (
        <LoadingStatus>Reading the proposed files…</LoadingStatus>
      )}
      {readFailure !== null && (
        <InlineNotice title="Couldn’t read the proposed files">
          {readFailure}{" "}
          <Button
            size="small"
            onClick={() => {
              void store.reread(id);
            }}
          >
            Try again
          </Button>
        </InlineNotice>
      )}
      {detail !== undefined && <ProposedFiles detail={detail} />}
      {decidable ? (
        <section className="creation-destination" aria-label="Destination">
          <div className="dialog-field">
            <span className="creation-destination-label">
              <label htmlFor={folderId}>Folder name</label>
              <InfoButton
                title="About creating a specification"
                details="Nothing is written until you choose Create specification. It then creates the folder and every file in one step, and this discussion moves into the new specification."
              />
            </span>
            <div className="dialog-field-row">
              <span className="destination-path" translate="no">
                {row.root}/
              </span>
              <input
                id={folderId}
                type="text"
                autoComplete="off"
                spellCheck={false}
                value={folder}
                disabled={busy !== null}
                onChange={(event) => {
                  setFolder(event.target.value);
                  setFailure(null);
                }}
              />
            </div>
          </div>
          <div className="destination-preview" aria-label="Destination preview" aria-live="polite">
            {preview.kind === "idle" && <p className="destination-hint">Enter a folder name.</p>}
            {preview.kind === "checking" && <p className="destination-hint">Checking destination…</p>}
            {preview.kind === "failed" && (
              <InlineNotice severity="warning" title="Choose another folder">
                {preview.message}
              </InlineNotice>
            )}
            {preview.kind === "planned" && <DestinationPlan plan={preview.plan} />}
          </div>
        </section>
      ) : (
        <DecidedNotice row={row} />
      )}
      {failure !== null && (
        <InlineNotice
          title={failure.title}
          onDismiss={() => {
            setFailure(null);
          }}
        >
          {failure.message}
        </InlineNotice>
      )}
      <div className="proposal-review-footer">
        {busy === "creating" && <LoadingStatus>Creating…</LoadingStatus>}
        {busy === "rejecting" && <LoadingStatus>Rejecting…</LoadingStatus>}
        <span className="proposal-decisions-spacer" />
        {decidable && (
          <Button
            disabled={busy !== null}
            title="Reject this proposal without writing anything"
            onClick={() => {
              void reject();
            }}
          >
            Reject
          </Button>
        )}
        <Button disabled={busy !== null} onClick={onClose}>
          Close
        </Button>
        {decidable && (
          <Button
            variant="prominent"
            disabled={busy !== null || preview.kind !== "planned"}
            onClick={() => {
              void create();
            }}
          >
            Create specification
          </Button>
        )}
      </div>
    </ModalDialog>
  );
}

/** The resolved destination and the parent folders Create specification would make. */
function DestinationPlan({ plan }: { plan: CreationPlan }): ReactElement {
  return (
    <>
      <span className="destination-heading">Destination</span>
      <span className="destination-path" translate="no">
        {plan.destination}
      </span>
      {plan.parents_to_create.length > 0 && (
        <>
          <span className="destination-heading">Parent folders to create</span>
          <ul className="destination-parents">
            {plan.parents_to_create.map((path) => (
              <li key={path}>
                <Icon name="project" size={12} />
                <span className="destination-path" translate="no">
                  {path}
                </span>
              </li>
            ))}
          </ul>
        </>
      )}
    </>
  );
}

/** Why a decided proposal is read-only. */
function DecidedNotice({ row }: { row: CreationProposalSummary }): ReactElement {
  const message =
    row.status === "Superseded"
      ? "A newer revision replaces this proposal. Review the latest revision in the discussion."
      : row.status === "Rejected"
        ? "This proposal was rejected. Nothing was written."
        : "This proposal was created as a specification, and its discussion moved into it.";
  return (
    <p className="proposal-caption creation-decided" role="note">
      {message}
    </p>
  );
}

/**
 * The proposed files: the list, grouped by folder, beside the chosen file shown rendered or as
 * exact source. A file the core did not render (not Markdown) has only its source.
 */
function ProposedFiles({ detail }: { detail: CreationProposalDetail }): ReactElement {
  const items = creationFileItems(detail.files);
  const [chosen, setChosen] = useState<string | null>(null);
  const [presentation, setPresentation] = useState<Presentation>("read");
  const [linkNotice, setLinkNotice] = useState(false);
  const path =
    chosen !== null && items.some((item) => item.path === chosen) ? chosen : (items[0]?.path ?? null);
  const file = detail.files.find((candidate) => candidate.relative_path === path);
  return (
    <div className="creation-review-body">
      <SelectableList
        label="Proposed files"
        items={items}
        getId={(item) => item.path}
        selectedId={path ?? undefined}
        onSelect={(next) => {
          setChosen(next);
          setLinkNotice(false);
        }}
        groupHeading={(item) => item.heading}
        renderItem={(item) => (
          <span className="creation-review-file" title={item.path} translate="no">
            <Icon name="document" size={12} />
            <span>{item.label}</span>
          </span>
        )}
      />
      <div className="creation-review-document">
        {file !== undefined && (
          <ProposedFile
            proposalId={detail.summary.proposal_id}
            file={file}
            presentation={file.html === null ? "source" : presentation}
            onPresentation={setPresentation}
            linkNotice={linkNotice}
            onLink={() => {
              setLinkNotice(true);
            }}
            onDismissLink={() => {
              setLinkNotice(false);
            }}
          />
        )}
      </div>
    </div>
  );
}

function ProposedFile({
  proposalId,
  file,
  presentation,
  onPresentation,
  linkNotice,
  onLink,
  onDismissLink,
}: {
  proposalId: string;
  file: CreationProposalFile;
  presentation: Presentation;
  onPresentation: (presentation: Presentation) => void;
  linkNotice: boolean;
  onLink: () => void;
  onDismissLink: () => void;
}): ReactElement {
  const controls = useReaderControls();
  // The proposal's files have no specification yet; their reading positions are kept under the proposal.
  const path = file.relative_path;
  const key = useMemo(() => ({ specificationId: `creation:${proposalId}`, path }), [proposalId, path]);
  const html = file.html;
  const content = useMemo(() => (html === null ? null : { document: key, markup: html }), [key, html]);
  const noFind = useCallback(() => undefined, []);
  const noReveal = useCallback(() => undefined, []);
  return (
    <>
      <div className="creation-review-file-bar">
        <span className="proposal-file-path" translate="no">
          {file.relative_path}
        </span>
        <span className="proposal-decisions-spacer" />
        <SegmentedControl<Presentation>
          label="Presentation"
          size="small"
          segments={[
            { value: "read", label: "Read", disabled: file.html === null },
            { value: "source", label: "Source" },
          ]}
          value={presentation}
          onChange={onPresentation}
        />
      </div>
      {linkNotice && (
        <InlineNotice severity="information" onDismiss={onDismissLink}>
          Links to other files open once the specification is created.
        </InlineNotice>
      )}
      <div className="creation-review-surface">
        {presentation === "read" && content !== null ? (
          <ContentSurface
            key={path}
            title={path}
            readingKind="document"
            content={content}
            hidden={false}
            zoom={controls.zoom}
            positions={controls.positions}
            reveal={null}
            onRevealed={noReveal}
            onOpenDocument={onLink}
            onFindTarget={noFind}
          />
        ) : (
          <LazySourceView
            key={path}
            text={file.source}
            documentKey={key}
            zoom={controls.zoom}
            positions={controls.positions}
            onFindTarget={noFind}
          />
        )}
      </div>
    </>
  );
}
