import { Icon } from "../../components";
import { useDiscussions } from "../discussions/DiscussionsContext";
import type { PointerMode } from "./commentTarget";
import { useReaderControls } from "./ReaderControls";

import "./reader.css";

const modeKeys: ReadonlyArray<{ mode: PointerMode; key: string; label: string }> = [
  { mode: "comment", key: "C", label: "Comment" },
  { mode: "ask", key: "A", label: "Ask" },
  { mode: "edit", key: "E", label: "Edit" },
];

/**
 * The pointer mode control (SPEC-015 REQ-090.1, proposal §6.7): the comment icon and three key caps,
 * C, A and E. The active key and the icon turn blue; no mode names show. A key cap enters its mode or,
 * when it is the active one, leaves it; the icon enters Comment or leaves any mode. The state is the
 * reader's (`ReaderControls`); C, A, E and Escape in the document reach the same state.
 */
export function PointerModeControl() {
  const { pointerMode, canPoint, setPointerMode } = useReaderControls();
  const { canComment } = useDiscussions();
  const available = canPoint && canComment;
  const active = pointerMode !== null;
  const unavailable = canComment
    ? "Open a Markdown document in Read to comment on it"
    : "Viewers can read this specification but not comment on it";
  return (
    <div
      className="pointer-mode-control"
      role="group"
      aria-label="Point at the text to comment, ask or edit"
      data-active={active || undefined}
    >
      <button
        type="button"
        className="pointer-mode-icon"
        aria-label={active ? "Leave pointer mode" : "Comment"}
        aria-pressed={active}
        title={available ? (active ? "Leave pointer mode (Esc)" : "Comment (C)") : unavailable}
        disabled={!available}
        onClick={() => {
          setPointerMode(active ? null : "comment");
        }}
      >
        <Icon name="discussion" size={14} />
      </button>
      {modeKeys.map(({ mode, key, label }) => (
        <button
          key={mode}
          type="button"
          className="pointer-mode-key"
          aria-label={label}
          aria-pressed={pointerMode === mode}
          title={available ? `${label} (${key})` : unavailable}
          disabled={!available}
          onClick={() => {
            setPointerMode(pointerMode === mode ? null : mode);
          }}
        >
          {key}
        </button>
      ))}
    </div>
  );
}
