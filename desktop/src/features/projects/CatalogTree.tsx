import { type FocusEvent, type KeyboardEvent, useMemo, useRef, useState } from "react";

import type { ProjectRow } from "../../generated/bindings";
import { ActionMenu, type MenuAction } from "./ActionMenu";
import { type CatalogSelection, type TreeNode, visibleRows } from "./treeModel";

interface CatalogTreeProps {
  nodes: readonly TreeNode[];
  selection: CatalogSelection | null;
  onSelect: (selection: CatalogSelection) => void;
  collapsed: ReadonlySet<string>;
  onCollapsedChange: (id: string, collapsed: boolean) => void;
  onShowAll: (projectId: string, all: boolean) => void;
  projectActions: (project: ProjectRow) => MenuAction[];
  /** Projects with a refresh or close in progress. */
  busyProjects: ReadonlySet<string>;
}

function selectionOf(node: TreeNode): CatalogSelection | null {
  switch (node.row.kind) {
    case "project":
      return { kind: "project", id: node.row.project.id };
    case "specification":
      return { kind: "specification", id: node.row.specification.id };
    default:
      return null;
  }
}

function isSelected(node: TreeNode, selection: CatalogSelection | null): boolean {
  const own = selectionOf(node);
  return own !== null && selection !== null && own.kind === selection.kind && own.id === selection.id;
}

/**
 * The project tree (tree view pattern): one tab stop, arrow keys move between visible rows, Right
 * and Left expand, collapse or move to the parent, Return or Space selects, and the context-menu
 * key (or Shift+F10) opens a project's actions. Rows render only what the core returned.
 */
