import { useEffect, useRef, useState } from "react";

import {
  Button,
  Icon,
  IconButton,
  InfoButton,
  InlineNotice,
  ModalDialog,
  SegmentedControl,
  SelectableList,
  useFocusAfterBusy,
} from "../../components";
import type {
  CatalogSnapshot,
  ProjectRow,
  RepositoryBranchPreview,
  RepositorySnapshot,
} from "../../generated/bindings";
import { describeFailure } from "../../ipc/host";
import {
  deleteRepositoryWorktree,
  fetchRepositoryBranches,
  openRepositoryWorktree,
  previewRepositoryWorktreeDeletion,
  repositoryBranchPreview,
  switchRepositoryBranch,
} from "../../ipc/repositories";
import { DialogSearchField } from "./DialogSearchField";
import { OperationControls } from "./OperationControls";
import {
  type RepositoryEntry,
  canOpenWorktree,
  checkoutName,
  currentLocalBranch,
  deletionUnavailableReason,
  filterBranches,
  filterWorktrees,
  isLinkedWorktree,
  shortCommit,
  worktreeLocation,
  worktreeName,
} from "./repositoryModel";
import { useRepositoryOperation } from "./useRepositoryOperation";
import { type OpenedWorktree, WorktreeCheckoutDialog } from "./WorktreeCheckoutDialog";
import { WorktreeDeletionDialog } from "./WorktreeDeletionDialog";

import "./repositories.css";

type View = "branches" | "worktrees";

type Preview =
  | { kind: "loading" }
  | { kind: "loaded"; preview: RepositoryBranchPreview }
  | { kind: "failed"; message: string };

/** The sheet shown over the Git dialog, if any. */
type Overlay =
  | { kind: "checkout"; reference: string; useExisting: boolean }
  // `source` is the repository the deletion was previewed against, and `generation` the catalog
  // generation then; the core checks both.
  | { kind: "deletion"; target: RepositorySnapshot; source: RepositorySnapshot; generation: number };

/**
 * A failed command's message. `settledRevision` is the repository revision of the first read after
 * it (the refresh the failure itself triggers), `null` until that read ends; the message is stale
 * once a later read has another revision.
 */
interface CommandFailure {
  message: string;
  settledRevision: { revision: string | undefined } | null;
}

interface RepositoryDialogProps {
  project: ProjectRow;
  entry: RepositoryEntry;
  /** Reads the repository again: the explicit refresh, and after every command. */
  onRefresh: () => void;
  /** A command changed the catalog (a switch, a deletion, a stopped create): read it again. */
  onCatalogChanged: () => void;
  /** A worktree opened as a project: the host selects it and closes this dialog. */
  onWorktreeOpened: (opened: OpenedWorktree) => void;
  /** A worktree was deleted; `catalog` is the catalog without the projects that closed with it. */
  onWorktreeDeleted: (catalog: CatalogSnapshot) => void;
  onClose: () => void;
}

/**
 * Git browser for the current project (the native Git sheet): the current checkout, then Branches
 * and Worktrees as searchable lists, with the specifications committed at the selected branch.
 * Refresh reads Git again.
 *
 * Commands are explicit buttons on the selection, never a side effect of looking: Fetch branches,
 * Switch branch (or a new branch from the current one), New worktree… and Open worktree… (the
 * checkout sheet), and on the Worktrees tab Open worktree and Delete worktree… (after the core's
 * preview and a confirmation that starts on Cancel). One command runs at a time, with Git's
 * progress and a Cancel button; the core's error text, which includes leftover-lock guidance after
 * a stopped command, is shown as it is. When Git is missing or too old the core's message, which
 * names the minimum, is shown instead of the lists (SCN-227).
 */
