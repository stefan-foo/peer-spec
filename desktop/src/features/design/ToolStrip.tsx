import { type KeyboardEvent, type ReactNode, useRef, useState } from "react";

import { Button, Icon, type MenuAction, MenuPopup, nextIndexForKey } from "../../components";

/** One action of the strip: whether it can act now and, if not, why. */
export interface StripAction {
  disabled: boolean;
  /** Why the action is unavailable, shown as its tooltip while it is disabled. */
  unavailable: string | null;
  onClick: () => void;
}

/**
 * Component in the strip (REQ-235.3): Edit for an instance of a shared component, and Use here for
 * each component of the design system. Absent unless the project has a design system with
 * components (D67).
 */
export interface ComponentActions {
  /** The component the selected element is an instance of, offered as Edit; `null` for another element. */
  edit: string | null;
  /** The components offered as "Use ‹component› here". */
  use: string[];
  /** Why the menu is unavailable (a send is not possible now), or `null`. */
  unavailable: string | null;
}

/** What was chosen in the Component menu. */
export interface ComponentChoice {
  kind: "edit" | "use";
  tag: string;
}

/** The actions of the strip. */
export interface ToolStripActions {
  /** Sends the request. */
  request: StripAction;
  /** Sends the request as Variations: three alternatives of the selection (REQ-230.1). */
  variations: StripAction;
  anotherPlace: StripAction;
  /** Opens the properties panel (REQ-180.2); an element's action, absent for an area. */
  style?: StripAction;
  /** Edits the element's text in place (REQ-180.1); an element's action, absent for an area. */
  text?: StripAction;
  /** The design system's components (REQ-235.3); an element's action. */
  component?: ComponentActions;
  /** A choice of the Component menu. */
  onComponent?: (choice: ComponentChoice) => void;
}

/**
 * The tool strip at the side of the selection dialog (SPEC-024 REQ-179.8, design §24): a vertical
 * toolbar of the actions the selection has. Today those are the request itself (Describe; the core
 * sends an empty request as Polish, D32), Variations (REQ-230), Another place and, for an element,
 * Style, Text and, with a design system, Component; the other actions appear with their increments.
 * Arrow keys move between the actions.
 */
export function ToolStrip({ request, variations, anotherPlace, style, text, component, onComponent }: ToolStripActions) {
  const strip = useRef<HTMLDivElement>(null);
  const componentButton = useRef<HTMLButtonElement>(null);
  const [componentMenu, setComponentMenu] = useState(false);
  const onKeyDown = (event: KeyboardEvent<HTMLDivElement>) => {
    const buttons = [...(strip.current?.querySelectorAll<HTMLButtonElement>("button:not(:disabled)") ?? [])];
    const next = nextIndexForKey(event.key, buttons.indexOf(event.target as HTMLButtonElement), buttons.length, {
      axes: "vertical",
      wrap: true,
    });
    if (next === undefined) return;
    event.preventDefault();
    buttons[next]?.focus();
  };
  const action = (item: StripAction, icon: ReactNode, label: string) => (
    <Button
      variant="borderless"
      size="small"
      disabled={item.disabled}
      title={item.disabled ? (item.unavailable ?? undefined) : undefined}
      onClick={item.onClick}
    >
      {icon}
      {label}
    </Button>
  );
  const choose = (choice: ComponentChoice) => () => {
    onComponent?.(choice);
  };
  const componentActions: MenuAction[] =
    component === undefined
      ? []
      : [
          ...(component.edit === null
            ? []
            : [{ label: `Edit ${component.edit}`, onSelect: choose({ kind: "edit", tag: component.edit }) }]),
          ...component.use.map(
            (tag, index): MenuAction => ({
              label: `Use ${tag} here`,
              separated: index === 0 && component.edit !== null,
              onSelect: choose({ kind: "use", tag }),
            }),
          ),
        ];
  return (
    <div
      ref={strip}
      className="design-tool-strip"
      role="toolbar"
      aria-orientation="vertical"
      aria-label="Design tools"
      onKeyDown={onKeyDown}
    >
      {action(request, <Icon name="agent" size={14} />, "Describe")}
      {action(variations, <Icon name="variations" size={14} />, "Variations")}
      {action(anotherPlace, <Icon name="add" size={14} />, "Another place")}
      {style !== undefined && action(style, <Icon name="tweaks" size={14} />, "Style")}
      {text !== undefined && action(text, <Icon name="rename" size={14} />, "Text")}
      {component !== undefined && (
        <Button
          ref={componentButton}
          variant="borderless"
          size="small"
          aria-haspopup="menu"
          aria-expanded={componentMenu}
          disabled={component.unavailable !== null}
          title={component.unavailable ?? undefined}
          onClick={() => {
            setComponentMenu((open) => !open);
          }}
        >
          <Icon name="copy" size={14} />
          Component
        </Button>
      )}
      {componentMenu && component !== undefined && (
        <MenuPopup
          label="Component"
          actions={componentActions}
          anchor={componentButton}
          align="start"
          onDismiss={() => {
            setComponentMenu(false);
          }}
          onCloseAll={() => {
            setComponentMenu(false);
            componentButton.current?.focus();
          }}
        />
      )}
    </div>
  );
}
