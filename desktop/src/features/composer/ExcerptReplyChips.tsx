import { type ReactElement, useRef, useState } from "react";

import { Icon, IconButton } from "../../components";
import type { ExcerptReply } from "../../generated/bindings";
import { ExcerptReplyBox } from "./ExcerptReplyBox";

import "./excerptReplies.css";

/**
 * The excerpt replies of a message box as chips in its attachments row (SPEC-033 REQ-251): each shows
 * its excerpt (two lines) over the note, in the order they were added. Pressing a chip edits its note
 * in the same box the reply was written in; its cross takes it off. They are saved with the draft, so
 * the session behind the box does the changing; `disabled` holds them while the message is sent.
 * Renders nothing without chips.
 */
export function ExcerptReplyChips({
  replies,
  disabled,
  onSaveNote,
  onRemove,
}: {
  replies: readonly ExcerptReply[];
  disabled: boolean;
  onSaveNote: (index: number, note: string) => void;
  onRemove: (index: number) => void;
}): ReactElement | null {
  const [editing, setEditing] = useState<number | null>(null);
  const chip = useRef<HTMLLIElement>(null);
  if (replies.length === 0) return null;
  // A chip removed or replaced under the box (a withdrawn message put its chips back) ends the edit.
  const editedReply = editing === null ? undefined : replies[editing];
  return (
    <ul className="excerpt-reply-chips" aria-label="Replies to excerpts">
      {replies.map((reply, index) => (
        <li
          key={`${String(index)}:${reply.source_message_id}:${reply.excerpt}`}
          ref={editing === index ? chip : undefined}
          className="excerpt-reply-chip"
          data-editing={editing === index || undefined}
        >
          <button
            type="button"
            className="excerpt-reply-chip-body"
            disabled={disabled}
            aria-label={`Edit note on “${reply.excerpt}”`}
            onClick={() => {
              setEditing(index);
            }}
          >
            <span className="excerpt-reply-chip-quote">{reply.excerpt}</span>
            <span className="excerpt-reply-chip-note" data-empty={reply.note === "" || undefined}>
              {reply.note === "" ? "No note" : reply.note}
            </span>
          </button>
          <span className="excerpt-reply-chip-remove">
            <IconButton
              size="small"
              label="Remove excerpt"
              disabled={disabled}
              icon={<Icon name="close" size={12} />}
              onClick={() => {
                setEditing(null);
                onRemove(index);
              }}
            />
          </span>
        </li>
      ))}
      {editing !== null && editedReply !== undefined && (
        <ExcerptReplyBox
          excerpt={editedReply.excerpt}
          initialNote={editedReply.note}
          confirmLabel="Save"
          anchor={chip}
          onConfirm={(note) => {
            setEditing(null);
            if (note !== editedReply.note) onSaveNote(editing, note);
          }}
          onCancel={() => {
            setEditing(null);
          }}
        />
      )}
    </ul>
  );
}
