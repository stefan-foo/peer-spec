import { useEffect, useState } from "react";

import {
  Button,
  InfoButton,
  InlineNotice,
  ModalDialog,
  PopUpButton,
  useFocusAfterBusy,
} from "../../components";
import type {
  AddProjectResult,
  ProjectRow,
  RepositoryBranchPreview,
  RepositorySnapshot,
} from "../../generated/bindings";
import { describeFailure } from "../../ipc/host";
import { saveProjectSpecificationSelection } from "../../ipc/projects";
import {
  createCommitWorktree,
  createRepositoryWorktree,
  openRepositoryWorktree,
  repositoryBranchPreview,
  repositoryCommitPreview,
} from "../../ipc/repositories";
import { OperationControls } from "./OperationControls";
import {
  type CheckoutDraft,
  branchCheckedOutElsewhere,
  canSubmitCheckout,
  chosenPaths,
  existingWorktreeFor,
  filterBranches,
  lastPathComponent,
  newBranchName,
} from "./repositoryModel";
import { useRepositoryOperation } from "./useRepositoryOperation";

/** A worktree that was created or opened, with the specifications chosen for it. */
export interface OpenedWorktree {
  result: AddProjectResult;
  /** The relative paths shown, or `null` for all specifications. */
  paths: string[] | null;
  /** Ask which specifications to show next (the Worktrees tab's Open worktree; the sheet already asked). */
  chooseVisibility: boolean;
}

type Preview =
  | { kind: "loading" }
  | { kind: "loaded"; preview: RepositoryBranchPreview }
  | { kind: "failed"; message: string };

/** What the sheet checks out: a branch the person can change, or one fixed commit. */
type WorktreeCheckoutSource =
  | {
      initialReference: string;
      /** Open the branch's existing worktree when it has one (Open worktree…), or create another (New worktree…). */
      initialUseExisting: boolean;
      /**
       * Start on a detached copy: for a branch that cannot be checked out again here (another
       * worktree has it, or its local name is taken). The person can still type a new branch name.
       */
      initialDetached?: boolean;
      commit?: undefined;
    }
  | {
      /**
       * A commit the repository holds (a full commit name), as another person's detached HEAD gives
       * it: checked out detached, or as the new branch the person names.
       */
      commit: string;
      initialReference?: undefined;
      initialUseExisting?: undefined;
      initialDetached?: undefined;
    };

type WorktreeCheckoutDialogProps = WorktreeCheckoutSource & {
  project: ProjectRow;
  /** The repository as the Git dialog showed it; the core checks its revision when creating. */
  snapshot: RepositorySnapshot;
  onOpened: (opened: OpenedWorktree) => void;
  /** The catalog may have changed although nothing opened (a cancelled or failed command). */
  onCatalogMayHaveChanged: () => void;
  onClose: () => void;
};

const detail =
  "The preview lists the specifications committed on the chosen branch. Peer Spec creates the new worktree folder in its data directory and leaves your current branch and local edits in place. Choose only the specifications you want in the navigator. If a branch is already checked out, open that worktree, create a new branch from it, or make a detached copy.";

/**
 * New Git worktree / Open Git worktree (the native checkout sheet): the source branch, how the
 * worktree checks it out (existing worktree, new branch or detached copy), and which committed
 * specifications to show, read from Git objects without a checkout. Create or open runs as a
 * cancellable operation with its own status; a failure, including the core's lock guidance after a
 * stopped command, stays on the form with the chosen branch and specifications.
 */
