import type { ReactElement } from "react";

import type { SideChatParent } from "../../generated/bindings";
import { displayTitle } from "./discussionModel";

/**
 * The excerpt a side chat is about, at the top of its thread under the bar (SPEC-033 REQ-254.5): the
 * parent's current title and the quoted text. Pressing it brings the parent to the parent message and
 * highlights the excerpt there (`onReveal`). Where the parent was deleted it reads "Parent deleted",
 * keeps the quote and is not a link (REQ-254.4). Nothing is drawn while the parent is still being read.
 */
export function SideChatExcerpt({
  parent,
  onReveal,
}: {
  parent: SideChatParent | null;
  /** Absent where the parent is not shown (the side chat stands alone). */
  onReveal?: (() => void) | undefined;
}): ReactElement | null {
  if (parent === null) return null;
  const deleted = parent.parent_title === null;
  const content = (
    <>
      <span className="side-chat-excerpt-from">
        {parent.parent_title === null ? "Parent deleted" : `From ${displayTitle(parent.parent_title)}`}
      </span>
      <span className="side-chat-excerpt-quote">{parent.excerpt}</span>
    </>
  );
  return (
    <div className="side-chat-excerpt-area">
      {deleted || onReveal === undefined ? (
        <div className="side-chat-excerpt">{content}</div>
      ) : (
        <button type="button" className="side-chat-excerpt" title="Show in the discussion" onClick={onReveal}>
          {content}
        </button>
      )}
    </div>
  );
}
