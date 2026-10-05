import { useCallback, useEffect, useMemo, useState } from "react";

import { useWorkbenchData } from "../../app/workbenchData";
import type { AddProjectResult, ProjectRow, SpecificationRow } from "../../generated/bindings";
import { describeFailure, failureCode } from "../../ipc/host";
import { newOperationId, refreshProject, removeProject } from "../../ipc/projects";
import { ActionMenu, type MenuAction } from "./ActionMenu";
import { AddProjectDialog } from "./AddProjectDialog";
import { CatalogTree } from "./CatalogTree";
import { catalogSortFrom, projectSortOptions, specificationSortOptions } from "./catalogSort";
import { type CatalogSelection, catalogTree } from "./treeModel";
import { RenameProjectDialog } from "./RenameProjectDialog";
import { SpecificationArchiveDialog } from "./SpecificationArchiveDialog";
import { useCatalog } from "./useCatalog";

import "./projects.css";

/** What the reader area shows for the current selection. */
export type SelectedEntry =
  { kind: "project"; project: ProjectRow } | { kind: "specification"; specification: SpecificationRow };

interface ProjectSidebarProps {
  selection: CatalogSelection | null;
  onSelectionChange: (selection: CatalogSelection | null) => void;
  /** Reports the selected row as the latest presentation shows it, or 
ull when it is not shown. */
  onSelectedEntryChange: (entry: SelectedEntry | null) => void;
}

type OpenDialog = { kind: "add" } | { kind: "rename"; project: ProjectRow } | { kind: "archive" } | null;

/**
 * The projects sidebar (T2.8), following the native sidebar: Add project, the Projects menu
 * (orders and the specification archive), search across all projects and specifications, and the
 * project tree with each project's actions (Rename, Close project, Refresh). Ordering, search,
 * archive membership and every rule come from the core.
 */
