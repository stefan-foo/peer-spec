import { Icon, Tooltip } from "../../components";
import { useDiscussionScope } from "../discussions/DiscussionsContext";
import { pointerModeChoices } from "./commentTarget";
import { useReaderControls } from "./ReaderControls";

import "./reader.css";

/**
 * The pointer mode control (SPEC-015 REQ-090.1, proposal §6.7): the comment icon and three key caps,
 * C, A and E. The active key and the icon turn blue; no mode names show. A key cap enters its mode or,
 * when it is the active one, leaves it; the icon enters Comment or leaves any mode. The state is the
 * reader's (`ReaderControls`); C, A, E and Escape in the document reach the same state.
 */
export function PointerModeControl() {
  const { pointerMode, canPoint, setPointerMode } = useReaderControls();
  const { canComment } = useDiscussionScope();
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
      <Tooltip
        label={available ? (active ? "Leave pointer mode" : "Comment") : unavailable}
        shortcut={available ? (active ? "Esc" : "C") : undefined}
      >
        {({ ref, describedBy }) => (
          <button
            ref={ref}
            type="button"
            className="pointer-mode-icon"
            aria-label={active ? "Leave pointer mode" : "Comment"}
            aria-describedby={describedBy}
            aria-pressed={active}
            disabled={!available}
            onClick={() => {
              setPointerMode(active ? null : "comment");
            }}
          >
            <Icon name="discussion" size={14} />
          </button>
        )}
      </Tooltip>
      {pointerModeChoices.map(({ mode, key, label }) => (
        <Tooltip key={mode} label={available ? label : unavailable} shortcut={available ? key : undefined}>
          {({ ref, describedBy }) => (
            <button
              ref={ref}
              type="button"
              className="pointer-mode-key"
              aria-label={label}
              aria-describedby={describedBy}
              aria-pressed={pointerMode === mode}
              disabled={!available}
              onClick={() => {
                setPointerMode(pointerMode === mode ? null : mode);
              }}
            >
              {key}
            </button>
          )}
        </Tooltip>
      ))}
    </div>
  );
}
