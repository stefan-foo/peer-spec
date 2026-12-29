import type { ReactNode } from "react";

import { Icon } from "../../components";
import type { DiscussionLine } from "./homeModel";

/**
 * One two-line row of a list of discussions (Needs you, Working, a project's discussions): what
 * it needs in a word, its title, where it is and when, and the one control that resolves it.
 * Choosing the row opens the discussion where it lives; `trailing` is that control, and `below`
 * the content it reveals in place (the question form).
 */
export function DiscussionRow({
  line,
  indicator,
  onOpen,
  trailing,
  below,
}: {
  line: DiscussionLine;
  /** Replaces the kind with a state, for a row that has no attention (Working). */
  indicator?: ReactNode;
  onOpen: () => void;
  trailing?: ReactNode;
  below?: ReactNode;
}) {
  return (
    <li className="home-row">
      <div className="home-row-line">
        <span
          className="home-row-kind"
          data-attention={line.attention ?? undefined}
          title={line.kind?.description}
        >
          {indicator ?? line.kind?.label}
        </span>
        <button type="button" className="home-row-main" aria-label={line.spoken} onClick={onOpen}>
          <span className="home-row-title" title={line.title}>
            {line.isFork && (
              <span className="discussion-fork-mark" title="Fork">
                <Icon name="branch" size={11} />
              </span>
            )}
            {line.title}
          </span>
          <span className="home-row-caption" title={line.caption}>
            {line.caption}
          </span>
        </button>
        {trailing}
      </div>
      {below}
    </li>
  );
}