export function RepositoryDialog({
  project,
  entry,
  onRefresh,
  onCatalogChanged,
  onWorktreeOpened,
  onWorktreeDeleted,
  onClose,
}: RepositoryDialogProps) {
  const { snapshot } = entry;
  const [view, setView] = useState<View>("branches");
  const [query, setQuery] = useState("");
  const [selectedReference, setSelectedReference] = useState<string | undefined>(undefined);
  const [selectedWorktree, setSelectedWorktree] = useState<string | undefined>(undefined);
  const [overlay, setOverlay] = useState<Overlay | null>(null);
  const [creatingBranch, setCreatingBranch] = useState(false);
  const [newBranch, setNewBranch] = useState("");
  const [commandFailure, setCommandFailure] = useState<CommandFailure | null>(null);
  const [previewingDeletion, setPreviewingDeletion] = useState(false);
  const operation = useRepositoryOperation();

  const readable = snapshot !== undefined && snapshot !== null;
  // The dialog opens on its search field. This effect runs after the modal dialog's own, which
  // would otherwise focus the first control when it opens; it runs again when the lists appear.
  const searchRef = useRef<HTMLInputElement>(null);
  useEffect(() => {
    searchRef.current?.focus();
  }, [readable]);
  const branches = readable ? filterBranches(snapshot.branches, query) : [];
  const worktrees = readable ? filterWorktrees(snapshot.worktrees, query) : [];
  // The current branch and worktree are selected until the user picks another, as in the native sheet.
  const current = readable ? currentLocalBranch(snapshot) : undefined;
  const shownReference = selectedReference ?? current?.reference;
  const shownWorktree = selectedWorktree ?? (readable ? snapshot.root : undefined);
  const selectedBranch = branches.find((branch) => branch.reference === shownReference);
  const selectedTree = worktrees.find((tree) => tree.path === shownWorktree);

  const working = operation.running !== null || previewingDeletion;
  // Buttons and fields are disabled while a command or a read runs; focus returns when it ends.
  useFocusAfterBusy(working || entry.loading);

  // A failure is about the repository as it was: once a later read shows another revision it no
  // longer describes it (state adjusted while rendering, as React documents for derived state).
  const revision = readable ? snapshot.revision : undefined;
  if (commandFailure !== null && !entry.loading) {
    if (commandFailure.settledRevision === null) {
      setCommandFailure({ ...commandFailure, settledRevision: { revision } });
    } else if (commandFailure.settledRevision.revision !== revision) {
      setCommandFailure(null);
    }
  }

  const refresh = () => {
    setCommandFailure(null);
    onRefresh();
  };

  const finish = (result: { kind: "done" } | { kind: "cancelled" } | { kind: "failed"; message: string }) => {
    if (result.kind === "failed") {
      setCommandFailure({ message: result.message, settledRevision: null });
    }
    onRefresh();
    return result.kind === "done";
  };

  const fetchBranches = async () => {
    setCommandFailure(null);
    finish(
      await operation.run("Fetching branches…", async (id) => {
        await fetchRepositoryBranches(id, project.id);
      }),
    );
  };

  const switchBranch = async (reference: string, branchName: string | null): Promise<boolean> => {
    if (!readable) {
      return false;
    }
    setCommandFailure(null);
    const done = finish(
      await operation.run("Switching branch…", async (id) => {
        await switchRepositoryBranch(
          id,
          project.id,
          project.catalog_generation,
          snapshot.revision,
          reference,
          branchName,
        );
      }),
    );
    // The core publishes the catalog it rediscovered; read it again either way, since a stopped
    // switch may have changed the checkout partway.
    onCatalogChanged();
    return done;
  };

  const openWorktree = async (path: string) => {
    setCommandFailure(null);
    const result = await operation.run("Opening worktree…", (id) =>
      openRepositoryWorktree(id, project.id, path),
    );
    if (result.kind === "done") {
      onWorktreeOpened({ result: result.value, paths: null, chooseVisibility: true });
      return;
    }
    finish(result);
    onCatalogChanged();
  };

  const requestDeletion = async (path: string) => {
    if (!readable) {
      return;
    }
    setCommandFailure(null);
    setPreviewingDeletion(true);
    try {
      const target = await previewRepositoryWorktreeDeletion(project.id, path);
      setOverlay({ kind: "deletion", target, source: snapshot, generation: project.catalog_generation });
    } catch (error: unknown) {
      setCommandFailure({ message: describeFailure(error), settledRevision: null });
    } finally {
      setPreviewingDeletion(false);
    }
  };

  const deleteWorktree = async (
    target: RepositorySnapshot,
    source: RepositorySnapshot,
    generation: number,
  ) => {
    setOverlay(null);
    setCommandFailure(null);
    const result = await operation.run("Deleting worktree…", (id) =>
      deleteRepositoryWorktree(id, project.id, generation, source.revision, target.root, target.revision),
    );
    if (result.kind === "done") {
      onWorktreeDeleted(result.value);
    } else {
      onCatalogChanged();
    }
    finish(result);
  };

  const closeOrStop = () => {
    if (operation.running !== null) {
      operation.cancel();
    } else if (!previewingDeletion) {
      onClose();
    }
  };

  const deletionReason = readable ? deletionUnavailableReason(snapshot, worktrees, shownWorktree) : null;
  const busy = entry.loading;
  const shownFailure = commandFailure?.message ?? entry.failure;
  return (
    <>
      <ModalDialog title="Git" onCancel={closeOrStop} className="repository-dialog">
        <div className="repository-heading">
          <span className="repository-project">{project.label}</span>
          <InfoButton
            title="About Git worktrees"
            details="Switch branch changes the files in this worktree. New worktree creates a separate folder and keeps your current branch and local edits in place. Open worktree opens an existing folder as a project. Each worktree keeps its own specifications and discussions. Closing a project keeps its Git folder on disk."
          />
          <IconButton
            variant="borderless"
            size="small"
            label="Refresh branches and worktrees"
            icon={<Icon name="refresh" size={13} />}
            disabled={busy || working}
            onClick={refresh}
          />
        </div>
        {!readable ? (
          busy ? (
            <p className="dialog-note">Reading repository…</p>
          ) : null
        ) : (
          <>
            <div className="repository-current">
              <div className="repository-current-head">
                <span className="repository-caption">Current branch</span>
                <span className="repository-caption" data-changes={snapshot.has_changes}>
                  {snapshot.has_changes ? "Local changes" : "Clean"}
                </span>
              </div>
              <span className="repository-current-name" title={checkoutName(snapshot)}>
                {checkoutName(snapshot)}
              </span>
              <span className="repository-caption repository-path" title={snapshot.root}>
                {isLinkedWorktree(snapshot) ? "Linked worktree · " : "Main worktree · "}
                {snapshot.root}
              </span>
            </div>
            <SegmentedControl
              label="Repository view"
              value={view}
              onChange={(next) => {
                setView(next);
                setQuery("");
                setCreatingBranch(false);
              }}
              segments={[
                { value: "branches", label: "Branches" },
                { value: "worktrees", label: `Worktrees (${String(snapshot.worktrees.length)})` },
              ]}
            />
            <DialogSearchField
              label={view === "branches" ? "Find branch" : "Find worktree"}
              query={query}
              onQueryChange={setQuery}
              inputRef={searchRef}
            />
            <div className="repository-list">
              {view === "branches" ? (
                <SelectableList
                  label="Branches"
                  items={branches}
                  getId={(branch) => branch.reference}
                  selectedId={shownReference}
                  onSelect={setSelectedReference}
                  emptyContent={query === "" ? "No branches yet" : "No matching branches"}
                  groupHeading={(branch, index) =>
                    index === 0 || branch.remote !== branches[index - 1]?.remote
                      ? branch.remote
                        ? "Remote branches"
                        : "Local branches"
                      : null
                  }
                  renderItem={(branch) => (
                    <div className="repository-row">
                      <Icon name="branch" size={13} />
                      <span className="repository-row-title" title={branch.name}>
                        {branch.name}
                      </span>
                      <span className="repository-row-status">
                        {branch.worktree_path === null
                          ? ""
                          : branch.worktree_path === snapshot.root
                            ? "Current"
                            : "In worktree"}
                      </span>
                    </div>
                  )}
                />
              ) : (
                <SelectableList
                  label="Worktrees"
                  items={worktrees}
                  getId={(tree) => tree.path}
                  selectedId={shownWorktree}
                  onSelect={setSelectedWorktree}
                  emptyContent={query === "" ? "No worktrees" : "No matching worktrees"}
                  renderItem={(tree) => (
                    <div className="repository-row">
                      <Icon name="branch" size={13} />
                      <span className="repository-row-stack">
                        <span className="repository-row-title" title={worktreeName(tree)}>
                          {worktreeName(tree)}
                        </span>
                        {/* Relative to the main worktree when inside it; truncated at the start, since the folder name at the end tells worktrees apart. The full path is the tooltip. */}
                        <span className="repository-caption repository-path-start" title={tree.path}>
                          <bdi>{worktreeLocation(snapshot, tree)}</bdi>
                        </span>
                      </span>
                      <span className="repository-row-status">
                        {[
                          tree.path === snapshot.root ? "Current" : "",
                          tree.prunable ? "Missing" : "",
                          tree.locked ? "Locked" : "",
                        ]
                          .filter((part) => part !== "")
                          .join(" · ")}
                      </span>
                    </div>
                  )}
                />
              )}
            </div>
            {view === "branches" ? (
              <>
                <div className="repository-actions">
                  <span className="repository-selection" title={selectedBranch?.name}>
                    {selectedBranch?.name ?? "Select a branch"}
                  </span>
                  {selectedBranch !== undefined && selectedBranch.worktree_path !== null ? (
                    <Button
                      disabled={working}
                      onClick={() => {
                        setOverlay({
                          kind: "checkout",
                          reference: selectedBranch.reference,
                          useExisting: true,
                        });
                      }}
                    >
                      Open worktree…
                    </Button>
                  ) : (
                    <Button
                      disabled={working || selectedBranch === undefined}
                      title="Switch files in the current worktree to the selected branch"
                      onClick={() => {
                        if (selectedBranch !== undefined) {
                          void switchBranch(selectedBranch.reference, null);
                        }
                      }}
                    >
                      Switch branch
                    </Button>
                  )}
                  <Button
                    variant="prominent"
                    disabled={working || selectedBranch === undefined}
                    onClick={() => {
                      if (selectedBranch !== undefined) {
                        setOverlay({
                          kind: "checkout",
                          reference: selectedBranch.reference,
                          useExisting: false,
                        });
                      }
                    }}
                  >
                    New worktree…
                  </Button>
                </div>
                {current !== undefined && (
                  <details
                    className="repository-new-branch"
                    open={creatingBranch}
                    onToggle={(event) => {
                      setCreatingBranch(event.currentTarget.open);
                    }}
                  >
                    <summary>New branch in current worktree</summary>
                    <form
                      className="repository-new-branch-row"
                      onSubmit={(event) => {
                        event.preventDefault();
                        void switchBranch(current.reference, newBranch.trim()).then((done) => {
                          if (done) {
                            setNewBranch("");
                            setCreatingBranch(false);
                          }
                        });
                      }}
                    >
                      <input
                        type="text"
                        className="repository-text-field"
                        autoComplete="off"
                        spellCheck={false}
                        placeholder="New branch name"
                        aria-label="New branch name"
                        value={newBranch}
                        disabled={working}
                        onChange={(event) => {
                          setNewBranch(event.target.value);
                        }}
                      />
                      <Button submit disabled={working || newBranch.trim() === ""}>
                        Create and switch
                      </Button>
                    </form>
                  </details>
                )}
                {selectedBranch !== undefined && (
                  <BranchPreview
                    key={`${selectedBranch.reference}@${snapshot.revision}`}
                    projectId={project.id}
                    reference={selectedBranch.reference}
                  />
                )}
              </>
            ) : (
              <div className="repository-actions">
                {/* aria-disabled while working, not disabled: the deletion sheet returns focus here. */}
                <Button
                  disabled={deletionReason !== null || selectedTree === undefined}
                  aria-disabled={working}
                  title={
                    deletionReason ??
                    "Delete the selected worktree folder; keep its branch and discussion history"
                  }
                  onClick={() => {
                    if (!working && selectedTree !== undefined) {
                      void requestDeletion(selectedTree.path);
                    }
                  }}
                >
                  Delete worktree…
                </Button>
                <span className="repository-spacer" />
                <Button
                  disabled={working || !canOpenWorktree(selectedTree)}
                  onClick={() => {
                    if (selectedTree !== undefined) {
                      void openWorktree(selectedTree.path);
                    }
                  }}
                >
                  Open worktree
                </Button>
                <Button
                  variant="prominent"
                  disabled={working || snapshot.branches.length === 0}
                  onClick={() => {
                    const reference = current?.reference ?? snapshot.branches[0]?.reference;
                    if (reference !== undefined) {
                      setOverlay({ kind: "checkout", reference, useExisting: false });
                    }
                  }}
                >
                  New worktree…
                </Button>
              </div>
            )}
          </>
        )}
        {shownFailure !== null && (
          <div className="repository-failure">
            {commandFailure !== null ? (
              <InlineNotice>{commandFailure.message}</InlineNotice>
            ) : (
              <InlineNotice
                title={snapshot === undefined ? "Git unavailable" : "Couldn’t read the repository"}
              >
                {shownFailure}
              </InlineNotice>
            )}
          </div>
        )}
        {operation.cancelFailure !== null && <InlineNotice>{operation.cancelFailure}</InlineNotice>}
        <div className="dialog-actions">
          <Button
            disabled={working || !readable}
            title="Download new branches and commits from the remotes"
            onClick={() => {
              void fetchBranches();
            }}
          >
            Fetch branches
          </Button>
          <span className="repository-spacer" />
          <OperationControls
            operation={operation}
            idleStatus={previewingDeletion ? "Reading worktree…" : ""}
          />
          <Button variant="prominent" onClick={onClose} disabled={working} autoFocus>
            Done
          </Button>
        </div>
      </ModalDialog>
      {overlay?.kind === "checkout" && readable && (
        <WorktreeCheckoutDialog
          project={project}
          snapshot={snapshot}
          initialReference={overlay.reference}
          initialUseExisting={overlay.useExisting}
          onOpened={(opened) => {
            setOverlay(null);
            onWorktreeOpened(opened);
          }}
          onCatalogMayHaveChanged={onCatalogChanged}
          onClose={() => {
            setOverlay(null);
          }}
        />
      )}
      {overlay?.kind === "deletion" && (
        <WorktreeDeletionDialog
          target={overlay.target}
          onConfirm={() => {
            void deleteWorktree(overlay.target, overlay.source, overlay.generation);
          }}
          onCancel={() => {
            setOverlay(null);
          }}
        />
      )}
    </>
  );
}

