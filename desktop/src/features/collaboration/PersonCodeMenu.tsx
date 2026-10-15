import { type MouseEvent, type ReactElement, useState } from "react";

import { Icon, type MenuAction, MenuButton } from "../../components";
import type { CodeContextStatus, PersonContext } from "../../generated/bindings";
import {
  type CheckoutFix,
  commitUnknown,
  fixAction,
  type MatchRoute,
  matchLabel,
  matchPlan,
  optionActions,
} from "./matchVersionModel";

/** An entry chosen in a person's code menu. */
export type PersonCodeChoice =
  | { kind: "match"; person: PersonContext; route: MatchRoute }
  | { kind: "fix"; fix: CheckoutFix }
  | { kind: "copy"; text: string };

/** Whether a person's row offers the code menu: someone else whose branch or commit is known. */
export function hasPersonCode(person: PersonContext): boolean {
  return !person.is_self && (person.branch !== null || person.head !== null);
}

const notOnBranch = "They aren't on a branch";

/**
 * The entries of `person`'s code menu with everyone's code context as the core holds it: the ways
 * onto their version ({@link matchPlan}), or what makes a checkout available when this device has
 * none, then Copy branch name and Copy commit hash. Every unavailable entry stays in place,
 * disabled, with its reason as the tooltip.
 */
export function personCodeActions(
  person: PersonContext,
  context: CodeContextStatus,
  onChoose: (choice: PersonCodeChoice) => void,
): MenuAction[] {
  const plan = matchPlan(person, context.you, context.local);
  const ways: MenuAction[] =
    plan.options.length > 0
      ? optionActions(plan, (route) => {
          onChoose({ kind: "match", person, route });
        })
      : plan.fixes.length > 0
        ? plan.fixes.map((fix) => {
            const action = fixAction(fix, (chosen) => {
              onChoose({ kind: "fix", fix: chosen });
            });
            return { ...action, id: `fix:${fix.kind}:${fix.label}`, title: plan.reason ?? undefined };
          })
        : [
            {
              id: "unavailable",
              label: matchLabel(person),
              disabled: true,
              title: plan.reason ?? undefined,
              onSelect: () => undefined,
            },
          ];
  const { branch, head } = person;
  return [
    ...ways,
    {
      id: "copyBranch",
      label: "Copy branch name",
      disabled: branch === null,
      title: branch === null ? notOnBranch : undefined,
      separated: true,
      onSelect: () => {
        if (branch !== null) onChoose({ kind: "copy", text: branch });
      },
    },
    {
      id: "copyCommit",
      label: "Copy commit hash",
      disabled: head === null,
      title: head === null ? commitUnknown : undefined,
      onSelect: () => {
        if (head !== null) onChoose({ kind: "copy", text: head });
      },
    },
  ];
}

/**
 * The "…" menu of another person's row in a shared specification ({@link personCodeActions}). Its
 * entries come from the code context the core already holds, so opening it starts no Git process
 * and nothing in it touches the network: only a chosen way may, through the match flow. It keeps
 * its own open state unless `open` and `onOpenChange` control it, as a people list does so a row
 * can open it on a right-click too.
 */
export function PersonCodeMenu({
  person,
  context,
  name,
  open: controlledOpen,
  onOpenChange,
  onChoose,
}: {
  person: PersonContext;
  context: CodeContextStatus;
  /** The person as the row names them, for the button's accessible name. */
  name: string;
  open?: boolean;
  onOpenChange?: (open: boolean) => void;
  onChoose: (choice: PersonCodeChoice) => void;
}): ReactElement {
  const [ownOpen, setOwnOpen] = useState(false);
  return (
    <MenuButton
      label={`Actions for ${name}`}
      icon={<Icon name="more" />}
      actions={personCodeActions(person, context, onChoose)}
      open={controlledOpen ?? ownOpen}
      onOpenChange={onOpenChange ?? setOwnOpen}
    />
  );
}

/** One person's code menu in a people list: whether it is open and how the row opens it. */
export interface PersonCodeMenuState {
  open: boolean;
  onOpenChange: (open: boolean) => void;
  /** Opens the menu on a right-click on the row, when the row's person has a code menu. */
  onContextMenu: (event: MouseEvent<HTMLElement>) => void;
}

/**
 * The open code menu of a people list, at most one at a time: given a row's key and its person's
 * code context (`null` while not known), the state its {@link PersonCodeActions} and its row's
 * right-click use.
 */
export function usePersonCodeMenu(): (key: string, person: PersonContext | null) => PersonCodeMenuState {
  // The row whose code menu is open, from its button or a right-click on the row.
  const [menuFor, setMenuFor] = useState<string | null>(null);
  return (key, person) => ({
    open: menuFor === key,
    onOpenChange: (open) => {
      setMenuFor(open ? key : null);
    },
    onContextMenu: (event) => {
      if (person === null || !hasPersonCode(person)) return;
      event.preventDefault();
      setMenuFor(key);
    },
  });
}

/**
 * The code-menu slot at the end of a person's row in a people list. The slot is always there, so
 * every row keeps its columns; it holds the menu only for another person whose branch or commit is
 * known (`person`, `null` while the core has not reported it). The button shows on the row's hover
 * and keyboard focus and while its menu is open (collaboration.css); the row opens the same menu
 * on a right-click ({@link usePersonCodeMenu}).
 */
export function PersonCodeActions({
  person,
  context,
  ...menu
}: {
  person: PersonContext | null;
  context: CodeContextStatus | null;
  name: string;
  open: boolean;
  onOpenChange: (open: boolean) => void;
  onChoose: (choice: PersonCodeChoice) => void;
}): ReactElement {
  return (
    <span className="share-person-actions" data-open={menu.open || undefined}>
      {person !== null && context !== null && hasPersonCode(person) && (
        <PersonCodeMenu person={person} context={context} {...menu} />
      )}
    </span>
  );
}
