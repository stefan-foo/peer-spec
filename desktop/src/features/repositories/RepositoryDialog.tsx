import {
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
  InfoButton,
  InlineNotice,
  ModalDialog,
  SearchField,
  type MenuAction,
  SegmentedControl,
  useFocusAfterBusy,
} from "../../components";
import type {
  CatalogSnapshot,
  ProjectRow,
  RepositoryBranch,
  RecentBranch,
  RepositorySnapshot,
} from "../../generated/bindings";
import { describeFailure } from "../../ipc/host";
import {
  deleteRepositoryWorktree,
  fetchRepositoryBranches,
  openRepositoryWorktree,
  previewRepositoryWorktreeDeletion,
  repositoryBranchPreview,
  repositorySwitchCarry,
  repositoryRecentBranches,
  switchRepositoryBranch,
} from "../../ipc/repositories";
import { useAnchoredOverlay, useDismissOnOutsidePress } from "../../components/anchoredOverlay";
import { writeClipboardText } from "../../ipc/clipboard";
import { currentPlatform, shortcutLabel } from "../../theme/platform";
import { WorktreesTab } from "./WorktreesTab";
import { BranchPreview } from "./BranchPreview";
import { BranchList } from "./BranchList";
import { branchRows, branchActionKinds } from "./branchListModel";
import { RepositoryRoute } from "./RepositoryRoute";
import { SourceBranchPicker } from "./SourceBranchPicker";
import { OperationControls } from "./OperationControls";
import { type RepositoryEntry, currentLocalBranch, isLinkedWorktree } from "./repositoryModel";
import { useRepositoryOperation } from "./useRepositoryOperation";
import { type OpenedWorktree, WorktreeCheckoutDialog } from "./WorktreeCheckoutDialog";
import { WorktreeDeletionDialog } from "./WorktreeDeletionDialog";

import "./repositories.css";

type View = "branches" | "worktrees";

/** The sheet shown over the Git dialog, if any. */
type Overlay =
  | { kind: "checkout"; reference: string; useExisting: boolean }
  | { kind: "blocked"; reference: string; conflicting: string[]; outside: boolean }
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
export interface RepositoryDialogHandle {
  requestClose: () => void;
}

