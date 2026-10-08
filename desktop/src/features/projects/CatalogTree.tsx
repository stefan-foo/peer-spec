import {
  type CSSProperties,
  type FocusEvent,
  type KeyboardEvent,
  type MouseEvent,
  type PointerEvent,
  type ReactNode,
  useMemo,
  useRef,
  useState,
} from "react";

import { formatBytes, Icon, type IconName, type MenuAction, MenuButton } from "../../components";
import type { DocumentKind, ProjectRow, SpecificationRow } from "../../generated/bindings";
import { type ProjectBounds, changesOrder, dropGap, gapPosition } from "./projectReorder";
import { type CatalogSelection, type TreeNode, visibleRows } from "./treeModel";

interface CatalogTreeProps {
  nodes: readonly TreeNode[];
  selection: CatalogSelection | null;
  onSelect: (selection: CatalogSelection) => void;
  /** Whether a project or specification row is expanded; sections are always expanded. */
  isExpanded: (node: TreeNode) => boolean;
  /** Expands or collapses a row; ignored for rows that cannot collapse (sections, searching). */
  onExpandedChange: (node: TreeNode, expanded: boolean) => void;
  onShowAll: (projectId: string, all: boolean) => void;
  projectActions: (project: ProjectRow) => MenuAction[];
  specificationActions: (specification: SpecificationRow) => MenuAction[];
  /** Projects with a refresh or close in progress. */
  busyProjects: ReadonlySet<string>;
  /** A project's badges (where its checkout is, whether it needs recovery), or nothing. */
  projectBadge?: (project: ProjectRow) => ReactNode;
  /** What the badges say, for the row's accessible name (the name replaces the row's content). */
  projectBadgeLabel?: (project: ProjectRow) => string | null;
  /** A specification's badge (whether it needs recovery), or nothing. */
  specificationBadge?: (specification: SpecificationRow) => ReactNode;
  /** What the badge says, for the row's accessible name. */
  specificationBadgeLabel?: (specification: SpecificationRow) => string | null;
  /**
   * Drops a dragged project into the insertion gap `gap` (0 to the number of projects). Present
   * only while projects can be reordered (manual order, no search); then project rows drag.
   */
  onMoveProject?: (projectId: string, gap: number) => void;
}

/** A project being dragged and where it would land. */
interface ProjectDrag {
  projectId: string;
  gap: number;
  /** Where the insertion line sits, from the top of the tree. */
  lineTop: number;
}

/** Pointer travel before a press on a project row becomes a drag, so a click still selects. */
const DRAG_THRESHOLD_PX = 4;

/** How long typed text is remembered for type-to-select. */
const TYPE_AHEAD_PAUSE_MS = 800;

/** The name a row is found by when typing. */
function rowLabel(node: TreeNode): string {
  switch (node.row.kind) {
    case "project":
      return node.row.project.label;
    case "section":
      return node.row.title;
    case "specification":
      return node.row.specification.title;
    case "document":
      return node.row.document.title;
    case "show_more":
      return "Show more";
    case "show_less":
      return "Show less";
    case "notice":
      return node.row.message;
  }
}

function selectionOf(node: TreeNode): CatalogSelection | null {
  switch (node.row.kind) {
    case "project":
      return { kind: "project", id: node.row.project.id };
    case "specification":
      return { kind: "specification", id: node.row.specification.id };
    case "document":
      return {
        kind: "document",
        specificationId: node.row.specificationId,
        path: node.row.document.relative_path,
      };
    default:
      return null;
  }
}

function selectionKey(selection: CatalogSelection): string {
  return selection.kind === "document"
    ? `document:${selection.specificationId}:${selection.path}`
    : `${selection.kind}:${selection.id}`;
}

function isSelected(node: TreeNode, selection: CatalogSelection | null): boolean {
  const own = selectionOf(node);
  return own !== null && selection !== null && selectionKey(own) === selectionKey(selection);
}

/** Document icons by kind, as the native document rows (secondary colour). */
const documentIcons: Readonly<Record<DocumentKind, IconName>> = {
  Markdown: "document",
  Image: "image",
  Unsupported: "unsupported",
  SourceText: "sourceText",
};

/** The cloud-folder warning (SPEC-008 D26, DR-24); the core decides which folders are synced. */
const cloudFolderLabel = "Cloud-synced folder";
const cloudFolderDetails =
  "This folder is synced by OneDrive or another cloud service. Files that are online only are not read; Git and agent commands are not blocked.";

