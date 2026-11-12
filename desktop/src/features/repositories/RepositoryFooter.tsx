import type { RefObject } from "react";
import type { ProjectRow } from "../../generated/bindings";
import { Icon } from "../../components";
import { type RepositoryEntry, footerTitle } from "./repositoryModel";

interface RepositoryFooterProps {
  project: ProjectRow;
  entry: RepositoryEntry;
  open: boolean;
  disabled: boolean;
  /** The button itself, which can take focus again after closing Git. */
  buttonRef: RefObject<HTMLButtonElement | null>;
  onOpen: () => void;
}

/**
 * The sidebar's Git control for the current project (prototype `.nav-foot .br`): the branch icon,
 * the checkout and an orange dot for local changes, with the theme menu right after it. It opens
 * the Git panel. Absent outside Git; unavailable Git is explained when opened.
 */
export function RepositoryFooter({ project, entry, open, disabled, buttonRef, onOpen }: RepositoryFooterProps) {
  const title = footerTitle(entry);
  if (title === null) {
    return null;
  }
  const { snapshot } = entry;
  const tooltip = `Git branches and worktrees · ${project.label}\n${snapshot?.root ?? project.path}`;
  return (
    <button
      ref={buttonRef}
      type="button"
      className="sidebar-footer-button"
      title={tooltip}
      aria-label={`Git branches and worktrees for ${project.label}, ${title}`}
      aria-controls="shell-git"
      aria-expanded={open}
      disabled={disabled}
      onClick={onOpen}
    >
      <span className="sidebar-footer-icon">
        <Icon name="branch" size={14} />
      </span>
      <span className="sidebar-footer-label">{title}</span>
      {snapshot?.has_changes === true && (
        <span className="repository-changes-dot" role="img" aria-label="Local changes" />
      )}
    </button>
  );
}
