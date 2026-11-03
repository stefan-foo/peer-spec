import { type ReactElement, useCallback, useLayoutEffect, useRef, useState } from "react";

import { Icon, type MenuAction, MenuPopup } from "../../components";
import { accessChoice, accessChoices } from "../settings/accessChoices";
import type { ComposerSession } from "./composerSession";
import { useComposerSnapshot } from "./ComposerSessions";

/** The composer box width below which the chip shows its icon alone. */
const compactComposerWidth = 300;

/**
 * Whether the composer box that holds the element given to `anchor` is narrower than
 * {@link compactComposerWidth}. `anchor` is a callback ref, so the measure follows the chip when it
 * appears after the composer (its access is known later than the composer is).
 */
function useCompactComposer(): { compact: boolean; anchor: (element: HTMLElement | null) => void } {
  const [box, setBox] = useState<Element | null>(null);
  const [compact, setCompact] = useState(false);
  const anchor = useCallback((element: HTMLElement | null) => {
    setBox(element?.closest(".composer-box") ?? null);
  }, []);
  useLayoutEffect(() => {
    if (box === null) return;
    const measure = (): void => {
      setCompact(box.getBoundingClientRect().width < compactComposerWidth);
    };
    measure();
    const observer = new ResizeObserver(measure);
    observer.observe(box);
    return () => {
      observer.disconnect();
    };
  }, [box]);
  return { compact, anchor };
}

/**
 * The composer's Access chip (SPEC-035 D2): the access the discussion's next turns run at, as a
 * text chip with a radio menu of the three levels. The choice belongs to the discussion; the core
 * makes it the start of new discussions, except Full access, which only Settings › Agent starts
 * them with. Full access is tinted as a caution. While commands are allowed for the discussion
 * (“Allow for this discussion” on an approval card), the menu ends with a checked “Commands
 * allowed” row; choosing it turns the allowance off. A change applies from the next turn. Each level
 * has its own icon; the chip shows it with a short name ("Review", "Auto", "Full access") and, when
 * the composer box is narrower than {@link compactComposerWidth}, the icon alone. The accessible name
 * and the menus keep the full names.
 */
export function AccessChip({ session }: { session: ComposerSession }): ReactElement | null {
  const snapshot = useComposerSnapshot(session);
  const [open, setOpen] = useState(false);
  const button = useRef<HTMLButtonElement>(null);
  const { compact, anchor } = useCompactComposer();
  const close = useCallback(() => {
    setOpen(false);
  }, []);
  // The discussion's own choice, else what the core says its next turn runs at.
  const access = snapshot.access ?? snapshot.knownAccess;
  if (access === null) return null;
  const level = accessChoice(access);

  const actions: MenuAction[] = [
    { kind: "header", label: "Access" },
    ...accessChoices.map((choice): MenuAction => ({
      id: `access:${choice.value}`,
      label: choice.label,
      icon: choice.icon,
      title: choice.title,
      checked: choice.value === access,
      onSelect: () => {
        session.setAccess(choice.value);
      },
    })),
  ];
  if (snapshot.commandsAllowed) {
    actions.push({
      id: "commands-allowed",
      label: "Commands allowed",
      title: "Commands run without asking in this discussion. Choose to ask again.",
      separated: true,
      checked: true,
      checkKind: "checkbox",
      onSelect: () => {
        session.turnOffCommandsAllowed();
      },
    });
  }

  return (
    <span className="composer-access" ref={anchor}>
      <button
        ref={button}
        type="button"
        className="composer-chip"
        data-caution={access === "full_access" ? true : undefined}
        aria-haspopup="menu"
        aria-expanded={open}
        aria-label={`Access: ${level.label}${snapshot.commandsAllowed ? ", commands allowed" : ""}`}
        title="What the agent may do without asking"
        disabled={snapshot.posting}
        onClick={() => {
          setOpen((shown) => !shown);
        }}
        onKeyDown={(event) => {
          if (event.key === "ArrowDown") {
            event.preventDefault();
            setOpen(true);
          }
        }}
      >
        <Icon name={level.icon} size={14} />
        {!compact && <span className="composer-chip-name">{level.short}</span>}
        {!compact && <Icon name="menu" size={12} />}
      </button>
      {open && (
        <MenuPopup
          label="Access"
          actions={actions}
          anchor={button}
          align="end"
          onDismiss={close}
          onCloseAll={() => {
            close();
            button.current?.focus();
          }}
        />
      )}
    </span>
  );
}
