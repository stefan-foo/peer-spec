import type {
  AddProjectResult,
  CatalogSnapshot,
  CommitSource,
  RecentBranch,
  RepositoryBranchPreview,
  RepositoryChangeDiff,
  RepositoryChanges,
  RepositorySnapshot,
  SwitchCarry,
} from "../generated/bindings";
import { call } from "./host";

/**
 * `repository_snapshot`: the project's enclosing Git repository as Git reports it now, or `null`
 * when the project is not in one. Fails with `unavailable` when Git is missing or older than the
 * core's minimum; the message names the minimum.
 */
export function repositorySnapshot(projectId: string): Promise<RepositorySnapshot | null> {
  return call("repository_snapshot", { project_id: projectId });
}

/**
 * `repository_recent_branches`: at most `limit` branches recently checked out in the project's
 * worktree, newest first, from its HEAD reflog. Fails with `unavailable` outside Git.
 */
export function repositoryRecentBranches(projectId: string, limit: number): Promise<RecentBranch[]> {
  return call("repository_recent_branches", { project_id: projectId, limit });
}

/** `repository_changes`: the uncommitted files of the checkout that holds the project, untracked ones included. */
export function repositoryChanges(projectId: string): Promise<RepositoryChanges> {
  return call("repository_changes", { project_id: projectId });
}

/**
 * `repository_change_diff`: what changed in one uncommitted file since HEAD. Fails with `conflict`
 * when `path` has no uncommitted changes anymore.
 */
export function repositoryChangeDiff(projectId: string, path: string): Promise<RepositoryChangeDiff> {
  return call("repository_change_diff", { project_id: projectId, path });
}

/** `repository_branch_preview`: the specifications committed at `reference`, read without a checkout. */
export function repositoryBranchPreview(
  projectId: string,
  reference: string,
): Promise<RepositoryBranchPreview> {
  return call("repository_branch_preview", { project_id: projectId, reference });
}

/**
 * `repository_switch_carry`: what switching or moving the project's checkout forward to the full
 * commit `commit` (which the repository must hold) would do with its uncommitted work: the files
 * carried along and those in the way, inside and outside the specification roots.
 * Passive inspection, never the network.
 */
export function repositorySwitchCarry(projectId: string, commit: string): Promise<SwitchCarry> {
  return call("repository_switch_carry", { project_id: projectId, commit });
}

/**
 * `repository_commit_source`: where the full commit `commit`, last seen on a branch named `branch`
 * (`null`: detached), can be checked out from: the ref at the commit, the commit itself, or the
 * branch as a remote has it. Reads refs and objects only, never the network.
 */
export function repositoryCommitSource(
  projectId: string,
  branch: string | null,
  commit: string,
): Promise<CommitSource> {
  return call("repository_commit_source", { project_id: projectId, branch, commit });
}

/**
 * `fetch_repository_branches`: fetches the project's remotes (an explicit network command) and
 * returns the repository afterwards. Cancellable under `operationId`; Git's progress arrives as
 * `OperationProgressed` notices for it.
 */
export function fetchRepositoryBranches(operationId: string, projectId: string): Promise<RepositorySnapshot> {
  return call("fetch_repository_branches", { operation_id: operationId, project_id: projectId });
}

/**
 * `switch_repository_branch`: switches the checkout to `reference`, or creates `newBranch` from it,
 * against the generation and snapshot revision the interface displayed. Cancellable, with
 * progress as for fetch.
 */
export function switchRepositoryBranch(
  operationId: string,
  projectId: string,
  expectedGeneration: number,
  expectedRevision: string,
  reference: string,
  newBranch: string | null,
): Promise<CatalogSnapshot> {
  return call("switch_repository_branch", {
    operation_id: operationId,
    project_id: projectId,
    expected_generation: expectedGeneration,
    expected_revision: expectedRevision,
    reference,
    new_branch: newBranch,
  });
}

/**
 * `fast_forward_repository_branch`: moves the checkout's current branch forward to the full commit
 * `commit` (`git merge --ff-only`), against the generation and snapshot revision the interface
 * displayed; refused when the branch has commits `commit` lacks. Cancellable, with progress as for
 * fetch.
 */
export function fastForwardRepositoryBranch(
  operationId: string,
  projectId: string,
  expectedGeneration: number,
  expectedRevision: string,
  commit: string,
): Promise<CatalogSnapshot> {
  return call("fast_forward_repository_branch", {
    operation_id: operationId,
    project_id: projectId,
    expected_generation: expectedGeneration,
    expected_revision: expectedRevision,
    commit,
  });
}

/** `open_repository_worktree`: opens a worktree Git lists as its own project; cancellable. */
export function openRepositoryWorktree(
  operationId: string,
  projectId: string,
  path: string,
): Promise<AddProjectResult> {
  return call("open_repository_worktree", { operation_id: operationId, project_id: projectId, path });
}

/** What `create_repository_worktree` creates; the core validates every part against its preview. */
export interface WorktreeCreation {
  projectId: string;
  expectedGeneration: number;
  expectedRevision: string;
  reference: string;
  /** The head commit of the preview the person saw. */
  expectedBranchHead: string;
  /** The specifications to show; `null` shows all. */
  relativePaths: string[] | null;
  newBranch: string | null;
  detached: boolean;
}

/**
 * `create_repository_worktree`: creates a worktree in a folder the core allocates and opens it as
 * a project; cancellable. The destination is never chosen here (as in the native app).
 */
export function createRepositoryWorktree(
  operationId: string,
  creation: WorktreeCreation,
): Promise<AddProjectResult> {
  return call("create_repository_worktree", {
    operation_id: operationId,
    project_id: creation.projectId,
    expected_generation: creation.expectedGeneration,
    expected_revision: creation.expectedRevision,
    reference: creation.reference,
    expected_branch_head: creation.expectedBranchHead,
    relative_paths: creation.relativePaths,
    destination: null,
    new_branch: creation.newBranch,
    detached: creation.detached,
  });
}

/** What `create_commit_worktree` creates: a detached worktree at a commit the repository holds. */
export interface CommitWorktreeCreation {
  projectId: string;
  expectedGeneration: number;
  expectedRevision: string;
  /** The full commit name. */
  commit: string;
}

/** `create_commit_worktree`: creates a detached worktree at a commit, in a folder the core allocates, and opens it; cancellable. */
export function createCommitWorktree(
  operationId: string,
  creation: CommitWorktreeCreation,
): Promise<AddProjectResult> {
  return call("create_commit_worktree", {
    operation_id: operationId,
    project_id: creation.projectId,
    expected_generation: creation.expectedGeneration,
    expected_revision: creation.expectedRevision,
    commit: creation.commit,
  });
}

/** `preview_repository_worktree_deletion`: the worktree a deletion would remove, changing nothing. */
export function previewRepositoryWorktreeDeletion(
  projectId: string,
  path: string,
): Promise<RepositorySnapshot> {
  return call("preview_repository_worktree_deletion", { project_id: projectId, path });
}

/** `delete_repository_worktree`: removes the previewed clean linked worktree; its branch is kept. Cancellable. */
export function deleteRepositoryWorktree(
  operationId: string,
  projectId: string,
  expectedGeneration: number,
  expectedRevision: string,
  path: string,
  expectedWorktreeRevision: string,
): Promise<CatalogSnapshot> {
  return call("delete_repository_worktree", {
    operation_id: operationId,
    project_id: projectId,
    expected_generation: expectedGeneration,
    expected_revision: expectedRevision,
    path,
    expected_worktree_revision: expectedWorktreeRevision,
  });
}
