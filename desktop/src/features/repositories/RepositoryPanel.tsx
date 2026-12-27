import {
  type ReactNode,
  type Ref,
  type RefObject,
  useEffect,
  useImperativeHandle,
  useLayoutEffect,
  useRef,
  useState,
} from "react";
import {
  Button,
  Icon,
  IconButton,
  InlineNotice,
  type MenuAction,
  SearchField,
  useFocusAfterBusy,
} from "../../components";
import type { CatalogSnapshot, ProjectRow, RecentBranch, RepositorySnapshot } from "../../generated/bindings";
import { writeClipboardText } from "../../ipc/clipboard";
import { describeFailure } from "../../ipc/host";
import {
  deleteRepositoryWorktree,
  fetchRepositoryBranches,
  openRepositoryWorktree,
  previewRepositoryWorktreeDeletion,
  repositoryBranchPreview,
  repositoryRecentBranches,
  repositorySwitchCarry,
  switchRepositoryBranch,
} from "../../ipc/repositories";
import { currentPlatform, shortcutLabel } from "../../theme/platform";
import { type GitRow, gitRows, rowActionKinds, worktreeRows } from "./branchListModel";
import { ChangedFileList, ChangesDialog, useRepositoryChanges } from "./ChangedFiles";
import { CheckoutBlockedDialog } from "./CheckoutBlockedDialog";
import { CurrentBranchHeader } from "./CurrentBranchHeader";
import { GitRowList, runRow } from "./GitRowList";
import { MiddleTruncatedName } from "./MiddleTruncatedName";
import { NewBranchForm } from "./NewBranchForm";
import { OperationControls } from "./OperationControls";
import {
  type RepositoryEntry,
  canOpenWorktree,
  currentLocalBranch,
  deletionUnavailableReason,
} from "./repositoryModel";
import { useRepositoryOperation } from "./useRepositoryOperation";
import { type OpenedWorktree, WorktreeCheckoutDialog } from "./WorktreeCheckoutDialog";
import { WorktreeDeletionDialog } from "./WorktreeDeletionDialog";

import "./repositories.css";

/** The sheet opened by the Git panel, if any. */
type Overlay =
  | { kind: "checkout"; reference: string }
  | { kind: "blocked"; reference: string; branch: string; conflicting: string[] }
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

/** The sidebar asks the owning surface to stop or close, without discarding an active command. */
export interface RepositoryPanelHandle {
  requestClose: () => void;
  focusSearch: () => void;
  canSwitchProject: boolean;
}

export interface RepositoryPanelProps {
  ref?: Ref<RepositoryPanelHandle>;
  /** The sidebar's Git control, which can take focus again after closing. */
  focusReturn: RefObject<HTMLButtonElement | null>;
  visible: boolean;
  moveControl?: ReactNode;
  project: ProjectRow;
  entry: RepositoryEntry;
  /** Reads the repository again on window focus and after every command. */
  onRefresh: () => void;
  /** A command changed the catalog (a switch, a deletion, a stopped create): read it again. */
  onCatalogChanged: () => void;
  /** A worktree opened as a project: the host selects it and closes this panel. */
  onWorktreeOpened: (opened: OpenedWorktree) => void;
  /** A worktree was deleted; `catalog` is the catalog without the projects that closed with it. */
  onWorktreeDeleted: (catalog: CatalogSnapshot) => void;
  onClose: () => void;
}

/**
 * The one Git surface of a project: the current branch with its remote, then the branches with
 * their search field, the worktrees and the uncommitted files, each with its own list; they stand
 * side by side in the bottom dock and below each other in a side dock. It owns the explicit,
 * cancellable Git commands and the sheets they may need (the worktree sheet, the checkout and
 * deletion confirmations). Reading never writes Git; opening reads local state only.
 */
