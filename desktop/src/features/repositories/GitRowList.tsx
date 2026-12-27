import { type ReactNode, useRef, useState } from "react";

import {
  Button,
  Icon,
  IconButton,
  type MenuAction,
  type MenuItemAction,
  MenuPopup,
  SelectableList,
} from "../../components";
import type { RepositorySnapshot } from "../../generated/bindings";
import { BranchSpecifications } from "./BranchSpecifications";
import { type GitRow, worktreeFolder } from "./branchListModel";
import { MiddleTruncatedName } from "./MiddleTruncatedName";
import { worktreeLocation, worktreeName } from "./repositoryModel";

/** What a double click, Return and the row's button run: Check out or Open, while it is available. */
export function primaryAction(actions: readonly MenuAction[]): MenuItemAction | undefined {
  return actions.find(
    (action): action is MenuItemAction =>
      (action.id === "checkout" || action.id === "open") && "onSelect" in action && action.disabled !== true,
  );
}

function rowName(row: GitRow): string {
  return row.kind === "branch" ? row.branch.name : worktreeName(row.tree);
}

interface GitRowListProps {
  /** The accessible name of the list. */
  label: string;
  snapshot: RepositorySnapshot;
  projectId: string;
  rows: readonly GitRow[];
  /** The search text the names mark. */
  query?: string;
  emptyText: string;
  /** The highlighted row. */
  selected: string | undefined;
  /** The row whose committed specifications are read: one the person selected, not the default. */
  previewed?: string | undefined;
  onSelect: (id: string) => void;
  actions: (row: GitRow) => MenuAction[];
  disabled: boolean;
  /** ArrowUp on the first row: back to the search field. */
  onLeaveTop?: () => void;
  /** A letter typed in the list: the search field takes it. */
  onTypeAhead?: () => void;
}

/**
 * The Git panel's branch list or worktree list. A click selects; a double click, Return or the
 * button on the hovered row runs the row's main action, so a stray click never changes files.
 * Ctrl+Return (Command+Return) opens a new worktree for a free branch, and the right button, the
 * "…" of the hovered row, Space or Shift+F10 open its menu.
 */
export function GitRowList({
  label,
  snapshot,
  projectId,
  rows,
  query = "",
  emptyText,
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
  const currentIndex = rows.findIndex((row) => row.id === selected);
  const row = rows[currentIndex] ?? rows[0];
  return (
    <div
      ref={list}
      className="repository-row-list"
      onDoubleClick={(event) => {
        if (disabled || !(event.target instanceof Element) || event.target.closest("button") !== null) return;
        const id = event.target.closest("[role=option]")?.querySelector<HTMLElement>("[data-row-id]")
          ?.dataset["rowId"];
        const clicked = rows.find((item) => item.id === id);
        if (clicked !== undefined) primaryAction(actions(clicked))?.onSelect();
      }}
      onKeyDown={(event) => {
        if (event.target instanceof Element && event.target.closest("[role=menu], button") !== null) return;
        if (disabled) return;
        if (event.key === "ArrowUp" && currentIndex <= 0 && onLeaveTop !== undefined) {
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
          onTypeAhead?.();
        } else if (row === undefined) {
          return;
        } else if (event.key === "Enter") {
          event.preventDefault();
          runRow(actions(row), event.ctrlKey || event.metaKey);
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
        label={label}
        items={rows}
        getId={(item) => item.id}
        selectedId={selected}
        onSelect={onSelect}
        emptyContent={<span className="repository-empty">{emptyText}</span>}
        groupHeading={(item, index) => (item.section !== rows[index - 1]?.section ? item.section : null)}
        renderItem={(item) => {
          const name = rowName(item);
          const main = primaryAction(actions(item));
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
              {item.kind === "worktree" && item.section === null ? (
                <span className="repository-row-stack">
                  <MiddleTruncatedName text={name} />
                  <span className="repository-caption repository-path-start" title={item.tree.path}>
                    <bdi>{worktreeLocation(snapshot, item.tree)}</bdi>
                  </span>
                </span>
              ) : (
                <MiddleTruncatedName text={name} match={query} />
              )}
              <span className="repository-row-trailing">
                <RowStatus
                  row={item}
                  specifications={
                    item.kind === "branch" && item.id === previewed ? (
                      <BranchSpecifications
                        key={`${item.id}@${snapshot.revision}`}
                        projectId={projectId}
                        reference={item.id}
                        revision={snapshot.revision}
                      />
                    ) : null
                  }
                />
                <span className="repository-row-actions">
                  {main !== undefined && (
                    <Button size="small" tabIndex={-1} disabled={disabled} onClick={main.onSelect}>
                      {main.id === "open" ? "Open" : "Check out"}
                    </Button>
                  )}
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
              </span>
            </div>
          );
        }}
      />
      {menu !== null && (
        <MenuPopup
          label={`Actions for ${rowName(menu)}`}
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

/** Runs a row's main action, or its new-worktree action. */
export function runRow(actions: readonly MenuAction[], newWorktree: boolean): void {
  const action = newWorktree ? actions.find((option) => option.id === "worktree") : primaryAction(actions);
  if (action !== undefined && "onSelect" in action && action.disabled !== true) action.onSelect();
}

/** What a row says at its end while it is not hovered. */
function RowStatus({ row, specifications }: { row: GitRow; specifications: ReactNode }) {
  if (row.kind === "branch") return specifications;
  if (row.current) return <span className="repository-row-status">Current</span>;
  const flags = [row.tree.prunable ? "Missing" : "", row.tree.locked ? "Locked" : ""].filter(Boolean);
  if (row.section !== null) {
    return (
      <span className="repository-row-status" title={`In the worktree ${row.tree.path}`}>
        <Icon name="project" size={12} /> {worktreeFolder(row.tree)}
      </span>
    );
  }
  return flags.length === 0 ? null : <span className="repository-row-status">{flags.join(" · ")}</span>;
}
