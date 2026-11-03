import { type ReactNode, useRef, useState } from "react";

import {
  Icon,
  IconButton,
  type MenuAction,
  type MenuItemAction,
  MenuPopup,
  SelectableList,
} from "../../components";
import type { RepositorySnapshot } from "../../generated/bindings";
import { BranchSpecifications } from "./BranchSpecifications";
import { type GitRow } from "./branchListModel";
import { MiddleTruncatedName } from "./MiddleTruncatedName";
import { worktreeLocation, worktreeName } from "./repositoryModel";

/** The action a click and Return run: the first entry of the row's menu, unless it is unavailable. */
export function primaryAction(actions: readonly MenuAction[]): MenuItemAction | undefined {
  const first = actions[0];
  return first !== undefined && "onSelect" in first && first.disabled !== true ? first : undefined;
}

interface GitRowListProps {
  snapshot: RepositorySnapshot;
  projectId: string;
  rows: readonly GitRow[];
  query: string;
  /** The highlighted row. */
  selected: string | undefined;
  /** The row whose committed specifications are read: one the person selected, not the default. */
  previewed: string | undefined;
  onSelect: (id: string) => void;
  /** A row's menu; its first entry is what a click and Return do. */
  actions: (row: GitRow) => MenuAction[];
  disabled: boolean;
  /** ArrowUp on the first row: back to the search field. */
  onLeaveTop: () => void;
  /** A letter typed in the list: the search field takes it. */
  onTypeAhead: () => void;
}

/**
 * The Git popover's single list: branches and worktrees in sections. A click or Return runs the
 * row's first action, Ctrl+Return (Command+Return) opens a new worktree for a free branch, and the
 * right button, the "…" of the hovered row, Space or Shift+F10 open its menu. Reading never writes
 * Git; every command comes from an action.
 */
export function GitRowList({
  snapshot,
  projectId,
  rows,
  query,
  selected,
  previewed,
  onSelect,
  actions,
  disabled,
  onLeaveTop,
  onTypeAhead,
}: GitRowListProps) {
  const list = useRef<HTMLDivElement>(null);
  const anchor = useRef<HTMLElement | null>(null);
  const [menu, setMenu] = useState<GitRow | null>(null);
  const openMenu = (row: GitRow) => {
    if (disabled) return;
    anchor.current =
      [...(list.current?.querySelectorAll<HTMLElement>("[data-row-id]") ?? [])].find(
        (element) => element.dataset["rowId"] === row.id,
      ) ?? null;
    setMenu(row);
  };
  const close = () => {
    setMenu(null);
    list.current?.querySelector<HTMLElement>("[role=listbox]")?.focus();
  };
  const run = (row: GitRow, withWorktree: boolean) => {
    const options = actions(row);
    const action = withWorktree ? options.find((option) => option.id === "worktree") : primaryAction(options);
    if (action !== undefined && "onSelect" in action && action.disabled !== true) action.onSelect();
  };
  const currentIndex = rows.findIndex((row) => row.id === selected);
  const row = rows[currentIndex] ?? rows[0];
  return (
    <div
      ref={list}
      className="repository-row-list"
      onKeyDown={(event) => {
        if (event.target instanceof Element && event.target.closest("[role=menu]") !== null) return;
        if (disabled) return;
        if (event.key === "ArrowUp" && currentIndex <= 0) {
          event.preventDefault();
          onLeaveTop();
        } else if (
          event.key.length === 1 &&
          event.key !== " " &&
          !event.ctrlKey &&
          !event.metaKey &&
          !event.altKey
        ) {
          // The character is typed into the search field once it has the focus.
          onTypeAhead();
        } else if (row === undefined) {
          return;
        } else if (event.key === "Enter") {
          event.preventDefault();
          run(row, event.ctrlKey || event.metaKey);
        } else if (
          event.key === " " ||
          event.key === "ContextMenu" ||
          (event.key === "F10" && event.shiftKey)
        ) {
          event.preventDefault();
          openMenu(row);
        }
      }}
    >
      <SelectableList
        label="Branches and worktrees"
        items={rows}
        getId={(item) => item.id}
        selectedId={selected}
        onSelect={onSelect}
        onActivate={(id) => {
          const clicked = rows.find((item) => item.id === id);
          if (clicked !== undefined && !disabled) run(clicked, false);
        }}
        emptyContent={
          <span className="repository-empty">
            {query.trim() === "" ? "No other branches" : "No matching branches"}
          </span>
        }
        groupHeading={(item, index) => (item.section !== rows[index - 1]?.section ? item.section : null)}
        renderItem={(item) => {
          const name = item.kind === "branch" ? item.branch.name : worktreeName(item.tree);
          const flags =
            item.kind === "worktree"
              ? [item.tree.prunable ? "Missing" : "", item.tree.locked ? "Locked" : ""]
                  .filter(Boolean)
                  .join(" · ")
              : "";
          let status: ReactNode = null;
          if (item.kind === "branch" && item.id === previewed) {
            status = (
              <BranchSpecifications
                key={`${item.id}@${snapshot.revision}`}
                projectId={projectId}
                reference={item.id}
                revision={snapshot.revision}
              />
            );
          } else if (flags !== "") {
            status = <span className="repository-row-status">{flags}</span>;
          }
          return (
            <div
              className="repository-row"
              data-row-id={item.id}
              onContextMenu={(event) => {
                event.preventDefault();
                onSelect(item.id);
                openMenu(item);
              }}
            >
              {item.kind === "worktree" ? (
                <span className="repository-row-stack">
                  <MiddleTruncatedName text={name} match={query} />
                  <span className="repository-caption repository-path-start" title={item.tree.path}>
                    <bdi>{worktreeLocation(snapshot, item.tree)}</bdi>
                  </span>
                </span>
              ) : (
                <MiddleTruncatedName text={name} match={query} />
              )}
              <span className="repository-row-trailing">
                {status}
                <IconButton
                  size="small"
                  label={`Actions for ${name}`}
                  tabIndex={-1}
                  icon={<Icon name="more" size={14} />}
                  disabled={disabled}
                  onClick={(event) => {
                    event.stopPropagation();
                    onSelect(item.id);
                    openMenu(item);
                  }}
                />
              </span>
            </div>
          );
        }}
      />
      {menu !== null && (
        <MenuPopup
          label={`Actions for ${menu.kind === "branch" ? menu.branch.name : worktreeName(menu.tree)}`}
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
