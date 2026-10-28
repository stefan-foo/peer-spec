import { useRef, useState } from "react";
import { MenuPopup, SelectableList } from "../../components";
import type { RepositorySnapshot } from "../../generated/bindings";
import {
  canOpenWorktree,
  deletionUnavailableReason,
  filterWorktrees,
  worktreeLocation,
  worktreeName,
} from "./repositoryModel";

/** Existing worktree commands on row menus; deletion eligibility remains owned by the core. */
export function WorktreesTab({
  snapshot,
  query,
  selected,
  onSelect,
  onOpen,
  onDelete,
  disabled,
}: {
  snapshot: RepositorySnapshot;
  query: string;
  selected: string | undefined;
  onSelect: (path: string) => void;
  onOpen: (path: string) => void;
  onDelete: (path: string) => void;
  disabled: boolean;
}) {
  const list = useRef<HTMLDivElement>(null);
  const anchor = useRef<HTMLElement | null>(null);
  const [worktreeMenu, setWorktreeMenu] = useState<string | null>(null);
  const worktrees = filterWorktrees(snapshot.worktrees, query);
  const selectedTree = worktrees.find((tree) => tree.path === selected);
  const showWorktreeMenu = (path: string) => {
    if (disabled) return;
    anchor.current =
      [...(list.current?.querySelectorAll<HTMLElement>("[data-worktree]") ?? [])].find(
        (row) => row.dataset["worktree"] === path,
      ) ?? null;
    setWorktreeMenu(path);
  };
  return (
    <div
      ref={list}
      className="repository-worktree-list"
      onKeyDown={(event) => {
        if (disabled) return;
        if (event.target instanceof Element && event.target.closest("[role=menu]") !== null) return;
        if (selected !== undefined && (event.key === " " || (event.key === "F10" && event.shiftKey))) {
          event.preventDefault();
          showWorktreeMenu(selected);
        }
        if (event.key === "Enter" && selectedTree !== undefined && canOpenWorktree(selectedTree)) {
          event.preventDefault();
          onOpen(selectedTree.path);
        }
      }}
    >
      <SelectableList
        label="Worktrees"
        items={worktrees}
        getId={(tree) => tree.path}
        selectedId={selected}
        onSelect={onSelect}
        onActivate={showWorktreeMenu}
        emptyContent="No matching worktrees"
        renderItem={(tree) => (
          <div
            className="repository-row"
            data-worktree={tree.path}
            onContextMenu={(event) => {
              event.preventDefault();
              onSelect(tree.path);
              showWorktreeMenu(tree.path);
            }}
          >
            <span className="repository-row-stack">
              <span className="repository-row-title" title={worktreeName(tree)}>
                {worktreeName(tree)}
              </span>
              <span className="repository-caption repository-path-start" title={tree.path}>
                <bdi>{worktreeLocation(snapshot, tree)}</bdi>
              </span>
            </span>
            <span className="repository-row-status">
              {[
                tree.path === snapshot.root ? "Current" : "",
                tree.prunable ? "Missing" : "",
                tree.locked ? "Locked" : "",
              ]
                .filter(Boolean)
                .join(" · ")}
            </span>
          </div>
        )}
      />
      {worktreeMenu !== null && (
        <MenuPopup
          label="Worktree actions"
          anchor={anchor}
          align="start"
          onDismiss={() => {
            setWorktreeMenu(null);
          }}
          onCloseAll={() => {
            setWorktreeMenu(null);
            list.current?.querySelector<HTMLElement>("[role=listbox]")?.focus();
          }}
          actions={[
            {
              label: "Open worktree",
              disabled: !canOpenWorktree(snapshot.worktrees.find((tree) => tree.path === worktreeMenu)),
              onSelect: () => {
                onOpen(worktreeMenu);
              },
            },
            {
              label: "Delete worktree…",
              destructive: true,
              disabled: deletionUnavailableReason(snapshot, snapshot.worktrees, worktreeMenu) !== null,
              title: deletionUnavailableReason(snapshot, snapshot.worktrees, worktreeMenu) ?? undefined,
              onSelect: () => {
                onDelete(worktreeMenu);
              },
            },
          ]}
        />
      )}
    </div>
  );
}
