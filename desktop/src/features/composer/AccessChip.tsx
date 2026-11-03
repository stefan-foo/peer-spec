import { type ReactElement, useCallback, useRef, useState } from "react";

import { Icon, type MenuAction, MenuPopup } from "../../components";
import { accessChoices, accessLabel } from "../settings/accessChoices";
import type { ComposerSession } from "./composerSession";
import { useComposerSnapshot } from "./ComposerSessions";

/**
 * The composer's Access chip (SPEC-035 D2): the access the discussion's next turns run at, as a
 * text chip with a radio menu of the three levels. The choice belongs to the discussion; the core
 * makes it the start of new discussions, except Full access, which only Settings › Agent starts
 * them with. Full access is tinted as a caution. While commands are allowed for the discussion
 * (“Allow for this discussion” on an approval card), the menu ends with a checked “Commands
 * allowed” row; choosing it turns the allowance off. A change applies from the next turn.
 */
export function AccessChip({ session }: { session: ComposerSession }): ReactElement | null {
  const snapshot = useComposerSnapshot(session);
  const [open, setOpen] = useState(false);
  const button = useRef<HTMLButtonElement>(null);
  const close = useCallback(() => {
    setOpen(false);
  }, []);
  // The discussion's own choice, else what the core says its next turn runs at.
  const access = snapshot.access ?? snapshot.knownAccess;
  if (access === null) return null;

  const actions: MenuAction[] = [
    { kind: "header", label: "Access" },
    ...accessChoices.map(
      (choice): MenuAction => ({
        id: `access:${choice.value}`,
        label: choice.label,
        title: choice.title,
        checked: choice.value === access,
        onSelect: () => {
          session.setAccess(choice.value);
        },
      }),
    ),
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
    <span className="composer-access">
      <button
        ref={button}
        type="button"
        className="composer-chip"
        data-caution={access === "full_access" ? true : undefined}
        aria-haspopup="menu"
        aria-expanded={open}
        aria-label={`Access: ${accessLabel(access)}${snapshot.commandsAllowed ? ", commands allowed" : ""}`}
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
        <span className="composer-chip-name">{accessLabel(access)}</span>
        <Icon name="menu" size={12} />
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
