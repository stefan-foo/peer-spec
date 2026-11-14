import { type ReactElement, useCallback, useRef, useState } from "react";

import { Icon, type MenuAction, MenuPopup } from "../../components";
import { modeChoice, modeChoices } from "../settings/accessChoices";
import type { ComposerSession } from "./composerSession";
import { useComposerSnapshot } from "./ComposerSessions";

/**
 * Shows the core's saved permission mode for the discussion's next turn.
 * The menu can revoke command and app screenshot grants. The screenshot row stays checked
 * until the core confirms the revocation.
 */
export function AccessChip({ session }: { session: ComposerSession }): ReactElement | null {
  const snapshot = useComposerSnapshot(session);
  const [open, setOpen] = useState(false);
  const button = useRef<HTMLButtonElement>(null);
  const close = useCallback(() => {
    setOpen(false);
  }, []);
  const known = snapshot.knownAccess;
  if (known === null) return null;
  const { mode } = known;
  const level = modeChoice(mode);
  const name = level.label;

  const actions: MenuAction[] = [
    { kind: "header", label: "Mode" },
    ...modeChoices.map((choice): MenuAction => {
      const unavailable = choice.value === "auto_review" ? known.auto_review_unavailable : null;
      return {
        id: `mode:${choice.value}`,
        label: choice.label,
        icon: choice.icon,
        title: unavailable ?? choice.title,
        checked: choice.value === mode,
        disabled: unavailable !== null && choice.value !== mode,
        onSelect: () => {
          session.setMode(choice.value);
        },
      };
    }),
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
  if (known.app_screenshots_allowed) {
    actions.push({
      id: "app-screenshots-allowed",
      label: "App screenshots allowed",
      title: "Pictures of the main Peer Spec window are allowed in this chat. Choose to ask again.",
      separated: true,
      checked: true,
      checkKind: "checkbox",
      disabled: !snapshot.appScreenshotsAllowed,
      onSelect: () => {
        session.turnOffAppScreenshotsAllowed();
      },
    });
  }
  if (known.mode_overridden) {
    actions.push({
      id: "use-default",
      label: "Use default",
      title: "Follow the defaults in Settings again.",
      separated: true,
      onSelect: () => {
        session.followDefaults();
      },
    });
  }

  return (
    <span className="composer-access">
      <button
        ref={button}
        type="button"
        className="composer-chip"
        data-caution={mode === "full_access" ? true : undefined}
        aria-haspopup="menu"
        aria-expanded={open}
        aria-label={`Access: ${name}${snapshot.commandsAllowed ? ", commands allowed" : ""}${known.app_screenshots_allowed ? ", app screenshots allowed" : ""}`}
        title={name}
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
