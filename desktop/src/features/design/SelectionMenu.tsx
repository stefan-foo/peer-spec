import { useState } from "react";

import { Icon, type MenuAction, MenuButton } from "../../components";

/** One action of the menu: whether it can act now and, if not, why. */
export interface SelectionAction {
  disabled: boolean;
  /** Why the action is unavailable, shown as its tooltip while it is disabled. */
  unavailable: string | null;
  onClick: () => void;
}

/**
 * Component in the menu (REQ-235.3): Edit for an instance of a shared component, and Use here for
 * each component of the design system. Absent unless the project has a design system with
 * components (D67).
 */
export interface ComponentActions {
  /** The component the selected element is an instance of, offered as Edit; `null` for another element. */
  edit: string | null;
  /** The components offered as "Use ‹component› here". */
  use: string[];
  /** Why the entry is unavailable (a send is not possible now), or `null`. */
  unavailable: string | null;
}

/** What was chosen in the Component entry. */
export interface ComponentChoice {
  kind: "edit" | "use";
  tag: string;
}

/** A request of the menu that is not Variations (D37), sent with the field's words when there are any. */
export type MoreRequest = "AddStates" | "FillContent" | "CheckSizes";

/** These requests in their order, with their labels. */
const moreRequests: readonly { action: MoreRequest; label: string }[] = [
  { action: "AddStates", label: "Add states" },
  { action: "FillContent", label: "Fill with realistic content" },
  { action: "CheckSizes", label: "Check at other sizes" },
];

/** The requests of the menu that are not Variations (REQ-179.8, D37). */
export interface MoreActions {
  /** Why the requests cannot be sent now, or `null`. */
  unavailable: string | null;
  /** Sends the request as `action`. */
  onRequest: (action: MoreRequest) => void;
  /** Link to screen: on a canvas, starts a step from the selection as the round handle does (REQ-234); `null` off a canvas, where the entry is not offered. */
  linkToScreen: SelectionAction | null;
}

/** The element's direct edits (REQ-180.1, REQ-180.2, REQ-180.4); none for an area or a whole screen. */
export interface ElementEdits {
  /** Opens the properties panel. */
  style?: SelectionAction;
  /** Edits the element's text in place. */
  text?: SelectionAction;
  /** Removes the element from the file. */
  remove?: SelectionAction;
}

/** Moving the selection along the element tree (REQ-179.1); none for an area or a whole screen. */
export interface ElementMoves {
  /** Selects the element that holds the selection (`[`). */
  parent: () => void;
  /** Selects the first child with its own source location (`]`). */
  child: () => void;
}

/** The actions of the selection menu. */
export interface SelectionMenuActions {
  /** Sends the request as Variations: three alternatives of the selection (REQ-230.1). */
  variations: SelectionAction;
  anotherPlace: SelectionAction;
  /** The design system's components (REQ-235.3); an element's action. */
  component?: ComponentActions;
  /** A choice of the Component entry. */
  onComponent?: (choice: ComponentChoice) => void;
  more: MoreActions;
  /** Style, Text and Remove; only for an element. */
  edits: ElementEdits;
  /** Select parent and Select child; only for an element. */
  moves?: ElementMoves;
}

/**
 * The "…" menu of the selection dialog (SPEC-024 REQ-179.8, design §24, SPEC-034 T6): everything
 * the selection offers besides the request itself, which the open composer sends. Variations
 * (REQ-230), Another place, with a design system Component, then Add states, Fill with realistic
 * content, Check at other sizes and, on a canvas, Link to screen (D37), then the direct edits Style,
 * Text and Remove and Select parent and Select child, which show their `[` and `]` keys (element
 * only).
 */
export function SelectionMenu({
  variations,
  anotherPlace,
  component,
  onComponent,
  more,
  edits,
  moves,
}: SelectionMenuActions) {
  const [open, setOpen] = useState(false);
  const entry = (item: SelectionAction, label: string, separated = false): MenuAction => ({
    label,
    separated,
    disabled: item.disabled,
    title: item.disabled ? (item.unavailable ?? undefined) : undefined,
    onSelect: item.onClick,
  });
  const choose = (choice: ComponentChoice) => () => {
    onComponent?.(choice);
  };
  const componentEntry: MenuAction[] =
    component === undefined
      ? []
      : [
          {
            label: "Component",
            separated: true,
            disabled: component.unavailable !== null,
            title: component.unavailable ?? undefined,
            submenu: [
              ...(component.edit === null
                ? []
                : [{ label: `Edit ${component.edit}`, onSelect: choose({ kind: "edit", tag: component.edit }) }]),
              ...component.use.map((tag, index) => ({
                label: `Use ${tag} here`,
                separated: index === 0 && component.edit !== null,
                onSelect: choose({ kind: "use", tag }),
              })),
            ],
          },
        ];
  const moreEntries: MenuAction[] = [
    ...moreRequests.map(
      ({ action: sent, label }, index): MenuAction => ({
        label,
        separated: index === 0,
        disabled: more.unavailable !== null,
        title: more.unavailable ?? undefined,
        onSelect: () => {
          more.onRequest(sent);
        },
      }),
    ),
    ...(more.linkToScreen === null ? [] : [entry(more.linkToScreen, "Link to screen…")]),
  ];
  const editEntries: MenuAction[] = [];
  for (const [name, label] of [
    ["style", "Style"],
    ["text", "Text"],
    ["remove", "Remove"],
  ] as const) {
    const action = edits[name];
    if (action !== undefined) editEntries.push(entry(action, label, editEntries.length === 0));
  }
  const moveEntries: MenuAction[] =
    moves === undefined
      ? []
      : [
          { label: "Select parent", separated: true, shortcut: "[", onSelect: moves.parent },
          { label: "Select child", shortcut: "]", onSelect: moves.child },
        ];
  return (
    <MenuButton
      label="More selection actions"
      icon={<Icon name="more" size={10} />}
      size="mini"
      open={open}
      onOpenChange={setOpen}
      actions={[
        entry(variations, "Variations"),
        entry(anotherPlace, "Another place"),
        ...componentEntry,
        ...moreEntries,
        ...editEntries,
        ...moveEntries,
      ]}
    />
  );
}
