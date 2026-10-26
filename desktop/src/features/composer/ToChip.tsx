import { type CSSProperties, type ReactElement, useCallback, useRef, useState } from "react";

import { Icon, type MenuAction, MenuPopup } from "../../components";
import { type ComposerRecipient, type RecipientChoice, sameRecipient } from "./recipient";

/**
 * The composer's To chip (SPEC-020 D1, REQ-128.1): who the next message goes to, as a compact text
 * chip with a menu, the only control that decides whether an agent runs. The menu lists Chat (or
 * Note), your agent and every other person's agent, an unavailable one disabled with its reason,
 * then "Answer only", the menu form of `/ask`. The chip is tinted by whose agent it is (`tint`, a
 * person colour index) in shared discussions; solo discussions and Chat are neutral.
 * Agents are named in text only. Answer only is not written on the chip: the composer's Send turns
 * into a question mark, and the chip's accessible name and the menu's check keep the state.
 */
export function ToChip({
  to,
  name,
  choices,
  tint,
  answerOnly,
  disabled,
  onChoose,
  onAnswerOnly,
}: {
  to: ComposerRecipient;
  /** The chip's text for `to`. */
  name: string;
  choices: ReadonlyArray<RecipientChoice>;
  /** The agent owner's person colour (0–7) in a shared discussion; `null` otherwise. */
  tint: number | null;
  answerOnly: boolean;
  /** Nothing can change now (a message is being sent). */
  disabled: boolean;
  onChoose: (to: ComposerRecipient) => void;
  onAnswerOnly: (answerOnly: boolean) => void;
}): ReactElement {
  const [open, setOpen] = useState(false);
  const button = useRef<HTMLButtonElement>(null);
  const close = useCallback(() => {
    setOpen(false);
  }, []);
  const fixed = choices.length < 2;
  const agents = choices.filter((choice) => choice.owner !== undefined);
  const entry = (choice: RecipientChoice, separated = false): MenuAction => ({
    id: choice.to.kind === "person_agent" ? `to:${choice.to.person_id}` : `to:${choice.to.kind}`,
    label: choice.label,
    checked: sameRecipient(choice.to, to),
    disabled: choice.unavailable !== null,
    separated,
    ...(choice.unavailable === null ? {} : { description: choice.unavailable }),
    onSelect: () => {
      onChoose(choice.to);
    },
  });
  const actions: MenuAction[] = [
    { kind: "header", label: "Send to" },
    ...choices.filter((choice) => choice.owner === undefined).map((choice) => entry(choice)),
    ...agents.map((choice, index) => entry(choice, index === 0)),
    ...(to.kind === "chat"
      ? []
      : [
          {
            id: "answer-only",
            label: "Answer only",
            detail: "/ask",
            checked: answerOnly,
            checkKind: "checkbox" as const,
            separated: true,
            onSelect: () => {
              onAnswerOnly(!answerOnly);
            },
          },
        ]),
  ];
  const style =
    tint === null ? undefined : ({ "--to-tint": `var(--person-${String(tint)})` } as CSSProperties);
  return (
    <span className="composer-to">
      <button
        ref={button}
        type="button"
        className="composer-chip composer-to-chip"
        data-tinted={tint === null ? undefined : true}
        style={style}
        aria-haspopup="menu"
        aria-expanded={open}
        aria-label={`To: ${name}${answerOnly ? ", answer only" : ""}`}
        title={fixed ? "A project discussion goes to your agent" : "Who the next message goes to"}
        disabled={disabled}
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
        <span className="composer-chip-name">{name}</span>
        {/* Where the row is tight the name gives way to this short form (see composer.css). */}
        <span className="composer-to-initial" aria-hidden="true">
          {shortRecipientName(name)}
        </span>
        <Icon name="menu" size={12} />
      </button>
      {open && (
        <MenuPopup
          label="Send to"
          actions={actions}
          anchor={button}
          align="start"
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

/** The chip's name where the row is tight: "Your agent" is "Agent", any other name is kept (and truncated by the chip). */
export function shortRecipientName(name: string): string {
  const short = name.trim().replace(/^your\s+/i, "");
  return short.charAt(0).toUpperCase() + short.slice(1);
}
