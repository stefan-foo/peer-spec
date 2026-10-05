import type { ProjectRow } from "../../generated/bindings";
import { Icon } from "../../components";
import { type RepositoryEntry, checkoutName, footerTitle, isLinkedWorktree } from "./repositoryModel";
import { WorktreeIcon } from "./WorktreeIcon";

interface RepositoryFooterProps {
  project: ProjectRow;
  entry: RepositoryEntry;
  onOpen: () => void;
}

/**
 * The sidebar's Git control for the current project (the native `RepositorySidebarControl`):
 * location icon, the checkout, an orange dot for local changes and a chevron. It opens the Git
 * browser. Absent when the project is outside Git; unavailable Git shows as `Git unavailable`.
 */
export function RepositoryFooter({ project, entry, onOpen }: RepositoryFooterProps) {
  const title = footerTitle(entry);
  if (title === null) {
    return null;
  }
  const { snapshot } = entry;
  const hasChanges = snapshot?.has_changes === true;
  const tooltip = `Git branches and worktrees · ${project.label}\n${snapshot?.root ?? project.path}`;
  return (
    <div className="sidebar-footer">
      <button
        type="button"
        className="sidebar-footer-button"
        title={tooltip}
        aria-label={`Git branches and worktrees for ${project.label}, ${title}`}
        onClick={onOpen}
      >
        <span className="sidebar-footer-icon">
          <WorktreeIcon
            linked={snapshot !== undefined && snapshot !== null && isLinkedWorktree(snapshot)}
            size={14}
          />
        </span>
        <span className="sidebar-footer-label">{title}</span>
        {hasChanges && <span className="repository-changes-dot" role="img" aria-label="Local changes" />}
        <Icon name="disclosure" size={9} />
      </button>
    </div>
  );
}

/** The project-row badge: where the checkout is (main or linked worktree) and what it has out. */
export function WorktreeBadge({ entry }: { entry: RepositoryEntry }) {
  const { snapshot } = entry;
  if (snapshot === null || snapshot === undefined) {
    return null;
  }
  const linked = isLinkedWorktree(snapshot);
  const location = linked ? "Linked worktree" : "Main worktree";
  return (
    <span
      className="tree-badge"
      role="img"
      title={`${location} · ${checkoutName(snapshot)}\n${snapshot.root}`}
      aria-label={`${location}, ${checkoutName(snapshot)}, ${snapshot.root}`}
    >
      <WorktreeIcon linked={linked} />
    </span>
  );
}