export interface RepositoryDialogProps {
  ref?: Ref<RepositoryDialogHandle>;
  /** Footer entry opens a compact popover before the full Git dialog. */
  anchor?: RefObject<HTMLButtonElement | null>;
  project: ProjectRow;
  entry: RepositoryEntry;
  /** Reads the repository again on window focus and after every command. */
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
 * Git navigation opens from the footer as a popover or directly as a modal dialog. Both surfaces
 * own the same explicit, cancellable commands and confirmation overlays. Reading never writes Git.
 */
export function RepositoryDialog({
  ref,
  project,
  entry,
  anchor,
  onRefresh,
  onCatalogChanged,
  onWorktreeOpened,
  onWorktreeDeleted,
  onClose,
}: RepositoryDialogProps) {
  const { snapshot } = entry;
  const [expanded, setExpanded] = useState(anchor === undefined);
  const compact = !expanded && anchor !== undefined;
  const popover = useRef<HTMLDivElement>(null);
  const noAnchor = useRef<HTMLButtonElement>(null);
  const [recent, setRecent] = useState<RecentBranch[]>([]);
  const [recentFailure, setRecentFailure] = useState<string | null>(null);
  const [branchSource, setBranchSource] = useState<string | null>(null);
  const [notice, setNotice] = useState<string | null>(null);
  const [view, setView] = useState<View>("branches");
  const [query, setQuery] = useState("");
  const [selectedReference, setSelectedReference] = useState<string | undefined>(undefined);
  const [selectedWorktree, setSelectedWorktree] = useState<string | undefined>(undefined);
  const [overlay, setOverlay] = useState<Overlay | null>(null);
  const [creatingBranch, setCreatingBranch] = useState(false);
  const [newBranch, setNewBranch] = useState("");
  const [commandFailure, setCommandFailure] = useState<CommandFailure | null>(null);
  const [previewingDeletion, setPreviewingDeletion] = useState(false);
  const [checkingCheckout, setCheckingCheckout] = useState(false);
  const checkoutCancelled = useRef(false);
  const restoreAnchorFocus = useRef(false);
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
      if (restoreAnchorFocus.current && anchor?.current?.isConnected === true) {
        const button = anchor.current;
        // Child modal cleanup must remove its inert background before the footer can take focus.
        queueMicrotask(() => {
          if (button.isConnected) button.focus({ preventScroll: true });
        });
      }
    },
    [anchor],
  );

  const readable = snapshot !== undefined && snapshot !== null;
  // The dialog opens on its search field. This effect runs after the modal dialog's own, which
  // would otherwise focus the first control when it opens; it runs again when the lists appear.
  const searchRef = useRef<HTMLInputElement>(null);
  useEffect(() => {
    searchRef.current?.focus();
  }, [readable, compact]);
  const allBranches = readable ? branchRows(snapshot, query) : [];
  const recentReferences = new Set(recent.map((branch) => branch.reference));
  const branches =
    compact && query === "" && recent.length > 0
      ? allBranches
          .filter((branch) => recentReferences.has(branch.reference))
          .sort(
            (left, right) =>
              recent.findIndex((branch) => branch.reference === left.reference) -
              recent.findIndex((branch) => branch.reference === right.reference),
          )
      : allBranches;
  // The current branch and worktree are selected until the user picks another, as in the native sheet.
  const current = readable ? currentLocalBranch(snapshot) : undefined;
  const shownReference = selectedReference ?? current?.reference;
  const shownWorktree = selectedWorktree ?? (readable ? snapshot.root : undefined);
  const selectedBranch = branches.find((branch) => branch.reference === shownReference);

  const working = operation.running !== null || previewingDeletion || checkingCheckout;
  useDismissOnOutsidePress(compact && overlay === null && !working, popover, anchor ?? noAnchor, onClose);
  useAnchoredOverlay(compact, popover, anchor ?? noAnchor, "start", 6);
  useEffect(() => {
    const refreshOnFocus = () => {
      onRefresh();
    };
    window.addEventListener("focus", refreshOnFocus);
    return () => {
      window.removeEventListener("focus", refreshOnFocus);
    };
  }, [onRefresh]);
  useEffect(() => {
    if (!compact || !readable) return;
    let current = true;
    repositoryRecentBranches(project.id, 5).then(
      (items) => {
        if (current) {
          setRecent(items);
          setRecentFailure(null);
        }
      },
      (error: unknown) => {
        if (current) setRecentFailure(describeFailure(error));
      },
    );
    return () => {
      current = false;
    };
  }, [compact, readable, project.id, snapshot?.revision]);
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

  const switchBranch = async (reference: string, branchName: string | null): Promise<boolean> => {
    if (!readable) {
      return false;
    }
    setCommandFailure(null);
    setNotice(null);
    checkoutCancelled.current = false;
    setCheckingCheckout(true);
    const isCancelled = () => checkoutCancelled.current;
    let carried: number;
    try {
      const preview = await repositoryBranchPreview(project.id, reference);
      if (isCancelled()) return false;
      const carry = await repositorySwitchCarry(project.id, preview.head);
      if (isCancelled()) return false;
      if (carry.outside_changes || carry.conflicting.length > 0) {
        setOverlay({
          kind: "blocked",
          reference,
          conflicting: carry.conflicting,
          outside: carry.outside_changes,
        });
        return false;
      }
      carried = carry.carried;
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
    if (done && carried > 0) setNotice("Your specification changes came along.");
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
    if (checkingCheckout) {
      checkoutCancelled.current = true;
    } else if (operation.running !== null) {
      operation.cancel();
    } else if (!previewingDeletion) {
      restoreAnchorFocus.current = true;
      onClose();
    }
  };
  useImperativeHandle(ref, () => ({ requestClose: closeOrStop }));

  const busy = entry.loading;
  const shownFailure = commandFailure?.message ?? entry.failure ?? recentFailure;
  const newBranchFrom = (reference: string) => {
    setBranchSource(reference);
    setCreatingBranch(true);
  };
  const branchActions = (branch: RepositoryBranch): MenuAction[] =>
    branchActionKinds(branch, snapshot?.root ?? "").map((kind) => {
      switch (kind) {
        case "checkout":
          return {
            id: kind,
            label: "Check out here",
            disabled: working,
            onSelect: () => {
              void switchBranch(branch.reference, null);
            },
          };
        case "worktree":
          return {
            id: kind,
            label: "Check out in new worktree…",
            disabled: working,
            shortcut: shortcutLabel({ key: "enter" }, currentPlatform),
            onSelect: () => {
              setOverlay({ kind: "checkout", reference: branch.reference, useExisting: false });
            },
          };
        case "open":
          return {
            id: kind,
            label: "Open its worktree",
            disabled: working,
            onSelect: () => {
              if (branch.worktree_path !== null) void openWorktree(branch.worktree_path);
            },
          };
        case "new":
          return {
            id: kind,
            label: "New branch from this…",
            disabled: working,
            separated: true,
            onSelect: () => {
              newBranchFrom(branch.reference);
            },
          };
        case "copy":
          return {
            id: kind,
            label: "Copy name",
            onSelect: () => {
              void writeClipboardText(branch.name).catch((error: unknown) => {
                setCommandFailure({ message: describeFailure(error), settledRevision: null });
              });
            },
          };
      }
    });
  const content = (
    <>
      <div className="repository-heading">
        <span className="repository-project">{project.label}</span>
        <InfoButton
          title="About Git worktrees"
          details="Check out here changes the files in this worktree. A new worktree keeps your current branch and edits in place. Deleting a clean linked worktree keeps its branch and discussions; the current, main and locked worktrees cannot be deleted."
        />
        <IconButton
          variant="borderless"
          size="small"
          label="Close Git"
          icon={<Icon name="close" size={13} />}
          onClick={closeOrStop}
          disabled={working}
        />
      </div>
      {readable ? (
        <>
          <div className="repository-current">
            <RepositoryRoute snapshot={snapshot} />
            <div className="repository-current-head">
              <span className="repository-caption" data-changes={snapshot.has_changes}>
                {snapshot.has_changes ? "Local changes" : "Clean"}
              </span>
              <Button
                disabled={working || busy}
                onClick={() => {
                  void fetchBranches();
                }}
              >
                Fetch
              </Button>
            </div>
            {!compact && (
              <span className="repository-caption repository-path" title={snapshot.root}>
                {isLinkedWorktree(snapshot) ? "Linked worktree · " : "Main worktree · "}
                {snapshot.root}
              </span>
            )}
          </div>
          {!compact && (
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
          )}
          <div
            onKeyDown={(event) => {
              if ((view !== "branches" && !compact) || branches.length === 0 || working) return;
              const branch =
                branches.find((candidate) => candidate.reference === shownReference) ?? branches[0];
              if (branch === undefined) return;
              if (event.key === "ArrowDown") {
                event.preventDefault();
                setSelectedReference(branch.reference);
                const surface = event.currentTarget.parentElement;
                surface?.querySelector<HTMLElement>(".repository-branch-list [role=listbox]")?.focus();
              } else if (event.key === "Enter") {
                event.preventDefault();
                const action = branchActions(branch).find(
                  (candidate) =>
                    "onSelect" in candidate &&
                    (!(event.ctrlKey || event.metaKey) || candidate.id === "worktree"),
                );
                if (action !== undefined && "onSelect" in action) action.onSelect();
              }
            }}
          >
            <SearchField
              label={view === "branches" || compact ? "Find branch" : "Find worktree"}
              query={query}
              onQueryChange={setQuery}
              inputRef={searchRef}
            />
          </div>
          {compact && query.trim() === "" && recent.length > 0 && (
            <span className="repository-caption">Recent</span>
          )}
          <div className="repository-list">
            {view === "branches" || compact ? (
              <BranchList
                snapshot={snapshot}
                branches={branches}
                query={query}
                selected={shownReference}
                onSelect={setSelectedReference}
                actions={branchActions}
                disabled={working}
              />
            ) : (
              <WorktreesTab
                snapshot={snapshot}
                query={query}
                selected={shownWorktree}
                onSelect={setSelectedWorktree}
                onOpen={(path) => {
                  void openWorktree(path);
                }}
                onDelete={(path) => {
                  void requestDeletion(path);
                }}
                disabled={working}
              />
            )}
          </div>
          {(view === "branches" || compact) &&
            query.trim() !== "" &&
            current !== undefined &&
            !snapshot.branches.some(
              (branch) => branch.name.toLocaleLowerCase() === query.trim().toLocaleLowerCase(),
            ) && (
              <div className="repository-create-branch">
                <Button
                  disabled={working}
                  onClick={() => {
                    setNewBranch(query.trim());
                    newBranchFrom(current.reference);
                  }}
                >
                  Create branch “{query.trim()}” from {current.name}…
                </Button>
              </div>
            )}
          <div className="repository-actions">
            <Button
              disabled={working || snapshot.branches.length === 0}
              onClick={() => {
                const reference = current?.reference ?? snapshot.branches[0]?.reference;
                if (reference !== undefined) newBranchFrom(reference);
              }}
            >
              New branch…
            </Button>
            {!compact && (
              <Button
                disabled={working || snapshot.branches.length === 0}
                onClick={() => {
                  const reference =
                    selectedBranch?.reference ?? current?.reference ?? snapshot.branches[0]?.reference;
                  if (reference !== undefined)
                    setOverlay({ kind: "checkout", reference, useExisting: false });
                }}
              >
                New worktree…
              </Button>
            )}
            {compact && (
              <Button
                onClick={() => {
                  setExpanded(true);
                  setQuery("");
                }}
              >
                All branches and worktrees…
              </Button>
            )}
          </div>
          {creatingBranch && (
            <form
              className="repository-new-branch"
              onSubmit={(event) => {
                event.preventDefault();
                const reference = branchSource ?? current?.reference;
                if (reference !== undefined)
                  void switchBranch(reference, newBranch.trim()).then((done) => {
                    if (done) {
                      setNewBranch("");
                      setCreatingBranch(false);
                    }
                  });
              }}
            >
              <SourceBranchPicker
                id="new-branch-source"
                branches={snapshot.branches}
                reference={branchSource ?? current?.reference ?? ""}
                onChange={setBranchSource}
              />
              <div className="repository-new-branch-row">
                <input
                  type="text"
                  className="repository-text-field"
                  aria-label="New branch name"
                  placeholder="New branch name"
                  value={newBranch}
                  disabled={working}
                  onChange={(event) => {
                    setNewBranch(event.target.value);
                  }}
                />
                <Button submit disabled={working || newBranch.trim() === ""}>
                  Create and check out
                </Button>
                <Button
                  disabled={working}
                  onClick={() => {
                    setCreatingBranch(false);
                  }}
                >
                  Cancel
                </Button>
              </div>
            </form>
          )}
          {!compact && view === "branches" && selectedBranch !== undefined && (
            <BranchPreview
              key={`${selectedBranch.reference}@${snapshot.revision}`}
              projectId={project.id}
              reference={selectedBranch.reference}
            />
          )}
        </>
      ) : (
        busy && <p className="dialog-note">Reading repository…</p>
      )}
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
      {checkingCheckout && (
        <Button
          onClick={() => {
            checkoutCancelled.current = true;
          }}
        >
          Cancel
        </Button>
      )}
      <OperationControls
        operation={operation}
        idleStatus={previewingDeletion ? "Reading worktree…" : checkingCheckout ? "Checking checkout…" : ""}
      />
    </>
  );
  return (
    <>
      {compact ? (
        <div
          ref={popover}
          className="repository-popover"
          popover="manual"
          role="dialog"
          aria-label="Git"
          onKeyDown={(event) => {
            if (
              event.key === "Escape" &&
              !(event.target instanceof Element && event.target.closest("[role=menu]") !== null)
            ) {
              event.preventDefault();
              event.stopPropagation();
              closeOrStop();
            }
          }}
        >
          {content}
        </div>
      ) : (
        <ModalDialog title="Git" onCancel={closeOrStop} className="repository-dialog">
          {content}
        </ModalDialog>
      )}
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
      {overlay?.kind === "blocked" && (
        <ModalDialog
          title="Changes in the way"
          onCancel={() => {
            setOverlay(null);
          }}
          className="worktree-deletion-dialog"
        >
          <div className="repository-deletion-text">
            {overlay.outside && <p>Changes outside the specification folders must stay in this worktree.</p>}
            {overlay.conflicting.length > 0 && (
              <>
                <p>These files would be overwritten:</p>
                <ul className="repository-blocked-files">
                  {overlay.conflicting.map((path) => (
                    <li key={path}>{path}</li>
                  ))}
                </ul>
              </>
            )}
            <div className="dialog-actions">
              <Button
                autoFocus
                onClick={() => {
                  setOverlay(null);
                }}
              >
                Cancel
              </Button>
              <Button
                variant="prominent"
                onClick={() => {
                  setOverlay({ kind: "checkout", reference: overlay.reference, useExisting: false });
                }}
              >
                Check out in new worktree…
              </Button>
            </div>
          </div>
        </ModalDialog>
      )}
    </>
  );
}