export function CatalogTree({
  nodes,
  selection,
  onSelect,
  collapsed,
  onCollapsedChange,
  onShowAll,
  projectActions,
  busyProjects,
}: CatalogTreeProps) {
  const rows = useMemo(() => visibleRows(nodes, collapsed), [nodes, collapsed]);
  const [focusedId, setFocusedId] = useState<string | null>(null);
  const [menuFor, setMenuFor] = useState<string | null>(null);
  const rowRefs = useRef(new Map<string, HTMLElement>());

  // The tab stop: the focused row while it is visible, else the selected row, else the first.
  const tabStop =
    rows.find((row) => row.node.id === focusedId)?.node.id ??
    rows.find((row) => isSelected(row.node, selection))?.node.id ??
    rows[0]?.node.id;

  const focusRow = (id: string | undefined) => {
    if (id !== undefined) {
      setFocusedId(id);
      rowRefs.current.get(id)?.focus();
    }
  };

  const activate = (node: TreeNode) => {
    switch (node.row.kind) {
      case "show_more":
        onShowAll(node.row.projectId, true);
        return;
      case "show_less":
        onShowAll(node.row.projectId, false);
        return;
      default: {
        const own = selectionOf(node);
        if (own !== null) {
          onSelect(own);
        }
      }
    }
  };

  const onKeyDown = (event: KeyboardEvent) => {
    const index = rows.findIndex((row) => row.node.id === (focusedId ?? tabStop));
    const current = rows[index];
    if (current === undefined) {
      return;
    }
    const expandable = current.node.children.length > 0 || current.node.row.kind === "project";
    const expanded = expandable && !collapsed.has(current.node.id);
    switch (event.key) {
      case "ArrowDown":
        focusRow(rows[index + 1]?.node.id);
        break;
      case "ArrowUp":
        focusRow(rows[index - 1]?.node.id);
        break;
      case "Home":
        focusRow(rows[0]?.node.id);
        break;
      case "End":
        focusRow(rows.at(-1)?.node.id);
        break;
      case "ArrowRight":
        if (expandable && !expanded) {
          onCollapsedChange(current.node.id, false);
        } else if (expanded) {
          focusRow(current.node.children[0]?.id);
        }
        break;
      case "ArrowLeft":
        if (expanded) {
          onCollapsedChange(current.node.id, true);
        } else {
          focusRow(current.parentId ?? undefined);
        }
        break;
      case "Enter":
      case " ":
        activate(current.node);
        break;
      case "ContextMenu":
      case "F10":
        if (event.key === "F10" && !event.shiftKey) {
          return;
        }
        if (current.node.row.kind === "project") {
          setMenuFor(current.node.id);
        }
        break;
      default:
        return;
    }
    event.preventDefault();
  };

  const renderNode = (node: TreeNode, level: number) => {
    const expandable = node.children.length > 0 || node.row.kind === "project";
    const expanded = expandable && !collapsed.has(node.id);
    const selected = isSelected(node, selection);
    const common = {
      role: "treeitem",
      "aria-level": level,
      "aria-expanded": expandable ? expanded : undefined,
      "aria-selected": selectionOf(node) === null ? undefined : selected,
      tabIndex: node.id === tabStop ? 0 : -1,
      ref: (element: HTMLLIElement | null) => {
        if (element === null) {
          rowRefs.current.delete(node.id);
        } else {
          rowRefs.current.set(node.id, element);
        }
      },
      onFocus: (event: FocusEvent) => {
        if (event.target === event.currentTarget) {
          setFocusedId(node.id);
        }
      },
    } as const;
    const toggle = expandable ? (
      <button
        type="button"
        className="tree-disclosure"
        tabIndex={-1}
        aria-hidden="true"
        onClick={(event) => {
          event.stopPropagation();
          onCollapsedChange(node.id, expanded);
        }}
      >
        {expanded ? "▾" : "▸"}
      </button>
    ) : (
      <span className="tree-disclosure-placeholder" aria-hidden="true" />
    );
    const children =
      expanded && node.children.length > 0 ? (
        <ul role="group">{node.children.map((child) => renderNode(child, level + 1))}</ul>
      ) : null;
    const rowClass = (kind: string) =>
      ["tree-row", `tree-row-${kind}`, selected ? "tree-row-selected" : ""].join(" ");

    switch (node.row.kind) {
      case "project": {
        const project = node.row.project;
        const busy = busyProjects.has(project.id);
        return (
          <li
            key={node.id}
            {...common}
            aria-label={project.label}
            aria-busy={busy}
            onContextMenu={(event) => {
              event.preventDefault();
              event.stopPropagation();
              setMenuFor(node.id);
            }}
          >
            <div
              className={rowClass("project")}
              title={project.path}
              onClick={() => {
                focusRow(node.id);
                activate(node);
              }}
              onDoubleClick={() => {
                onCollapsedChange(node.id, expanded);
              }}
            >
              {toggle}
              <span className="tree-icon" aria-hidden="true">
                📁
              </span>
              <span className="tree-label">{project.label}</span>
              {busy && (
                <span className="tree-progress" role="status">
                  Working…
                </span>
              )}
              <ActionMenu
                label={`Actions for ${project.label}`}
                icon="⋯"
                actions={projectActions(project)}
                open={menuFor === node.id}
                onOpenChange={(open) => {
                  setMenuFor(open ? node.id : null);
                }}
                excludeFromTabOrder
              />
            </div>
            {children}
          </li>
        );
      }
      case "section":
        return (
          <li key={node.id} {...common} aria-label={node.row.title}>
            <div className={rowClass("section")}>
              {toggle}
              <span className="tree-label">{node.row.title}</span>
            </div>
            {children}
          </li>
        );
      case "specification": {
        const specification = node.row.specification;
        const name = specification.available ? specification.title : `${specification.title}, unavailable`;
        return (
          <li key={node.id} {...common} aria-label={name}>
            <div
              className={rowClass("specification")}
              data-available={specification.available}
              title={specification.available ? specification.path : `Unavailable: ${specification.path}`}
              onClick={() => {
                focusRow(node.id);
                activate(node);
              }}
            >
              <span className="tree-disclosure-placeholder" aria-hidden="true" />
              <span className="tree-icon" aria-hidden="true">
                {specification.available ? "📄" : "⚠"}
              </span>
              <span className="tree-label-stack">
                <span className="tree-label">{specification.title}</span>
                {specification.relative_path !== "" && (
                  <span className="tree-secondary">{specification.relative_path}</span>
                )}
              </span>
            </div>
          </li>
        );
      }
      case "show_more":
      case "show_less": {
        const label = node.row.kind === "show_more" ? "Show more" : "Show less";
        return (
          <li key={node.id} {...common} aria-label={label}>
            <div
              className={rowClass("more")}
              onClick={() => {
                focusRow(node.id);
                activate(node);
              }}
            >
              <span className="tree-disclosure-placeholder" aria-hidden="true" />
              <span className="tree-link">{label}</span>
            </div>
          </li>
        );
      }
      case "notice":
        return (
          <li key={node.id} {...common} aria-label={node.row.message}>
            <div className={rowClass("notice")} title={node.row.message}>
              <span className="tree-disclosure-placeholder" aria-hidden="true" />
              <span className="tree-icon" aria-hidden="true">
                ⓘ
              </span>
              <span className="tree-label">{node.row.message}</span>
            </div>
          </li>
        );
    }
  };

  return (
    <ul
      className="catalog-tree"
      role="tree"
      aria-label="Projects and specifications"
      onKeyDown={onKeyDown}
      // The browser's own context menu has nothing for these rows; projects open their actions.
      onContextMenu={(event) => {
        event.preventDefault();
      }}
    >
      {nodes.map((node) => renderNode(node, 1))}
    </ul>
  );
}
