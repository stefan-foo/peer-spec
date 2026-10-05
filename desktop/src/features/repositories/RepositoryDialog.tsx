import { useEffect, useState } from "react";

import {
  Button,
  Icon,
  IconButton,
  InfoButton,
  InlineNotice,
  ModalDialog,
  SegmentedControl,
  SelectableList,
} from "../../components";
import type { ProjectRow, RepositoryBranchPreview } from "../../generated/bindings";
import { describeFailure } from "../../ipc/host";
import { repositoryBranchPreview } from "../../ipc/repositories";
import {
  type RepositoryEntry,
  checkoutName,
  filterBranches,
  filterWorktrees,
  isLinkedWorktree,
  isMainWorktree,
  shortCommit,
  worktreeName,
} from "./repositoryModel";
import { WorktreeIcon } from "./WorktreeIcon";

import "./repositories.css";

type View = "branches" | "worktrees";

type Preview =
  | { kind: "loading" }
  | { kind: "loaded"; preview: RepositoryBranchPreview }
  | { kind: "failed"; message: string };

interface RepositoryDialogProps {
  project: ProjectRow;
  entry: RepositoryEntry;
  /** Reads the repository again: the explicit refresh. */
  onRefresh: () => void;
  onClose: () => void;
}

/**
 * Git browser for the current project, read only (the inspection half of the native Git sheet):
 * the current checkout, then Branches and Worktrees as searchable lists, with the specifications
 * committed at the selected branch. Refresh reads Git again. Fetching, switching and creating
 * worktrees are changes (T4.3) and stay disabled. When Git is missing or too old the core's
 * message, which names the minimum, is shown instead of the lists (SCN-227).
 */
export function RepositoryDialog({ project, entry, onRefresh, onClose }: RepositoryDialogProps) {
  const { snapshot } = entry;
  const [view, setView] = useState<View>("branches");
  const [query, setQuery] = useState("");
  const [selectedReference, setSelectedReference] = useState<string | undefined>(undefined);
  const [selectedWorktree, setSelectedWorktree] = useState<string | undefined>(undefined);

  const branches =
    snapshot === undefined || snapshot === null ? [] : filterBranches(snapshot.branches, query);
  const worktrees =
    snapshot === undefined || snapshot === null ? [] : filterWorktrees(snapshot.worktrees, query);
  // The current branch and worktree are selected until the user picks another, as in the native sheet.
  const currentReference =
    snapshot === undefined || snapshot === null
      ? undefined
      : snapshot.branches.find((branch) => !branch.remote && branch.name === snapshot.branch)?.reference;
  const shownReference = selectedReference ?? currentReference;
  const shownWorktree = selectedWorktree ?? snapshot?.root;
  const selectedBranch = branches.find((branch) => branch.reference === shownReference);

  const busy = entry.loading;
  return (
    <ModalDialog title="Git" onCancel={onClose} className="repository-dialog">
      <div className="repository-heading">
        <span className="repository-project">{project.label}</span>
        <InfoButton
          title="About Git worktrees"
          details="Each worktree keeps its own specifications and discussions. Closing a project keeps its Git folder on disk. Switching branches, fetching and creating worktrees arrive in a later version."
        />
        <IconButton
          variant="borderless"
          size="small"
          label="Refresh branches and worktrees"
          icon={<Icon name="refresh" size={13} />}
          disabled={busy}
          onClick={onRefresh}
        />
      </div>
      {snapshot === undefined || snapshot === null ? (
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
            }}
            segments={[
              { value: "branches", label: "Branches" },
              { value: "worktrees", label: `Worktrees (${String(snapshot.worktrees.length)})` },
            ]}
          />
          <input
            type="search"
            className="repository-search"
            placeholder={view === "branches" ? "Find branch" : "Find worktree"}
            aria-label={view === "branches" ? "Find branch" : "Find worktree"}
            value={query}
            onChange={(event) => {
              setQuery(event.target.value);
            }}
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
                renderItem={(branch) => (
                  <div className="repository-row">
                    <Icon name="branch" size={13} />
                    <span className="repository-row-title" title={branch.name}>
                      {branch.name}
                    </span>
                    <span className="repository-caption">
                      {branch.worktree_path === null
                        ? branch.remote
                          ? "Remote"
                          : ""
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
                    <WorktreeIcon linked={!isMainWorktree(snapshot, tree.path)} size={13} />
                    <span className="repository-row-stack">
                      <span className="repository-row-title">{worktreeName(tree)}</span>
                      <span className="repository-caption repository-path" title={tree.path}>
                        {tree.path}
                      </span>
                    </span>
                    <span className="repository-caption">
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
          {view === "branches" && selectedBranch !== undefined && (
            <BranchPreview
              key={`${selectedBranch.reference}@${snapshot.revision}`}
              projectId={project.id}
              reference={selectedBranch.reference}
            />
          )}
        </>
      )}
      {entry.failure !== null && (
        <InlineNotice title={snapshot === undefined ? "Git unavailable" : "Couldn’t read the repository"}>
          {entry.failure}
        </InlineNotice>
      )}
      <div className="dialog-actions">
        <Button disabled title="Fetching arrives in a later version">
          Fetch branches
        </Button>
        <Button disabled title="Switching branches arrives in a later version">
          Switch branch
        </Button>
        <span className="repository-spacer" />
        <Button variant="prominent" onClick={onClose} autoFocus>
          Done
        </Button>
      </div>
    </ModalDialog>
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
