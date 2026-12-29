import type { ReactElement } from "react";

import type { SideChatParent } from "../../generated/bindings";
import { authorLabel, displayTitle } from "./discussionModel";

/** The excerpt header's source line: "From ‹parent title› · ‹author›", or "Parent deleted". */
export function excerptSource(parent: SideChatParent): string {
  if (parent.parent_title === null) return "Parent deleted";
  const from = `From ${displayTitle(parent.parent_title)}`;
  const { parent_author: author } = parent;
  return author === null
    ? from
    : `${from} · ${authorLabel(author.author, author.person, author.second_agent)}`;
}

/**
 * The excerpt a side chat is about, at the top of its thread under the bar (SPEC-033 REQ-254.5): the
 * parent's current title, who wrote the parent message (named as the transcript names them) and the
 * quoted text. Pressing it brings the parent to the parent message and highlights the excerpt there
 * (`onReveal`). Where the parent was deleted it reads "Parent deleted", keeps the quote and is not a
 * link (REQ-254.4). Nothing is drawn while the parent is still being read.
 */
export function SideChatExcerpt({
  parent,
  onReveal,
}: {
  parent: SideChatParent | null;
  /** Absent where the parent is not shown (the side chat stands alone). */
  onReveal?: ((parent: SideChatParent) => void) | undefined;
}): ReactElement | null {
  if (parent === null) return null;
  const deleted = parent.parent_title === null;
  const content = (
    <>
      <span className="side-chat-excerpt-from">{excerptSource(parent)}</span>
      <span className="side-chat-excerpt-quote">{parent.excerpt}</span>
    </>
  );
  return (
    <div className="side-chat-excerpt-area">
      {deleted || onReveal === undefined ? (
        <div className="side-chat-excerpt">{content}</div>
      ) : (
        <button
          type="button"
          className="side-chat-excerpt"
          title="Show in the discussion"
          onClick={() => {
            onReveal(parent);
          }}
        >
          {content}
        </button>
      )}
    </div>
  );
}
