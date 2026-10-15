import {
  type CSSProperties,
  type ReactElement,
  useCallback,
  useEffect,
  useId,
  useRef,
  useState,
} from "react";
import { createPortal } from "react-dom";

import { useAnchoredOverlay, useDismissOnOutsidePress } from "../../components/anchoredOverlay";
import { type AvatarEntry, avatarDetails, avatarName, avatarTooltip, initials } from "./collaborationModel";

/** The person's colour as the `--person` property the avatar styles read (REQ-113.2). */
export function personStyle(color: number): CSSProperties {
  return { "--person": `var(--person-${String(color)})` } as CSSProperties;
}

/**
 * One person as initials in a circle in their colour. A dot marks a person who is connected now; the tooltip says
 * who it is and which file they have open ("‹Name› · viewing ‹file›"). A decorative avatar sits inside a
 * control that names the people itself, so it has no name or tooltip of its own.
 */
export function Avatar({
  entry,
  decorative = false,
}: {
  entry: AvatarEntry;
  decorative?: boolean;
}): ReactElement {
  const tooltip = avatarTooltip(entry);
  const naming = decorative
    ? ({ "aria-hidden": true } as const)
    : ({ role: "img", "aria-label": tooltip, title: tooltip } as const);
  return (
    <span
      className="avatar"
      {...naming}
      data-connected={entry.connected ?? undefined}
      data-self={entry.isSelf || undefined}
      style={personStyle(entry.color)}
    >
      <span className="avatar-initials" aria-hidden="true">
        {initials(entry.name)}
      </span>
    </span>
  );
}

/**
 * An avatar of the title bar's row as a button: it opens a popover with the person's full name,
 * the file they view and their checkout. Escape, a press outside or the avatar again closes it.
 */
function AvatarButton({ entry }: { entry: AvatarEntry }): ReactElement {
  const [open, setOpen] = useState(false);
  const button = useRef<HTMLButtonElement>(null);
  const popover = useRef<HTMLDivElement>(null);
  const nameId = useId();
  const close = useCallback(() => {
    setOpen(false);
  }, []);
  useDismissOnOutsidePress(open, popover, button, close);
  useAnchoredOverlay(open, popover, button, "end", 6);
  // Focus only follows an explicit open action.
  useEffect(() => {
    if (open) popover.current?.focus();
  }, [open]);
  const name = avatarName(entry);
  return (
    <span
      className="avatar-anchor"
      onKeyDown={(event) => {
        if (event.key === "Escape" && open && !event.defaultPrevented) {
          event.preventDefault();
          event.stopPropagation();
          close();
          button.current?.focus();
        }
      }}
    >
      <button
        ref={button}
        type="button"
        className="avatar"
        aria-haspopup="dialog"
        aria-expanded={open}
        aria-label={avatarTooltip(entry)}
        title={open ? undefined : avatarTooltip(entry)}
        data-connected={entry.connected ?? undefined}
        data-self={entry.isSelf || undefined}
        style={personStyle(entry.color)}
        onClick={() => {
          setOpen((shown) => !shown);
        }}
      >
        <span className="avatar-initials" aria-hidden="true">
          {initials(entry.name)}
        </span>
      </button>
      {open &&
        createPortal(
          <div
            ref={popover}
            className="avatar-popover"
            role="dialog"
            aria-labelledby={nameId}
            data-tauri-drag-region="false"
            tabIndex={-1}
          >
            <span id={nameId} className="avatar-popover-name">
              {name}
            </span>
            {avatarDetails(entry).map((detail) => (
              <span key={detail} className="avatar-popover-detail">
                {detail}
              </span>
            ))}
          </div>,
          document.body,
        )}
    </span>
  );
}

/**
 * The people of a shared specification, as overlapping avatars that each name their person. A
 * decorative row sits inside a control that names the people itself, so its avatars are plain.
 */
export function AvatarRow({
  entries,
  decorative = false,
}: {
  entries: ReadonlyArray<AvatarEntry>;
  decorative?: boolean;
}): ReactElement {
  if (decorative)
    return (
      <span className="avatar-row">
        {entries.map((entry) => (
          <Avatar key={entry.key} entry={entry} decorative />
        ))}
      </span>
    );
  return (
    <span className="avatar-row" role="group" aria-label="People in this specification">
      {entries.map((entry) => (
        <AvatarButton key={entry.key} entry={entry} />
      ))}
    </span>
  );
}