export function RepositoryPanel({
  ref,
  project,
  entry,
  focusReturn,
  visible,
  moveControl,
  onRefresh,
  onCatalogChanged,
  onWorktreeOpened,
  onWorktreeDeleted,
  onClose,
}: RepositoryPanelProps) {
  const { snapshot } = entry;
  const panel = useRef<HTMLDivElement>(null);
  const searchRef = useRef<HTMLInputElement>(null);
  const [recent, setRecent] = useState<RecentBranch[]>([]);
  const [recentFailure, setRecentFailure] = useState<string | null>(null);
  const [notice, setNotice] = useState<string | null>(null);
  const [creating, setCreating] = useState(false);
  const [branchSource, setBranchSource] = useState<string | null>(null);
  const [newBranch, setNewBranch] = useState("");
  const [query, setQuery] = useState("");
  const [selectedId, setSelectedId] = useState<string | undefined>(undefined);
  const [selectedTree, setSelectedTree] = useState<string | undefined>(undefined);
  const [selectedChange, setSelectedChange] = useState<string | undefined>(undefined);
  /** The file whose changes are shown, over any other sheet. */
  const [shownFile, setShownFile] = useState<string | null>(null);
  const [overlay, setOverlay] = useState<Overlay | null>(null);
  const [commandFailure, setCommandFailure] = useState<CommandFailure | null>(null);
  const [previewingDeletion, setPreviewingDeletion] = useState(false);
  const [checkingCheckout, setCheckingCheckout] = useState(false);
  const checkoutCancelled = useRef(false);
  const restoreFocus = useRef(false);
  const operation = useRepositoryOperation();
  useLayoutEffect(
    () => () => {
      // A read may settle after navigation removed the surface. It must never start a checkout.
      checkoutCancelled.current = true;
    },
    [],
  );

  useEffect(
    () => () => {
      if (!restoreFocus.current) return;
      // Child modal cleanup and the dock's layout change settle before focus returns.
      queueMicrotask(() => {
        const footer = focusReturn.current;
        const target =
          footer?.isConnected && footer.closest("[inert]") === null
            ? footer
            : document.querySelector<HTMLElement>('[data-focus-key="git-toggle"]');
        target?.focus({ preventScroll: true });
      });
    },
    [focusReturn],
  );

  const readable = snapshot !== undefined && snapshot !== null;
  const changes = useRepositoryChanges(project.id, snapshot, visible);
  // The popover opens on its search field, and returns to it after the new-branch form. This
  // effect runs again when the repository first arrives.
  useEffect(() => {
    if (visible && !creating) searchRef.current?.focus();
  }, [visible, readable, creating]);
  // A sheet that closes takes the focus with it; the popover (and its Escape) must not lose it.
  const overlayWasOpen = useRef(false);
  useEffect(() => {
    if (overlay !== null) {
      overlayWasOpen.current = true;
    } else if (overlayWasOpen.current) {
      overlayWasOpen.current = false;
      if (!creating) searchRef.current?.focus();
    }
  }, [overlay, creating]);
  const rows = readable ? gitRows(snapshot, query, recent) : [];
  const current = readable ? currentLocalBranch(snapshot) : undefined;
  const shownId = rows.find((row) => row.id === selectedId)?.id ?? rows[0]?.id;
  const previewed = rows.find((row) => row.id === selectedId && row.kind === "branch")?.id;
  const trimmed = query.trim();
  const canCreateFromQuery =
    readable &&
    trimmed !== "" &&
    current !== undefined &&
    !snapshot.branches.some((branch) => branch.name.toLocaleLowerCase() === trimmed.toLocaleLowerCase());

  const working = operation.running !== null || previewingDeletion || checkingCheckout;
  useEffect(() => {
    if (!visible) return;
    onRefresh();
    const refreshOnFocus = () => {
      onRefresh();
    };
    window.addEventListener("focus", refreshOnFocus);
    return () => {
      window.removeEventListener("focus", refreshOnFocus);
    };
  }, [visible, onRefresh]);
  useEffect(() => {
    if (!readable) return;
    let live = true;
    repositoryRecentBranches(project.id, 5).then(
      (items) => {
        if (live) {
          setRecent(items);
          setRecentFailure(null);
        }
      },
      (error: unknown) => {
        if (live) setRecentFailure(describeFailure(error));
      },
    );
    return () => {
      live = false;
    };
  }, [readable, project.id, snapshot?.revision]);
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

  /**
   * Checks `reference` out (creating `branchName` from it when given) unless uncommitted files are
   * in the way, which it names. Other uncommitted work comes along, as with `git switch`, and the
   * panel says so.
   */
  const switchBranch = async (reference: string, branchName: string | null): Promise<boolean> => {
    if (!readable) {
      return false;
    }
    setCommandFailure(null);
    setNotice(null);
    checkoutCancelled.current = false;
    setCheckingCheckout(true);
    const isCancelled = () => checkoutCancelled.current;
    let carries: boolean;
    try {
      const preview = await repositoryBranchPreview(project.id, reference);
      if (isCancelled()) return false;
      const carry = await repositorySwitchCarry(project.id, preview.head);
      if (isCancelled()) return false;
      const conflicting = [...carry.conflicting, ...carry.outside_conflicting];
      if (conflicting.length > 0) {
        const branch = snapshot.branches.find((candidate) => candidate.reference === reference);
        setOverlay({ kind: "blocked", reference, branch: branch?.name ?? reference, conflicting });
        return false;
      }
      carries = carry.outside_changes || carry.carried > 0;
    } catch (error: unknown) {
      if (!isCancelled()) setCommandFailure({ message: describeFailure(error), settledRevision: null });
      return false;
    } finally {
      setCheckingCheckout(false);
    }
    const result = await operation.run("Checking out branch…", (id) =>
      switchRepositoryBranch(
        id,
        project.id,
        project.catalog_generation,
        snapshot.revision,
        reference,
        branchName,
      ),
    );
    const done = finish(result);
    // The core publishes the catalog it rediscovered; read it again either way, since a stopped
    // switch may have changed the checkout partway.
    onCatalogChanged();
    if (done && carries) setNotice("Your uncommitted changes came along.");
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
    if (checkingCheckout) {
      checkoutCancelled.current = true;
    } else if (operation.running !== null) {
      operation.cancel();
    } else if (!previewingDeletion) {
      restoreFocus.current = true;
      onClose();
    }
  };
  useImperativeHandle(ref, () => ({
    requestClose: closeOrStop,
    focusSearch: () => searchRef.current?.focus(),
    canSwitchProject: !working && overlay === null && !(creating && newBranch !== ""),
  }));

  const startNewBranch = (source: string | null, name: string) => {
    setBranchSource(source);
    setNewBranch(name);
    setCreating(true);
  };
  const leaveNewBranch = () => {
    setCreating(false);
    setNewBranch("");
  };

  const actionsFor = (row: GitRow): MenuAction[] =>
    rowActionKinds(row).map((kind): MenuAction => {
      switch (kind) {
        case "checkout":
          return {
            id: kind,
            label: "Check out",
            disabled: working,
            onSelect: () => {
              if (row.kind === "branch") void switchBranch(row.branch.reference, null);
            },
          };
        case "worktree":
          return {
            id: kind,
            label: "Check out in new worktree…",
            disabled: working,
            shortcut: shortcutLabel({ key: "enter" }, currentPlatform),
            onSelect: () => {
              if (row.kind === "branch") setOverlay({ kind: "checkout", reference: row.branch.reference });
            },
          };
        case "open":
          return {
            id: kind,
            label: "Open worktree",
            disabled: working || (row.kind === "worktree" && !canOpenWorktree(row.tree)),
            onSelect: () => {
              if (row.kind === "worktree") void openWorktree(row.tree.path);
            },
          };
        case "new":
          return {
            id: kind,
            label: "New branch from this…",
            disabled: working,
            separated: true,
            onSelect: () => {
              if (row.branch !== null) startNewBranch(row.branch.reference, "");
            },
          };
        case "copy":
          return {
            id: kind,
            label: "Copy name",
            onSelect: () => {
              if (row.branch === null) return;
              void writeClipboardText(row.branch.name).catch((error: unknown) => {
                setCommandFailure({ message: describeFailure(error), settledRevision: null });
              });
            },
          };
        case "delete": {
          const reason =
            row.kind === "worktree" && readable
              ? deletionUnavailableReason(snapshot, snapshot.worktrees, row.tree.path)
              : "Select a worktree";
          return {
            id: kind,
            label: "Delete worktree…",
            destructive: true,
            separated: true,
            disabled: working || reason !== null,
            title: reason ?? undefined,
            onSelect: () => {
              if (row.kind === "worktree") void requestDeletion(row.tree.path);
            },
          };
        }
      }
    });

  const focusList = () => {
    panel.current?.querySelector<HTMLElement>(".repository-branches [role=listbox]")?.focus();
  };

  const busy = entry.loading;
  const shownFailure =
    commandFailure?.message ?? entry.failure ?? (readable ? (recentFailure ?? changes.failure) : null);
  const trees = readable ? worktreeRows(snapshot) : [];
  const changedFiles = changes.loaded?.changes ?? [];
  const newWorktreeSource = readable ? (current?.reference ?? snapshot.branches[0]?.reference) : undefined;
  const sourceReference =
    branchSource ?? current?.reference ?? (readable ? snapshot.branches[0]?.reference : undefined);
  const createBranch = () => {
    if (sourceReference === undefined) return;
    void switchBranch(sourceReference, newBranch.trim()).then((done) => {
      if (done) leaveNewBranch();
    });
  };

  return (
    <>
      <div
        ref={panel}
        className="repository-panel"
        onKeyDown={(event) => {
          if (
            event.key === "Escape" &&
            !(event.target instanceof Element && event.target.closest("[role=menu]") !== null)
          ) {
            event.preventDefault();
            event.stopPropagation();
            if (creating && !working) leaveNewBranch();
            else closeOrStop();
          }
        }}
      >
        <header className="repository-panel-top">
          <div className="repository-panel-title">
            <strong>Git</strong>
            <span title={project.label}>{project.label}</span>
          </div>
          {readable && (
            <CurrentBranchHeader
              snapshot={snapshot}
              fetchDisabled={working || busy}
              onFetch={() => {
                void fetchBranches();
              }}
            />
          )}
          <div className="repository-panel-controls">
            {moveControl}
            <IconButton
              size="small"
              variant="borderless"
              label="Close Git"
              icon={<Icon name="close" />}
              onClick={closeOrStop}
            />
          </div>
        </header>
        {readable ? (
          <div className="repository-sections">
            <section className="repository-branches" aria-label="Branches">
              {creating ? (
                <NewBranchForm
                  branches={snapshot.branches}
                  source={sourceReference ?? ""}
                  onSourceChange={setBranchSource}
                  name={newBranch}
                  onNameChange={setNewBranch}
                  working={working}
                  onCancel={leaveNewBranch}
                  onSubmit={createBranch}
                />
              ) : (
                <>
                  <div
                    className="repository-section-head repository-search"
                    onKeyDown={(event) => {
                      if (working || !(event.target instanceof HTMLInputElement)) return;
                      if (event.key === "ArrowDown" && rows.length > 0) {
                        event.preventDefault();
                        setSelectedId(shownId);
                        focusList();
                      } else if (event.key === "Enter") {
                        event.preventDefault();
                        const row = rows.find((candidate) => candidate.id === shownId);
                        if (row !== undefined) runRow(actionsFor(row), event.ctrlKey || event.metaKey);
                        else if (canCreateFromQuery) startNewBranch(current.reference, trimmed);
                      }
                    }}
                  >
                    <SearchField
                      label="Find branch"
                      query={query}
                      onQueryChange={(next) => {
                        setQuery(next);
                        setSelectedId(undefined);
                      }}
                      inputRef={searchRef}
                    />
                    <IconButton
                      size="small"
                      label="New branch…"
                      icon={<Icon name="add" size={14} />}
                      disabled={working || snapshot.branches.length === 0}
                      onClick={() => {
                        startNewBranch(null, "");
                      }}
                    />
                  </div>
                  <div className="repository-list">
                    <GitRowList
                      label="Branches"
                      snapshot={snapshot}
                      projectId={project.id}
                      rows={rows}
                      query={query}
                      emptyText={trimmed === "" ? "No other branches" : "No matching branches"}
                      selected={shownId}
                      previewed={previewed}
                      onSelect={setSelectedId}
                      actions={actionsFor}
                      disabled={working}
                      onLeaveTop={() => {
                        searchRef.current?.focus();
                      }}
                      onTypeAhead={() => {
                        searchRef.current?.focus();
                      }}
                    />
                    {canCreateFromQuery && (
                      <button
                        type="button"
                        className="repository-create-row"
                        disabled={working}
                        title={`New branch from ${current.name}`}
                        onClick={() => {
                          startNewBranch(current.reference, trimmed);
                        }}
                      >
                        <Icon name="add" size={12} />
                        <span>Create branch</span>
                        <MiddleTruncatedName text={trimmed} />
                      </button>
                    )}
                  </div>
                </>
              )}
            </section>
            <section className="repository-worktrees" aria-label="Worktrees">
              <div className="repository-section-head">
                <h3>Worktrees</h3>
                <span className="repository-caption">{trees.length}</span>
                <IconButton
                  size="small"
                  label="New worktree…"
                  icon={<Icon name="add" size={14} />}
                  disabled={working || newWorktreeSource === undefined}
                  onClick={() => {
                    if (newWorktreeSource !== undefined)
                      setOverlay({ kind: "checkout", reference: newWorktreeSource });
                  }}
                />
              </div>
              <div className="repository-list">
                <GitRowList
                  label="Worktrees"
                  snapshot={snapshot}
                  projectId={project.id}
                  rows={trees}
                  emptyText="No worktrees"
                  selected={trees.find((row) => row.id === selectedTree)?.id}
                  onSelect={setSelectedTree}
                  actions={actionsFor}
                  disabled={working}
                />
              </div>
            </section>
            <section className="repository-changes" aria-label="Changes">
              <div className="repository-section-head">
                <h3>Changes</h3>
                {changes.loaded !== null && (
                  <span className="repository-caption">
                    {changedFiles.length < changes.loaded.total
                      ? `first ${String(changedFiles.length)} of ${String(changes.loaded.total)}`
                      : changes.loaded.total}
                  </span>
                )}
              </div>
              {changes.loaded !== null && (
                <div className="repository-list">
                  <ChangedFileList
                    label="Changes"
                    changes={changedFiles}
                    selected={changedFiles.find((change) => change.path === selectedChange)?.path}
                    onSelect={setSelectedChange}
                    onOpen={setShownFile}
                  />
                </div>
              )}
            </section>
          </div>
        ) : busy ? (
          <p className="repository-reading">Reading repository…</p>
        ) : snapshot === null && shownFailure === null ? (
          <p className="repository-reading" role="status">
            This project is outside a Git repository.
          </p>
        ) : null}
        {shownFailure !== null && (
          <div className="repository-failure">
            <InlineNotice>{shownFailure}</InlineNotice>
          </div>
        )}
        {notice !== null && (
          <span className="repository-caption" role="status">
            {notice}
          </span>
        )}
        {operation.cancelFailure !== null && <InlineNotice>{operation.cancelFailure}</InlineNotice>}
        {readable && (
          <div className="repository-actions" data-idle={!working || undefined}>
            <OperationControls
              operation={operation}
              idleStatus={
                previewingDeletion ? "Reading worktree…" : checkingCheckout ? "Checking checkout…" : ""
              }
            />
            {checkingCheckout && (
              <Button
                onClick={() => {
                  checkoutCancelled.current = true;
                }}
              >
                Cancel
              </Button>
            )}
          </div>
        )}
      </div>
      {overlay?.kind === "checkout" && readable && (
        <WorktreeCheckoutDialog
          project={project}
          snapshot={snapshot}
          initialReference={overlay.reference}
          initialUseExisting={false}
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
      {overlay?.kind === "blocked" && readable && (
        <CheckoutBlockedDialog
          branch={overlay.branch}
          conflicting={overlay.conflicting}
          onShowChanges={setShownFile}
          onCancel={() => {
            setOverlay(null);
          }}
          onNewWorktree={() => {
            setOverlay({ kind: "checkout", reference: overlay.reference });
          }}
        />
      )}
      {shownFile !== null && (
        <ChangesDialog
          projectId={project.id}
          changes={changedFiles}
          initialPath={shownFile}
          onClose={() => {
            setShownFile(null);
          }}
        />
      )}
    </>
  );
}
