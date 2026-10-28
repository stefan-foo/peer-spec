import { type RefObject, useRef } from "react";
import type { ProjectRow } from "../../generated/bindings";
import { Icon } from "../../components";
import { type RepositoryEntry, footerTitle } from "./repositoryModel";

interface RepositoryFooterProps {
  project: ProjectRow;
  entry: RepositoryEntry;
  open: boolean;
  onOpen: (anchor: RefObject<HTMLButtonElement | null>) => void;
}

/**
 * The sidebar's Git control for the current project (prototype `.nav-foot .br`): the branch icon,
 * the checkout and an orange dot for local changes, with the theme menu right after it. It opens
 * the Git popover. Absent outside Git; unavailable Git is explained when opened.
 */
export function RepositoryFooter({ project, entry, open, onOpen }: RepositoryFooterProps) {
  const button = useRef<HTMLButtonElement>(null);
  const title = footerTitle(entry);
  if (title === null) {
    return null;
  }
  const { snapshot } = entry;
  const tooltip = `Git branches and worktrees · ${project.label}\n${snapshot?.root ?? project.path}`;
  return (
    <button
      ref={button}
      type="button"
      className="sidebar-footer-button"
      title={tooltip}
      aria-label={`Git branches and worktrees for ${project.label}, ${title}`}
      aria-haspopup="dialog"
      aria-expanded={open}
      onClick={() => {
        onOpen(button);
      }}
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
