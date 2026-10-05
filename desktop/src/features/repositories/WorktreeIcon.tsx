import { Icon } from "../../components";

/**
 * The location marker of a checkout: the branch glyph for the main worktree, and the native
 * app's two diverging arrows for a linked worktree (`RepositoryLocationIcon`). Decorative: the
 * element around it carries the accessible name.
 */
export function WorktreeIcon({ linked, size = 12 }: { linked: boolean; size?: number }) {
  if (!linked) {
    return <Icon name="branch" size={size} />;
  }
  return (
    <svg
      className="ps-icon"
      width={size}
      height={size}
      viewBox="0 0 12 12"
      fill="none"
      stroke="currentColor"
      strokeWidth="1.2"
      strokeLinecap="round"
      strokeLinejoin="round"
      aria-hidden="true"
      focusable="false"
    >
      <path d="M1.44 6 10.32 0.96M5.76 0.96h4.56V5.04M1.44 6 10.32 11.04M5.76 11.04h4.56V6.96" />
    </svg>
  );
}