export function WorktreeCheckoutDialog({
  project,
  snapshot,
  initialReference,
  initialUseExisting = false,
  initialDetached = false,
  commit,
  onOpened,
  onCatalogMayHaveChanged,
  onClose,
}: WorktreeCheckoutDialogProps) {
  const [draft, setDraft] = useState<CheckoutDraft>({
    reference: commit ?? initialReference,
    newBranch: "",
    // A commit is checked out detached unless the person names a branch.
    detached: commit === undefined && initialDetached,
    useExisting: initialUseExisting,
    showAll: false,
    selectedPaths: new Set(),
  });
  // The newest preview read and the branch it belongs to; one for another branch is still loading.
  const [read, setRead] = useState<{ reference: string; preview: Preview } | null>(null);
  const [failure, setFailure] = useState<string | null>(null);
  const operation = useRepositoryOperation();
  const busy = operation.running !== null;
  // The fields and the submit button are disabled while the command runs; focus returns after.
  useFocusAfterBusy(busy);
  const newBranch = newBranchName(draft);

  const preview: Preview = read?.reference === draft.reference ? read.preview : { kind: "loading" };
  const branch = snapshot.branches.find((candidate) => candidate.reference === draft.reference);
  const existing = existingWorktreeFor(draft, branch);
  const elsewhere = branchCheckedOutElsewhere(draft, branch);
  const ready = canSubmitCheckout(draft, branch, preview.kind === "loaded");
  const sourceBranches = filterBranches(snapshot.branches, "");

  // The preview follows the source branch.
  useEffect(() => {
    let current = true;
    const reading =
      commit === undefined
        ? repositoryBranchPreview(project.id, draft.reference)
        : repositoryCommitPreview(project.id, commit);
    reading.then(
      (loaded) => {
        if (current) setRead({ reference: draft.reference, preview: { kind: "loaded", preview: loaded } });
      },
      (error: unknown) => {
        if (current) {
          setRead({
            reference: draft.reference,
            preview: { kind: "failed", message: describeFailure(error) },
          });
        }
      },
    );
    return () => {
      current = false;
    };
  }, [project.id, draft.reference, commit]);

  const change = (update: Partial<CheckoutDraft>) => {
    setDraft((previous) => ({ ...previous, ...update }));
  };

  // Another source branch has other specifications: the chosen ones do not carry over.
  const chooseBranch = (reference: string) => {
    setFailure(null);
    change({ reference, selectedPaths: new Set() });
  };

  const toggle = (path: string, selected: boolean) => {
    setDraft((previous) => {
      const paths = new Set(previous.selectedPaths);
      if (selected) {
        paths.add(path);
      } else {
        paths.delete(path);
      }
      return { ...previous, selectedPaths: paths };
    });
  };

  const submit = async () => {
    if (preview.kind !== "loaded" || !ready || busy) {
      return;
    }
    const { head } = preview.preview;
    const paths = chosenPaths(draft);
    setFailure(null);
    const result = await operation.run("Opening worktree…", async (operationId) => {
      if (existing !== null) {
        const opened = await openRepositoryWorktree(operationId, project.id, existing);
        // The project is open from here on; a failed save is reported apart from a failed open.
        const selectionFailure = await saveProjectSpecificationSelection(opened.project_id, paths).then(
          () => null,
          (error: unknown) => describeFailure(error),
        );
        return { opened, selectionFailure };
      }
      const created =
        commit === undefined
          ? await createRepositoryWorktree(operationId, {
              projectId: project.id,
              expectedGeneration: project.catalog_generation,
              expectedRevision: snapshot.revision,
              reference: draft.reference,
              expectedBranchHead: head,
              relativePaths: paths,
              newBranch: newBranch === "" ? null : newBranch,
              detached: draft.detached,
            })
          : await createCommitWorktree(operationId, {
              projectId: project.id,
              expectedGeneration: project.catalog_generation,
              expectedRevision: snapshot.revision,
              commit,
              relativePaths: paths,
              newBranch: newBranch === "" ? null : newBranch,
            });
      return { opened: created, selectionFailure: null };
    });
    if (result.kind === "done") {
      const { opened, selectionFailure } = result.value;
      if (selectionFailure === null) {
        onOpened({ result: opened, paths, chooseVisibility: false });
        return;
      }
      // The worktree is registered, so the catalog changed; the form stays to try the save again.
      onCatalogMayHaveChanged();
      setFailure(`Opened, but the specification selection was not saved: ${selectionFailure}`);
      return;
    }
    // A stopped or failed command may still have registered the project; the form stays open.
    onCatalogMayHaveChanged();
    if (result.kind === "failed") {
      setFailure(result.message);
    }
  };

  const closeOrStop = () => {
    if (busy) {
      operation.cancel();
    } else {
      onClose();
    }
  };

  const shownFailure = failure ?? (preview.kind === "failed" ? preview.message : null);
  return (
    <ModalDialog
      title={existing === null ? "New Git worktree" : "Open Git worktree"}
      onCancel={closeOrStop}
      className="worktree-checkout-dialog"
    >
      <form
        className="dialog-form"
        onSubmit={(event) => {
          event.preventDefault();
          void submit();
        }}
      >
        <div className="dialog-subtitle">
          <span className="dialog-subtitle-text" title={project.path}>
            {project.label}
          </span>
          <InfoButton title="About worktree checkout" details={detail} />
        </div>
        <fieldset className="repository-fieldset" disabled={busy}>
          {commit === undefined ? (
            <div className="dialog-field-row">
              <label className="repository-field-label" htmlFor="worktree-source-branch">
                Source branch
              </label>
              <PopUpButton
                id="worktree-source-branch"
                label="Source branch"
                value={draft.reference}
                options={sourceBranches.map((candidate) => ({
                  value: candidate.reference,
                  label: candidate.name,
                }))}
                onChange={chooseBranch}
              />
            </div>
          ) : (
            <div className="dialog-field-row">
              <span className="repository-field-label">Source commit</span>
              <span className="repository-commit" title={commit}>
                {commit.slice(0, 7)}
              </span>
            </div>
          )}
          {branch !== undefined && branch.worktree_path !== null && (
            <label className="dialog-check">
              <input
                type="checkbox"
                checked={draft.useExisting}
                disabled={draft.detached || newBranch !== ""}
                onChange={(event) => {
                  change({ useExisting: event.target.checked });
                }}
              />
              <span>Use existing worktree</span>
            </label>
          )}
          {existing !== null ? (
            <div className="repository-existing">
              <span className="repository-caption">Worktree</span>
              <span className="repository-existing-path" title={existing}>
                {existing}
              </span>
            </div>
          ) : (
            <>
              {elsewhere && (
                <InlineNotice severity="information">
                  This branch is already checked out. Enter a new branch name or choose Detached HEAD.
                </InlineNotice>
              )}
              <div className="dialog-field-row">
                <input
                  type="text"
                  className="repository-text-field"
                  autoComplete="off"
                  spellCheck={false}
                  placeholder="New branch name (optional)"
                  aria-label="New branch name (optional)"
                  value={draft.newBranch}
                  disabled={draft.detached}
                  onChange={(event) => {
                    change({ newBranch: event.target.value });
                  }}
                />
                {commit === undefined && (
                  <label className="dialog-check">
                    <input
                      type="checkbox"
                      checked={draft.detached}
                      disabled={newBranch !== ""}
                      onChange={(event) => {
                        change({ detached: event.target.checked });
                      }}
                    />
                    <span>Detached HEAD</span>
                  </label>
                )}
              </div>
            </>
          )}
          <div className="repository-specs-head">
            <span className="repository-specs-title">Visible specifications</span>
            <label className="dialog-check">
              <input
                type="checkbox"
                checked={draft.showAll}
                onChange={(event) => {
                  change({ showAll: event.target.checked });
                }}
              />
              <span>All specifications</span>
            </label>
          </div>
          {preview.kind === "loading" && (
            <p className="repository-caption">
              {commit === undefined
                ? "Reading specifications on branch…"
                : "Reading specifications at commit…"}
            </p>
          )}
          {preview.kind === "loaded" &&
            (preview.preview.relative_paths.length === 0 ? (
              <p className="dialog-note">
                No committed specifications in the configured locations{" "}
                {commit === undefined ? "on this branch" : "at this commit"}.
              </p>
            ) : (
              <ul className="repository-spec-list" aria-label="Specifications on this branch">
                {preview.preview.relative_paths.map((path) => (
                  <li key={path}>
                    <label className="dialog-check">
                      <input
                        type="checkbox"
                        checked={draft.showAll || draft.selectedPaths.has(path)}
                        disabled={draft.showAll}
                        onChange={(event) => {
                          toggle(path, event.target.checked);
                        }}
                      />
                      <span className="repository-spec-name">
                        <span>{lastPathComponent(path)}</span>
                        <span className="repository-caption" title={path}>
                          {path}
                        </span>
                      </span>
                    </label>
                  </li>
                ))}
              </ul>
            ))}
        </fieldset>
        {shownFailure !== null && (
          <div className="repository-failure">
            <InlineNotice>{shownFailure}</InlineNotice>
          </div>
        )}
        {operation.cancelFailure !== null && <InlineNotice>{operation.cancelFailure}</InlineNotice>}
        <div className="dialog-actions">
          <OperationControls operation={operation} />
          {!busy && <Button onClick={onClose}>Cancel</Button>}
          <Button variant="prominent" submit disabled={busy || !ready}>
            {existing === null ? "Create worktree" : "Open worktree"}
          </Button>
        </div>
      </form>
    </ModalDialog>
  );
}