/** A small warning glyph whose tooltip explains the cloud-folder behaviour. */
function CloudFolderBadge() {
  return (
    <span className="tree-cloud-badge" title={cloudFolderDetails} aria-hidden="true">
      <Icon name="warning" size={12} />
    </span>
  );
}

/**
 * The project tree (tree view pattern), following the native source-list outline: one tab stop,
 * Up and Down move between visible rows, Right and Left expand, collapse or move to the parent,
 * Return or Space selects, and the context-menu key, Shift+F10 or a right click open a row's
 * actions. Rows render only what the core returned.
 */
export function CatalogTree({
  nodes,
  selection,
  onSelect,
  isExpanded,
  onExpandedChange,
  onShowAll,
  projectActions,
  specificationActions,
  busyProjects,
  projectBadge,
  projectBadgeLabel,
  specificationBadge,
  specificationBadgeLabel,
  onMoveProject,
}: CatalogTreeProps) {
  const rows = useMemo(() => visibleRows(nodes, isExpanded), [nodes, isExpanded]);
  const [focusedId, setFocusedId] = useState<string | null>(null);
  const [menuFor, setMenuFor] = useState<string | null>(null);
  const [drag, setDrag] = useState<ProjectDrag | null>(null);
  const rowRefs = useRef(new Map<string, HTMLElement>());
  const treeRef = useRef<HTMLUListElement>(null);
  // A drag ends with a click on the row it started on; that click must not select.
  const dragEnded = useRef(false);

  const projectIds = useMemo(
    () => nodes.flatMap((node) => (node.row.kind === "project" ? [node.row.project.id] : [])),
    [nodes],
  );

  /** Starts a drag of `projectId` once the pointer moves; a press that stays put is a click. */
  const startDrag = (event: PointerEvent, projectId: string) => {
    const tree = treeRef.current;
    const sourceIndex = projectIds.indexOf(projectId);
    const onControl = event.target instanceof Element && event.target.closest("button") !== null;
    if (onMoveProject === undefined || tree === null || event.button !== 0 || sourceIndex < 0 || onControl) {
      return;
    }
    const startY = event.clientY;
    let current: ProjectDrag | null = null;

    const measure = (): ProjectBounds[] => {
      const treeTop = tree.getBoundingClientRect().top;
      return projectIds.flatMap((id) => {
        const item = rowRefs.current.get(`project:${id}`);
        const header = item?.firstElementChild;
        if (item === undefined || header === null || header === undefined) {
          return [];
        }
        const bounds = item.getBoundingClientRect();
        return [
          {
            top: bounds.top - treeTop,
            headerBottom: header.getBoundingClientRect().bottom - treeTop,
            bottom: bounds.bottom - treeTop,
          },
        ];
      });
    };
    const move = (moved: globalThis.PointerEvent) => {
      if (current === null && Math.abs(moved.clientY - startY) < DRAG_THRESHOLD_PX) {
        return;
      }
      const bounds = measure();
      const gap = dropGap(bounds, moved.clientY - tree.getBoundingClientRect().top);
      current = { projectId, gap, lineTop: gapPosition(bounds, gap) };
      setDrag(current);
    };
    const listeners = new AbortController();
    const finish = (commit: boolean) => {
      listeners.abort();
      if (current !== null) {
        dragEnded.current = true;
        setTimeout(() => {
          dragEnded.current = false;
        }, 0);
        if (commit && changesOrder(sourceIndex, current.gap)) {
          onMoveProject(projectId, current.gap);
        }
      }
      setDrag(null);
    };
    const { signal } = listeners;
    window.addEventListener("pointermove", move, { signal });
    window.addEventListener(
      "pointerup",
      () => {
        finish(true);
      },
      { signal },
    );
    window.addEventListener(
      "pointercancel",
      () => {
        finish(false);
      },
      { signal },
    );
    window.addEventListener(
      "keydown",
      (pressed) => {
        if (pressed.key === "Escape") {
          pressed.stopPropagation();
          finish(false);
        }
      },
      { signal, capture: true },
    );
  };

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

  const hasMenu = (node: TreeNode) => node.row.kind === "project" || node.row.kind === "specification";
  // Projects and specifications always show a disclosure; expanding a specification selects it, so
  // its documents are listed (the native outline does the same).
  const canExpand = (node: TreeNode) =>
    node.children.length > 0 || node.row.kind === "project" || node.row.kind === "specification";

  // Type-to-select: typing the start of a row's name moves focus to the next matching row, as the
  // native outline does; the typed text is forgotten after a pause.
  const typed = useRef({ text: "", timer: 0 });
  const typeAhead = (character: string) => {
    window.clearTimeout(typed.current.timer);
    typed.current.timer = window.setTimeout(() => {
      typed.current.text = "";
    }, TYPE_AHEAD_PAUSE_MS);
    typed.current.text += character.toLocaleLowerCase();
    const start = Math.max(
      0,
      rows.findIndex((row) => row.node.id === (focusedId ?? tabStop)),
    );
    // A repeated single letter steps through the rows that start with it.
    const offset = typed.current.text.length === 1 ? 1 : 0;
    for (let step = 0; step < rows.length; step += 1) {
      const row = rows[(start + offset + step) % rows.length];
      if (row !== undefined && rowLabel(row.node).toLocaleLowerCase().startsWith(typed.current.text)) {
        focusRow(row.node.id);
        return;
      }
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
    const expanded = canExpand(current.node) && isExpanded(current.node);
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
        if (canExpand(current.node) && !expanded) {
          onExpandedChange(current.node, true);
        } else if (expanded) {
          focusRow(current.node.children[0]?.id);
        }
        break;
      case "ArrowLeft":
        if (expanded) {
          onExpandedChange(current.node, false);
        } else {
          focusRow(current.parentId ?? undefined);
        }
        break;
      case " ":
        if (typed.current.text !== "") {
          // A space inside a name being typed.
          typeAhead(" ");
        } else {
          activate(current.node);
        }
        break;
      case "Enter":
        activate(current.node);
        break;
      case "ContextMenu":
      case "F10":
        if (event.key === "F10" && !event.shiftKey) {
          return;
        }
        if (hasMenu(current.node)) {
          setMenuFor(current.node.id);
        }
        break;
      default:
        if (event.key.length === 1 && !event.ctrlKey && !event.metaKey && !event.altKey) {
          typeAhead(event.key);
          break;
        }
        return;
    }
    event.preventDefault();
  };

  const openMenu = (node: TreeNode) => (event: MouseEvent) => {
    event.preventDefault();
    event.stopPropagation();
    focusRow(node.id);
    setMenuFor(node.id);
  };

  // Row actions show on hover, keyboard focus and selection, and while their menu is open
  // (projects.css); the keyboard reaches them with the context-menu key or Shift+F10.
  const menu = (node: TreeNode, label: string, actions: MenuAction[]) => (
    <span className="tree-row-actions" data-open={menuFor === node.id}>
      <MenuButton
        label={`Actions for ${label}`}
        icon={<Icon name="more" />}
        actions={actions}
        open={menuFor === node.id}
        onOpenChange={(open) => {
          setMenuFor(open ? node.id : null);
        }}
        excludeFromTabOrder
      />
    </span>
  );

  const renderNode = (node: TreeNode, level: number) => {
    const expandable = canExpand(node);
    const expanded = expandable && isExpanded(node);
    const selected = isSelected(node, selection);
    const common = {
      role: "treeitem",
      "aria-level": level,
      "aria-expanded": expandable ? expanded : undefined,
      "aria-selected": selectionOf(node) === null ? undefined : selected,
      tabIndex: node.id === tabStop ? 0 : -1,
      // Indentation of the row content (projects.css).
      style: { "--tree-level": level } as CSSProperties,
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
    const disclosure = expandable ? (
      <span
        className="tree-disclosure"
        data-expanded={expanded}
        aria-hidden="true"
        onClick={(event) => {
          event.stopPropagation();
          onExpandedChange(node, !expanded);
        }}
      >
        <Icon name="disclosure" size={10} />
      </span>
    ) : (
      <span className="tree-disclosure" aria-hidden="true" />
    );
    const children =
      expanded && node.children.length > 0 ? (
        <ul role="group">{node.children.map((child) => renderNode(child, level + 1))}</ul>
      ) : null;
    const rowClass = (kind: string) =>
      ["tree-row", `tree-row-${kind}`, selected ? "tree-row-selected" : ""].join(" ");
    const select = () => {
      if (dragEnded.current) {
        return;
      }
      focusRow(node.id);
      activate(node);
    };

    switch (node.row.kind) {
      case "project": {
        const project = node.row.project;
        const busy = busyProjects.has(project.id);
        // The name replaces the row's content for assistive technology, so the state shown by the
        // badges and the spinner is part of it.
        const name = [
          project.label,
          project.trust === "Untrusted" ? "Untrusted" : null,
          project.cloud_synced === true ? cloudFolderLabel : null,
          projectBadgeLabel?.(project) ?? null,
          busy ? "Working" : null,
        ]
          .filter((part): part is string => part !== null)
          .join(", ");
        return (
          <li key={node.id} {...common} aria-label={name} aria-busy={busy} onContextMenu={openMenu(node)}>
            <div
              className={rowClass("project")}
              title={project.path}
              data-dragging={drag?.projectId === project.id}
              onPointerDown={(event) => {
                startDrag(event, project.id);
              }}
              onClick={select}
              onDoubleClick={() => {
                onExpandedChange(node, !expanded);
              }}
            >
              {disclosure}
              <span className="tree-icon" aria-hidden="true">
                <Icon name="project" size={14} />
              </span>
              <span className="tree-label">{project.label}</span>
              {project.trust === "Untrusted" && (
                <span className="tree-trust-badge" title="Not trusted: agents and network Git are turned off">
                  Untrusted
                </span>
              )}
              {project.cloud_synced === true && <CloudFolderBadge />}
              {projectBadge?.(project)}
              {busy && (
                <span className="tree-progress" role="status" aria-label={`Working on ${project.label}`}>
                  <span className="tree-spinner" aria-hidden="true" />
                </span>
              )}
              {menu(node, project.label, projectActions(project))}
            </div>
            {children}
          </li>
        );
      }
      case "section":
        return (
          <li key={node.id} {...common} aria-label={node.row.title}>
            <div className={rowClass("section")}>
              <span className="tree-label">{node.row.title}</span>
            </div>
            {children}
          </li>
        );
      case "specification": {
        const specification = node.row.specification;
        // A specification inside a project shares its project's warning, shown on the project row.
        const cloudSynced = specification.project_id === null && specification.cloud_synced === true;
        const name = [
          specification.title,
          specification.available ? null : "unavailable",
          cloudSynced ? cloudFolderLabel : null,
          specificationBadgeLabel?.(specification) ?? null,
        ]
          .filter((part): part is string => part !== null)
          .join(", ");
        return (
          <li key={node.id} {...common} aria-label={name} onContextMenu={openMenu(node)}>
            <div
              className={rowClass("specification")}
              data-available={specification.available}
              data-two-line={specification.relative_path !== ""}
              title={specification.available ? specification.path : `Unavailable: ${specification.path}`}
              onClick={select}
            >
              {disclosure}
              <span className="tree-icon" aria-hidden="true">
                <Icon name={specification.available ? "specification" : "unavailable"} size={14} />
              </span>
              <span className="tree-label-stack">
                <span className="tree-label">{specification.title}</span>
                {specification.relative_path !== "" && (
                  <span className="tree-secondary">{specification.relative_path}</span>
                )}
              </span>
              {cloudSynced && <CloudFolderBadge />}
              {specificationBadge?.(specification)}
              {menu(node, specification.title, specificationActions(specification))}
            </div>
            {children}
          </li>
        );
      }
      case "document": {
        const { document } = node.row;
        const twoLine = document.title !== document.relative_path;
        return (
          <li key={node.id} {...common} aria-label={document.title}>
            <div
              className={rowClass("document")}
              data-two-line={twoLine}
              title={`${document.relative_path} · ${formatBytes(document.size)}`}
              onClick={select}
            >
              <span className="tree-disclosure" aria-hidden="true" />
              <span className="tree-icon" aria-hidden="true">
                <Icon name={documentIcons[document.kind]} size={14} />
              </span>
              <span className="tree-label-stack">
                <span className="tree-label">{document.title}</span>
                {twoLine && <span className="tree-secondary">{document.relative_path}</span>}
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
            <div className={rowClass("more")} onClick={select}>
              <span className="tree-disclosure" aria-hidden="true" />
              <span className="tree-link">{label}</span>
            </div>
          </li>
        );
      }
      case "notice":
        return (
          <li key={node.id} {...common} aria-label={node.row.message}>
            <div className={rowClass("notice")} title={node.row.message}>
              <span className="tree-disclosure" aria-hidden="true" />
              <span className="tree-icon" aria-hidden="true">
                <Icon name="information" size={12} />
              </span>
              <span className="tree-label">{node.row.message}</span>
            </div>
          </li>
        );
    }
  };

  return (
    <ul
      ref={treeRef}
      className="catalog-tree"
      role="tree"
      aria-label="Projects and specifications"
      data-dragging={drag !== null}
      onKeyDown={onKeyDown}
      onContextMenu={(event) => {
        // The browser's own context menu has nothing for these rows.
        event.preventDefault();
      }}
    >
      {nodes.map((node) => renderNode(node, 1))}
      {drag !== null && (
        <li role="presentation" className="tree-insertion-line" style={{ top: drag.lineTop }} />
      )}
    </ul>
  );
}
