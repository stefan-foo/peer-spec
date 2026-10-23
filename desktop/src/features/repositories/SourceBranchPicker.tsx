import { useCallback, useRef, useState } from "react";

import { Icon, type MenuAction, MenuPopup } from "../../components";
import type { RepositoryBranch } from "../../generated/bindings";
import { filterBranches } from "./repositoryModel";

import "./repositories.css";

/**
 * The New and Open worktree sheet's Source branch pop-up: it looks like the other pop-up buttons
 * and opens a menu with a filter field and the local branches, then the remote ones, the chosen
 * branch checked. It opens on the chosen branch, so a long list starts where the person is.
 */
export function SourceBranchPicker({
  id,
  branches,
  reference,
  onChange,
}: {
  id: string;
  branches: readonly RepositoryBranch[];
  /** The chosen branch's reference. */
  reference: string;
  onChange: (reference: string) => void;
}) {
  const [open, setOpen] = useState(false);
  const [query, setQuery] = useState("");
  const button = useRef<HTMLButtonElement>(null);
  const close = useCallback(() => {
    setOpen(false);
    setQuery("");
  }, []);
  const chosen = branches.find((branch) => branch.reference === reference)?.name ?? reference;

  const found = filterBranches(branches, query);
  const actions: MenuAction[] = [];
  found.forEach((branch, index) => {
    if (index === 0 || branch.remote !== found[index - 1]?.remote) {
      actions.push({
        id: `heading:${branch.remote ? "remote" : "local"}`,
        kind: "header",
        label: branch.remote ? "Remote branches" : "Local branches",
        ...(index > 0 ? { separated: true } : {}),
      });
    }
    actions.push({
      id: branch.reference,
      label: branch.name,
      checked: branch.reference === reference,
      onSelect: () => {
        onChange(branch.reference);
      },
    });
  });
  if (actions.length === 0) {
    actions.push({ id: "none", label: "No matching branches", disabled: true, onSelect: () => undefined });
  }

  return (
    <span className="ps-popup repository-branch-picker" data-size="regular">
      <button
        ref={button}
        id={id}
        type="button"
        className="ps-popup-select"
        aria-haspopup="menu"
        aria-expanded={open}
        aria-label={`Source branch: ${chosen}`}
        onClick={() => {
          if (open) close();
          else setOpen(true);
        }}
        onKeyDown={(event) => {
          if (event.key === "ArrowDown" || event.key === "ArrowUp") {
            event.preventDefault();
            setOpen(true);
          }
        }}
      >
        {chosen}
      </button>
      <span className="ps-popup-chevrons">
        <Icon name="menu" size={12} />
      </span>
      {open && (
        <MenuPopup
          label="Source branch"
          actions={actions}
          filter={{ label: "Find branch", query, onQueryChange: setQuery }}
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
