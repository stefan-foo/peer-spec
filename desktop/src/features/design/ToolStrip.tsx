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

/** A request of the More menu (D37), sent with the field's words when there are any. */
export type MoreRequest = "AddStates" | "FillContent" | "CheckSizes";

/** The requests of the More menu in their order, with their labels. */
const moreRequests: readonly { action: MoreRequest; label: string }[] = [
  { action: "AddStates", label: "Add states" },
  { action: "FillContent", label: "Fill with realistic content" },
  { action: "CheckSizes", label: "Check at other sizes" },
];

/** More in the strip (REQ-179.8, D37). Remove is an element's direct edit ({@link ToolStripActions.remove}). */
export interface MoreActions {
  /** Why the requests cannot be sent now, or `null`. */
  unavailable: string | null;
  /** Sends the request as `action`. */
  onRequest: (action: MoreRequest) => void;
  /** Link to screen: on a canvas, starts a step from the selection as the round handle does (REQ-234). */
  linkToScreen: StripAction;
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
  /** Removes the element from the file (REQ-180.4), in More; an element's action, absent for an area. */
  remove?: StripAction;
  /** The design system's components (REQ-235.3); an element's action. */
  component?: ComponentActions;
  /** A choice of the Component menu. */
  onComponent?: (choice: ComponentChoice) => void;
  more: MoreActions;
}

/**
 * The tool strip at the side of the selection dialog (SPEC-024 REQ-179.8, design §24): a vertical
 * toolbar of the actions the selection has: the request itself (Describe; the core sends an empty
 * request as Polish, D32), Variations (REQ-230), Another place, for an element Style, Text and,
 * with a design system, Component, and More (Add states, Fill with realistic content, Check at
 * other sizes, Link to screen and, for an element, Remove; D37). Arrow keys move between the
 * actions.
 */
export function ToolStrip({
  request,
  variations,
  anotherPlace,
  style,
  text,
  remove,
  component,
  onComponent,
  more,
}: ToolStripActions) {
  const strip = useRef<HTMLDivElement>(null);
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
  const entry = (item: StripAction, label: string): MenuAction => ({
    label,
    separated: true,
    disabled: item.disabled,
    title: item.disabled ? (item.unavailable ?? undefined) : undefined,
    onSelect: item.onClick,
  });
  const moreActions: MenuAction[] = [
    ...moreRequests.map(
      ({ action: sent, label }): MenuAction => ({
        label,
        disabled: more.unavailable !== null,
        title: more.unavailable ?? undefined,
        onSelect: () => {
          more.onRequest(sent);
        },
      }),
    ),
    entry(more.linkToScreen, "Link to screen…"),
    ...(remove === undefined ? [] : [{ ...entry(remove, "Remove"), destructive: true }]),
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
        <StripMenuButton
          icon={<Icon name="copy" size={14} />}
          label="Component"
          unavailable={component.unavailable}
          actions={componentActions}
        />
      )}
      <StripMenuButton icon={<Icon name="more" size={14} />} label="More" unavailable={null} actions={moreActions} />
    </div>
  );
}

/** A strip action that opens a menu of `actions` under it (Component, More). */
function StripMenuButton({
  icon,
  label,
  unavailable,
  actions,
}: {
  icon: ReactNode;
  label: string;
  /** Why the menu cannot open now, shown as the tooltip of the disabled action; `null` when it can. */
  unavailable: string | null;
  actions: MenuAction[];
}) {
  const button = useRef<HTMLButtonElement>(null);
  const [open, setOpen] = useState(false);
  return (
    <>
      <Button
        ref={button}
        variant="borderless"
        size="small"
        aria-haspopup="menu"
        aria-expanded={open}
        disabled={unavailable !== null}
        title={unavailable ?? undefined}
        onClick={() => {
          setOpen((shown) => !shown);
        }}
      >
        {icon}
        {label}
      </Button>
      {open && (
        <MenuPopup
          label={label}
          actions={actions}
          anchor={button}
          align="start"
          onDismiss={() => {
            setOpen(false);
          }}
          onCloseAll={() => {
            setOpen(false);
            button.current?.focus();
          }}
        />
      )}
    </>
  );
}
