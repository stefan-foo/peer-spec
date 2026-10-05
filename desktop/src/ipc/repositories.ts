import type { RepositoryBranchPreview, RepositorySnapshot } from "../generated/bindings";
import { call } from "./host";

/**
 * `repository_snapshot`: the project's enclosing Git repository as Git reports it now, or `null`
 * when the project is not in one. Fails with `unavailable` when Git is missing or older than the
 * core's minimum; the message names the minimum.
 */
export function repositorySnapshot(projectId: string): Promise<RepositorySnapshot | null> {
  return call("repository_snapshot", { project_id: projectId });
}

/** `repository_branch_preview`: the specifications committed at `reference`, read without a checkout. */
export function repositoryBranchPreview(
  projectId: string,
  reference: string,
): Promise<RepositoryBranchPreview> {
  return call("repository_branch_preview", { project_id: projectId, reference });
}