export function ProjectSidebar({ selection, onSelectionChange, onSelectedEntryChange }: ProjectSidebarProps) {
  const { ready, feed } = useWorkbenchData();
  const [query, setQuery] = useState("");
  const catalog = useCatalog(query);
  const [collapsed, setCollapsed] = useState<ReadonlySet<string>>(new Set());
  const [expandedLists, setExpandedLists] = useState<ReadonlySet<string>>(new Set());
  const [busyProjects, setBusyProjects] = useState<ReadonlySet<string>>(new Set());
  const [dialog, setDialog] = useState<OpenDialog>(null);
  const [menuOpen, setMenuOpen] = useState(false);
  const [failure, setFailure] = useState<string | null>(null);

  const searching = query.trim() !== "";
  const presentation = catalog.presentation;
  const nodes = useMemo(
    () => (presentation === null ? [] : catalogTree(presentation, { searching, expandedLists, selection })),
    [presentation, searching, expandedLists, selection],
  );
  const sort = catalog.preferences === null ? undefined : catalogSortFrom(catalog.preferences);

  const findEntry = useCallback(
    (target: CatalogSelection): SelectedEntry | null => {
      if (presentation === null) {
        return null;
      }
      if (target.kind === "project") {
        const project = presentation.projects.find((candidate) => candidate.id === target.id);
        return project === undefined ? null : { kind: "project", project };
      }
      const specification = [
        ...presentation.projects.flatMap((project) => project.specifications),
        ...presentation.standalone_specs,
        ...presentation.archived,
      ].find((candidate) => candidate.id === target.id);
      return specification === undefined ? null : { kind: "specification", specification };
    },
    [presentation],
  );

  const setBusy = (projectId: string, busy: boolean) => {
    setBusyProjects((current) => {
      const next = new Set(current);
      if (busy) {
        next.add(projectId);
      } else {
        next.delete(projectId);
      }
      return next;
    });
  };

  const refresh = async (project: ProjectRow) => {
    setBusy(project.id, true);
    try {
      await refreshProject(newOperationId(), project.id);
      // The change feed also reports it; reading now keeps the tree current if the feed has ended.
      catalog.reload();
    } catch (error: unknown) {
      if (failureCode(error) !== "cancelled") {
        setFailure(`${project.label} could not be refreshed: ${describeFailure(error)}`);
      }
    } finally {
      setBusy(project.id, false);
    }
  };

  const close = async (project: ProjectRow) => {
    setBusy(project.id, true);
    try {
      await removeProject(project.id, project.catalog_generation);
      if (
        (selection?.kind === "project" && selection.id === project.id) ||
        (selection?.kind === "specification" &&
          project.specifications.some((specification) => specification.id === selection.id))
      ) {
        onSelectionChange(null);
      }
    } catch (error: unknown) {
      setFailure(`${project.label} could not be closed: ${describeFailure(error)}`);
    } finally {
      setBusy(project.id, false);
      catalog.reload();
    }
  };

  const projectActions = (project: ProjectRow): MenuAction[] => {
    const busy = busyProjects.has(project.id);
    return [
      {
        label: "Rename…",
        disabled: busy,
        onSelect: () => {
          setDialog({ kind: "rename", project });
        },
      },
      { label: "Close project", disabled: busy, onSelect: () => void close(project) },
      { label: "Refresh", disabled: busy, separated: true, onSelect: () => void refresh(project) },
    ];
  };

  const saveOrder = (save: () => Promise<void>) => {
    save().catch((error: unknown) => {
      setFailure(`The order could not be saved: ${describeFailure(error)}`);
    });
  };

  const projectsMenu: MenuAction[] = [
    {
      label: "Add project…",
      onSelect: () => {
        setDialog({ kind: "add" });
      },
    },
    ...projectSortOptions.map((option, index) => ({
      label: option.label,
      group: "Sort projects",
      separated: index === 0,
      checked: sort?.projects === option.sort,
      disabled: catalog.preferences === null,
      onSelect: () => {
        saveOrder(() => catalog.saveProjectSort(option.sort));
      },
    })),
    ...specificationSortOptions.map((option, index) => ({
      label: option.label,
      group: "Sort specifications",
      separated: index === 0,
      checked: sort?.specifications === option.sort,
      disabled: catalog.preferences === null,
      onSelect: () => {
        saveOrder(() => catalog.saveSpecificationSort(option.sort));
      },
    })),
    {
      label: "Specification archive…",
      separated: true,
      disabled: presentation === null,
      onSelect: () => {
        setDialog({ kind: "archive" });
      },
    },
  ];

  useEffect(() => {
    onSelectedEntryChange(selection === null ? null : findEntry(selection));
  }, [selection, findEntry, onSelectedEntryChange]);

  const added = (result: AddProjectResult) => {
    setDialog(null);
    setCollapsed((current) => {
      const next = new Set(current);
      next.delete(`project:${result.project_id}`);
      return next;
    });
    catalog.reload();
    onSelectionChange({ kind: "project", id: result.project_id });
  };

  const unavailable = feed.kind === "no_host" ? "Running without the desktop host" : null;
  const hasProjects =
    presentation !== null && (presentation.projects.length > 0 || presentation.standalone_specs.length > 0);

  return (
    <nav className="sidebar projects-sidebar" aria-label="Projects">
      <div className="sidebar-header">
        <h2 className="sidebar-heading">Projects</h2>
        <button
          type="button"
          className="sidebar-icon-button"
          aria-label="Add project"
          title="Add project"
          disabled={!ready}
          onClick={() => {
            setDialog({ kind: "add" });
          }}
        >
          +
        </button>
        <ActionMenu
          label="Projects menu"
          icon="⋯"
          actions={projectsMenu}
          open={menuOpen}
          onOpenChange={setMenuOpen}
        />
      </div>
      <input
        type="search"
        className="sidebar-search"
        placeholder="Search"
        aria-label="Search projects and specifications"
        value={query}
        disabled={!ready}
        onChange={(event) => {
          setQuery(event.target.value);
        }}
      />
      {failure !== null && (
        <div className="sidebar-failure" role="alert">
          <span>{failure}</span>
          <button
            type="button"
            aria-label="Dismiss"
            onClick={() => {
              setFailure(null);
            }}
          >
            ×
          </button>
        </div>
      )}
      {catalog.preferencesFailure !== null && (
        <p className="sidebar-failure" role="alert">
          {catalog.preferencesFailure}
        </p>
      )}
      {catalog.catalogFailure !== null && (
        <p className="sidebar-failure" role="alert">
          {searching ? "Search failed" : "Projects could not be updated"}: {catalog.catalogFailure}
        </p>
      )}
      {feed.kind === "ended" || feed.kind === "failed" ? (
        <p className="sidebar-failure" role="alert">
          Changes are no longer followed: {feed.message}
        </p>
      ) : null}
      {unavailable !== null && <p className="empty-state">{unavailable}</p>}
      {presentation !== null && !hasProjects && (
        <p className="empty-state">{searching ? "No matches" : "No projects yet"}</p>
      )}
      {presentation === null && ready && catalog.loading && <p className="empty-state">Loading projects…</p>}
      <CatalogTree
        nodes={nodes}
        selection={selection}
        onSelect={onSelectionChange}
        collapsed={collapsed}
        onCollapsedChange={(id, isCollapsed) => {
          setCollapsed((current) => {
            const next = new Set(current);
            if (isCollapsed) {
              next.add(id);
            } else {
              next.delete(id);
            }
            return next;
          });
        }}
        onShowAll={(projectId, all) => {
          setExpandedLists((current) => {
            const next = new Set(current);
            if (all) {
              next.add(projectId);
            } else {
              next.delete(projectId);
            }
            return next;
          });
        }}
        projectActions={projectActions}
        busyProjects={busyProjects}
      />
      {dialog?.kind === "add" && (
        <AddProjectDialog
          onAdded={added}
          onCatalogMayHaveChanged={catalog.reload}
          onClose={() => {
            setDialog(null);
          }}
        />
      )}
      {dialog?.kind === "rename" && (
        <RenameProjectDialog
          project={dialog.project}
          onRenamed={() => {
            setDialog(null);
            catalog.reload();
          }}
          onClose={() => {
            setDialog(null);
          }}
        />
      )}
      {dialog?.kind === "archive" && presentation !== null && (
        <SpecificationArchiveDialog
          archived={presentation.archived}
          onOpen={(specification) => {
            setDialog(null);
            onSelectionChange({ kind: "specification", id: specification.id });
          }}
          onClose={() => {
            setDialog(null);
          }}
        />
      )}
    </nav>
  );
}
