import type { ProjectRow } from "../../generated/bindings";
import { Icon } from "../../components";
import { type RepositoryEntry, footerTitle } from "./repositoryModel";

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
    <button
      type="button"
      className="sidebar-footer-button"
      title={tooltip}
      aria-label={`Git branches and worktrees for ${project.label}, ${title}`}
      onClick={onOpen}
    >
      <span className="sidebar-footer-icon">
        <Icon name="branch" size={14} />
      </span>
      <span className="sidebar-footer-label">{title}</span>
      {hasChanges && <span className="repository-changes-dot" role="img" aria-label="Local changes" />}
      <Icon name="disclosure" size={9} />
    </button>
  );
}
