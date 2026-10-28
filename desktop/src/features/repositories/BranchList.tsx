import { useRef, useState } from "react";
import { type MenuAction, MenuPopup, SelectableList } from "../../components";
import type { RepositoryBranch, RepositorySnapshot } from "../../generated/bindings";
import { branchBadge } from "./branchListModel";

/** Branch rows share selection, activation and menu keys in the dialog and footer popover. */
export function BranchList({
  snapshot,
  branches,
  query,
  selected,
  onSelect,
  actions,
  disabled,
}: {
  snapshot: RepositorySnapshot;
  branches: readonly RepositoryBranch[];
  query: string;
  selected: string | undefined;
  onSelect: (reference: string) => void;
  actions: (branch: RepositoryBranch) => MenuAction[];
  disabled: boolean;
}) {
  const list = useRef<HTMLDivElement>(null);
  const anchor = useRef<HTMLElement | null>(null);
  const [menu, setMenu] = useState<RepositoryBranch | null>(null);
  const openMenu = (branch: RepositoryBranch) => {
    if (disabled) return;
    anchor.current =
      [...(list.current?.querySelectorAll<HTMLElement>("[data-reference]") ?? [])].find(
        (row) => row.dataset["reference"] === branch.reference,
      ) ?? null;
    setMenu(branch);
  };
  const close = () => {
    setMenu(null);
    list.current?.querySelector<HTMLElement>("[role=listbox]")?.focus();
  };
  return (
    <div
      ref={list}
      className="repository-branch-list"
      onKeyDown={(event) => {
        if (event.target instanceof Element && event.target.closest("[role=menu]") !== null) return;
        const branch = branches.find((candidate) => candidate.reference === selected) ?? branches[0];
        if (branch === undefined || disabled) return;
        if (event.key === "Enter") {
          event.preventDefault();
          const options = actions(branch);
          const action = options.find((option) => "onSelect" in option);
          if (event.ctrlKey || event.metaKey) {
            const worktree = options.find((option) => option.id === "worktree");
            if (worktree !== undefined && "onSelect" in worktree) worktree.onSelect();
          } else if (action !== undefined && "onSelect" in action) action.onSelect();
        } else if (event.key === " " || (event.key === "F10" && event.shiftKey)) {
          event.preventDefault();
          openMenu(branch);
        }
      }}
    >
      <SelectableList
        label="Branches"
        items={branches}
        getId={(branch) => branch.reference}
        selectedId={selected}
        onSelect={onSelect}
        onActivate={(reference) => {
          const branch = branches.find((candidate) => candidate.reference === reference);
          if (branch !== undefined) openMenu(branch);
        }}
        emptyContent="No matching branches"
        groupHeading={(branch, index) =>
          index === 0 || branch.remote !== branches[index - 1]?.remote
            ? branch.remote
              ? "Remote branches"
              : "Local branches"
            : null
        }
        renderItem={(branch) => {
          const match = query.trim();
          const offset =
            match === "" ? -1 : branch.name.toLocaleLowerCase().indexOf(match.toLocaleLowerCase());
          const badge = branchBadge(branch, snapshot.root);
          return (
            <div
              className="repository-row"
              data-reference={branch.reference}
              onContextMenu={(event) => {
                event.preventDefault();
                onSelect(branch.reference);
                openMenu(branch);
              }}
            >
              <span className="repository-row-title" title={branch.name}>
                {offset < 0 ? (
                  branch.name
                ) : (
                  <>
                    {branch.name.slice(0, offset)}
                    <mark>{branch.name.slice(offset, offset + match.length)}</mark>
                    {branch.name.slice(offset + match.length)}
                  </>
                )}
              </span>
              {badge !== null && (
                <span className="repository-row-status" title={branch.worktree_path ?? undefined}>
                  {badge}
                </span>
              )}
            </div>
          );
        }}
      />
      {menu !== null && (
        <MenuPopup
          label={`Actions for ${menu.name}`}
          anchor={anchor}
          align="start"
          actions={actions(menu)}
          onDismiss={() => {
            setMenu(null);
          }}
          onCloseAll={close}
        />
      )}
    </div>
  );
}
