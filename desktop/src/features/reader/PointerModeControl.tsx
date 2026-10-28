import { Icon, Tooltip } from "../../components";
import { useDiscussionScope } from "../discussions/DiscussionsContext";
import { pointerModeChoices } from "./commentTarget";
import { useReaderControls } from "./ReaderControls";

import "./reader.css";

/**
 * The pointer mode control (SPEC-015 REQ-090.1, SPEC-020 D3): the comment icon and two key caps, C
 * (Chat) and A (your agent). The active key and the icon turn blue; no mode names show. A key cap
 * enters its mode or, when it is the active one, leaves it; the icon enters Chat or leaves any mode.
 * The state is the reader's (`ReaderControls`); C, A and Escape in the document reach the same state.
 */
export function PointerModeControl() {
  const { pointerMode, canPoint, canPointChat, setPointerMode } = useReaderControls();
  const { canComment } = useDiscussionScope();
  const available = canPoint && canComment;
  const active = pointerMode !== null;
  const chatAvailable = canPointChat && canComment;
  const iconAvailable = active || chatAvailable;
  const unavailable = !canComment
    ? "Viewers can read this specification but not comment on it"
    : canPoint
      ? "Use Your agent to discuss a component"
      : "Open a Markdown document or diagram in Read to discuss it";
  return (
    <div
      className="pointer-mode-control"
      role="group"
      aria-label="Point at the document to discuss it"
      data-active={active || undefined}
    >
      <Tooltip
        label={iconAvailable ? (active ? "Leave pointer mode" : "Chat") : unavailable}
        shortcut={iconAvailable ? (active ? "Esc" : "C") : undefined}
      >
        {({ ref, describedBy }) => (
          <button
            ref={ref}
            type="button"
            className="pointer-mode-icon"
            aria-label={active ? "Leave pointer mode" : "Chat"}
            aria-describedby={describedBy}
            aria-pressed={active}
            disabled={!iconAvailable}
            onClick={() => {
              setPointerMode(active ? null : "chat");
            }}
          >
            <Icon name="discussion" size={14} />
          </button>
        )}
      </Tooltip>
      {pointerModeChoices.map(({ mode, key, label }) => {
        const modeAvailable = mode === "chat" ? chatAvailable : available;
        return (
          <Tooltip
            key={mode}
            label={modeAvailable ? label : unavailable}
            shortcut={modeAvailable ? key : undefined}
          >
            {({ ref, describedBy }) => (
              <button
                ref={ref}
                type="button"
                className="pointer-mode-key"
                aria-label={label}
                aria-describedby={describedBy}
                aria-pressed={pointerMode === mode}
                disabled={!modeAvailable}
                onClick={() => {
                  setPointerMode(pointerMode === mode ? null : mode);
                }}
              >
                {key}
              </button>
            )}
          </Tooltip>
        );
      })}
    </div>
  );
}