/**
 * What the selected branch commits: its specifications, from Git objects, not a checkout. Keyed
 * by branch and repository revision, so it reads again when either changes.
 */
function BranchPreview({ projectId, reference }: { projectId: string; reference: string }) {
  const [preview, setPreview] = useState<Preview>({ kind: "loading" });
  useEffect(() => {
    let current = true;
    repositoryBranchPreview(projectId, reference).then(
      (loaded) => {
        if (current) setPreview({ kind: "loaded", preview: loaded });
      },
      (error: unknown) => {
        if (current) setPreview({ kind: "failed", message: describeFailure(error) });
      },
    );
    return () => {
      current = false;
    };
  }, [projectId, reference]);
  if (preview.kind === "loading") {
    return <p className="repository-caption">Reading specifications…</p>;
  }
  if (preview.kind === "failed") {
    return <InlineNotice>{preview.message}</InlineNotice>;
  }
  const { head, relative_paths: paths } = preview.preview;
  return (
    <div className="repository-preview">
      <span className="repository-caption">
        {paths.length === 0
          ? `No specifications at ${shortCommit(head)}`
          : `${String(paths.length)} ${paths.length === 1 ? "specification" : "specifications"} at ${shortCommit(head)}`}
      </span>
      {paths.length > 0 && (
        <ul className="repository-preview-list" aria-label="Specifications on this branch">
          {paths.map((path) => (
            <li key={path} title={path}>
              {path}
            </li>
          ))}
        </ul>
      )}
    </div>
  );
}
