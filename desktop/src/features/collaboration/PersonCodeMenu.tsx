import { type ReactElement, useEffect, useState } from "react";

import { Icon, type MenuAction, MenuButton } from "../../components";
import type { PersonContext } from "../../generated/bindings";
import { sharedCheckout } from "../../ipc/collaboration";
import { describeFailure } from "../../ipc/host";
import {
  type CheckoutRead,
  type PersonCodeAction,
  type ReadyCheckout,
  checkoutOf,
  hasPersonCode,
  personCodeItems,
} from "./personCodeModel";

/** An entry chosen in a person's code menu, with this device's checkout as the menu read it. */
export interface PersonCodeChoice {
  action: PersonCodeAction;
  person: PersonContext;
  /** `null` for the Copy entries, which need no checkout. */
  checkout: ReadyCheckout | null;
}

/**
 * The "…" menu of another person's row in a shared specification: open their branch in a new
 * worktree, switch to it, copy the branch name or the full commit hash (`personCodeItems`). It
 * asks the core about this device's checkout (`shared_checkout`, Git metadata only) each time it
 * opens, never while it is closed, unless the caller already knows there is none (`known`: a guest
 * without a linked checkout), and nothing in it touches the network: only a chosen entry may,
 * through the caller. Open is controlled, so the row can open it on a right-click too.
 */
export function PersonCodeMenu({
  specificationId,
  person,
  name,
  open,
  known,
  onOpenChange,
  onChoose,
}: {
  specificationId: string;
  person: PersonContext;
  /** The person as the row names them, for the button's accessible name. */
  name: string;
  open: boolean;
  /** This device's checkout when the caller knows it without reading, so the entries never change while shown. */
  known?: CheckoutRead | undefined;
  onOpenChange: (open: boolean) => void;
  onChoose: (choice: PersonCodeChoice) => void;
}): ReactElement {
  // The read of the current opening; a closed menu forgets it, so a reopened one reads again.
  const [read, setRead] = useState<CheckoutRead | null>(null);
  const { branch } = person;
  const reads = known === undefined;
  useEffect(() => {
    if (!open || !reads) return;
    let current = true;
    sharedCheckout(specificationId, branch).then(
      (checkout) => {
        if (current) setRead({ kind: "read", checkout });
      },
      (error: unknown) => {
        if (current) setRead({ kind: "failed", message: describeFailure(error) });
      },
    );
    return () => {
      current = false;
      setRead(null);
    };
  }, [open, reads, specificationId, branch]);
  const shown: CheckoutRead = known ?? read ?? { kind: "reading" };
  const actions: MenuAction[] = personCodeItems(person, shown).map((item) => ({
    id: item.action,
    label: item.label,
    disabled: item.disabled,
    title: item.title ?? undefined,
    separated: item.separated,
    onSelect: () => {
      onChoose({ action: item.action, person, checkout: checkoutOf(shown) });
    },
  }));
  return (
    <MenuButton
      label={`Actions for ${name}`}
      icon={<Icon name="more" />}
      actions={actions}
      open={open}
      onOpenChange={onOpenChange}
    />
  );
}

/**
 * The code-menu slot at the end of a person's row in a people list. The slot is always there, so
 * every row keeps its columns; it holds the menu only for another person whose branch or commit is
 * known (`person`, `null` while the core has not reported it). The button shows on the row's hover
 * and keyboard focus and while its menu is open (collaboration.css); the row opens the same menu
 * on a right-click.
 */
export function PersonCodeActions({
  person,
  ...menu
}: {
  specificationId: string;
  person: PersonContext | null;
  name: string;
  open: boolean;
  known?: CheckoutRead | undefined;
  onOpenChange: (open: boolean) => void;
  onChoose: (choice: PersonCodeChoice) => void;
}): ReactElement {
  return (
    <span className="share-person-actions" data-open={menu.open || undefined}>
      {person !== null && hasPersonCode(person) && <PersonCodeMenu person={person} {...menu} />}
    </span>
  );
}
