import { type ReactElement, useCallback, useRef, useState } from "react";

import { Icon, type MenuAction, MenuPopup } from "../../components";
import { modeChoice, modeChoices, specificationChangesChoice, specificationChangesChoices } from "../settings/accessChoices";
import type { ComposerSession } from "./composerSession";
import { useComposerSnapshot } from "./ComposerSessions";

/** Why the specification changes cannot be chosen at Full access. */
const fullAccessAppliesDirectly = "Full access applies changes directly";

/**
 * The composer's Access chip: the icon of the mode the discussion's next turns run in (Full access
 * tinted as a caution), with a menu of two choices that belong to the discussion. Mode: Ask, Auto
 * review (disabled with the core's reason where the provider has no reviewer) and Full access.
 * Specification changes, only in a specification's discussion: Review first or Apply directly
 * (disabled at Full access, which applies directly). While commands are allowed for the discussion
 * (“Allow for this discussion” on an approval card), a checked “Commands allowed” row follows;
 * choosing it turns the allowance off. “Use default” appears while the discussion has its own
 * choice and makes it follow the Settings defaults again. A change applies from the next turn.
 *
 * What the chip shows is the core's last answer with the discussion's own choices over it, so a
 * choice shows at once while it is saved and read again.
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
  const mode = snapshot.mode ?? known.default_mode;
  const changes =
    known.default_specification_changes === null
      ? null
      : mode === "full_access"
        ? "apply_directly"
        : (snapshot.specificationChanges ?? known.default_specification_changes);
  const overridden = snapshot.mode !== null || (changes !== null && snapshot.specificationChanges !== null);
  const level = modeChoice(mode);
  const name = changes === null ? level.label : `${level.label} · ${specificationChangesChoice(changes).label}`;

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
  if (changes !== null) {
    actions.push(
      { kind: "header", label: "Specification changes", separated: true },
      ...specificationChangesChoices.map(
        (choice): MenuAction => ({
          id: `specification-changes:${choice.value}`,
          label: choice.label,
          icon: choice.icon,
          title: mode === "full_access" ? fullAccessAppliesDirectly : choice.title,
          checked: choice.value === changes,
          disabled: mode === "full_access",
          onSelect: () => {
            session.setSpecificationChanges(choice.value);
          },
        }),
      ),
    );
  }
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
  if (overridden) {
    actions.push({
      id: "use-default",
      label: "Use default",
      title: "Follow the defaults in Settings again.",
      separated: true,
      onSelect: () => {
        session.useDefaultAccess();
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
        aria-label={`Access: ${name}${snapshot.commandsAllowed ? ", commands allowed" : ""}`}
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
