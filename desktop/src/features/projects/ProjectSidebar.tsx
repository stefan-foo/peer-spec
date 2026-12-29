import {
  type ReactNode,
  type RefObject,
  useCallback,
  useEffect,
  useImperativeHandle,
  useMemo,
  useRef,
  useState,
} from "react";
import { createPortal } from "react-dom";

import { commandShortcutLabel, useAppCommand } from "../../app/appCommands";
import { entityKeys } from "../../app/entityCache";
import { useWorkbenchData } from "../../app/workbenchData";
import {
  Button,
  Icon,
  IconButton,
  InlineNotice,
  type MenuAction,
  MenuButton,
  type MenuItemAction,
} from "../../components";
import type {
  AddProjectResult,
  CatalogSnapshot,
  DocumentEntry,
  PluginImporter,
  ProjectRow,
  SpecificationRow,
} from "../../generated/bindings";
import { describeFailure, failureCode } from "../../ipc/host";
import {
  newOperationId,
  refreshProject,
  removeProject,
  renameProject,
  renameSpecification,
  revealProject,
  setDesignSystem,
  setProjectTrust,
} from "../../ipc/projects";
import { useStartSelection } from "../home/startSelection";
import { readingRecords, useReadingRecords } from "../reader/readingRecords";
import { HomeSidebarRow } from "../home/HomeSidebarRow";
import { RecoveryBadge } from "../recovery/RecoveryBlockerList";
import { placesNeedingRecovery } from "../recovery/recoveryModel";
import { useRecovery } from "../recovery/useRecoveryBlockers";
import { RepositoryPanel, type RepositoryPanelHandle } from "../repositories/RepositoryPanel";
import { LinkedCheckoutFooter } from "../collaboration/CodeContext";
import { JoinRequestDot } from "../collaboration/JoinRequestDot";
import { useJoinRequests } from "../collaboration/JoinRequests";
import { joinDotLabel, sidebarJoinCount } from "../collaboration/joinRequestModel";
import { RepositoryFooter } from "../repositories/RepositoryFooter";
import { firstChosenSpecification, worktreeLabel } from "../repositories/repositoryModel";
import { useRepositories } from "../repositories/useRepositories";
import { currentPlatform, fileManagerLabel } from "../../theme/platform";
import type { OpenedWorktree } from "../repositories/WorktreeCheckoutDialog";
import { AddProjectDialog } from "./AddProjectDialog";
import { CatalogTree } from "./CatalogTree";
import { catalogSortFrom, projectSortOptions, specificationSortOptions } from "./catalogSort";
import { locateSpecification } from "./locateSpecification";
import { NewSpecificationDialog } from "./NewSpecificationDialog";
import { currentImportProject, PluginImportDialog, usePluginImporters } from "./PluginImportDialog";
import { stepGap } from "./projectReorder";
import { RenameDialog } from "./RenameDialog";
import { SpecificationArchiveDialog } from "./SpecificationArchiveDialog";
import { SpecificationLocationsDialog } from "./SpecificationLocationsDialog";
import { useCollapsedProjects } from "./useCollapsedProjects";
import { useSpecificationFiles } from "./useSpecificationFiles";
import { useSpecificationMarks } from "./useSpecificationMarks";
import { revealDocument, setFolderOpen, useAllOpenFolders } from "../../app/openFolders";
import { VisibleSpecificationsDialog } from "./VisibleSpecificationsDialog";
import {
  type CatalogSelection,
  type DocumentListing,
  type TreeNode,
  activeSpecificationId,
  canAddSpecification,
  catalogTree,
  documentToOpen,
} from "./treeModel";
import { useCatalog } from "./useCatalog";

import "./projects.css";

/** What the reader area and the title bar show for the current selection. */
export type SelectedEntry =
  | { kind: "project"; project: ProjectRow }
  // `project` is the specification's project, or `null` for an opened (standalone) specification;
  // `document` is the selected document of the specification, when one is selected.
  | ({
      kind: "specification";
      specification: SpecificationRow;
      project: ProjectRow | null;
    } & (
      | { document: DocumentEntry; documents: readonly DocumentEntry[] }
      | { document?: undefined; documents?: undefined }
    ));

const addProjectShortcut = commandShortcutLabel("add_project");
const searchShortcut = commandShortcutLabel("search_projects");
const refreshShortcut = commandShortcutLabel("refresh_project");
const addSpecificationShortcut = commandShortcutLabel("add_specification");
const renameShortcut = commandShortcutLabel("rename_project");
const closeShortcut = commandShortcutLabel("close_project");

/** The actions of a project’s ⋯ menu, as the navigator offers them. */
export type ProjectActions = (project: ProjectRow) => MenuAction[];

interface ProjectSidebarProps {
  selection: CatalogSelection | null;
  onSelectionChange: (selection: CatalogSelection | null) => void;
  /**
   * Opens a specification's document after the specification itself was selected (not a choice of
   * that document, so it does not change the view the specification is shown in).
   */
  onOpenSpecificationDocument: (selection: CatalogSelection) => void;
  /** Reports the selected row as the latest presentation shows it, or `null` when it is not shown. */
  onSelectedEntryChange: (entry: SelectedEntry | null) => void;
  /** A window-layout control at the end of the header. */
  headerTrailing?: ReactNode;
  /** Shown right after the Git control in the footer row (the shell's theme menu and Settings gear). */
  footerTrailing?: ReactNode;
  /** Receives the project menu’s builder, so the project page offers the same menu. */
  projectActionsRef?: RefObject<ProjectActions | null>;
  /** The shell owns Git's dock. The sidebar supplies the project and its commands. */
  repositoryDock: {
    host: HTMLElement | null;
    visible: boolean;
    enabled: boolean;
    show: () => void;
    close: () => void;
    reportAvailable: (available: boolean) => void;
    toggle: RefObject<(() => void) | null>;
    moveControl: ReactNode;
  };
}

type OpenDialog =
  | { kind: "add" }
  | { kind: "rename_project"; project: ProjectRow }
  | { kind: "rename_specification"; specification: SpecificationRow }
  | { kind: "archive" }
  | { kind: "locations"; project: ProjectRow }
  | { kind: "new_specification"; projectId: string }
  | { kind: "import"; projectId: string; importer: PluginImporter; initialId: string | null }
  | { kind: "visibility"; project: ProjectRow }
  | null;

function toggled(set: ReadonlySet<string>, id: string, member: boolean): ReadonlySet<string> {
  const next = new Set(set);
  if (member) {
    next.add(id);
  } else {
    next.delete(id);
  }
  return next;
}

/** What the navigator lists. */
type NavigatorView = "projects" | "files";

const navigatorViewLabels: Readonly<Record<NavigatorView, string>> = { projects: "Projects", files: "Files" };

/**
 * The projects navigator (T2.8, SPEC-015 REQ-087), following the native sidebar
 * (`WorkbenchView.swift`, `desktop/design/swift-reference/projects.md`): a header with the Projects
 * menu (collapse or expand all, orders, the specification archive and the selected project's
 * actions), search and Add project; the search row; and the project tree: project headers (name,
 * caret, ⋯) over single-line specification rows with one state mark. Ordering, search, archive
 * membership, the state marks and every rule come from the core. The heading's menu also switches
 * the navigator to its Files view: the same tree, where each specification expands like a folder
 * over its files, listed when it is first expanded; a file row opens that document.
 *
 * Shortcuts: Ctrl+Shift+O adds a project, Ctrl+N adds a specification, Ctrl+Shift+F searches, Ctrl+R
 * refreshes the selected project, Ctrl+Shift+R renames it and Ctrl+Shift+Delete closes it (Cmd on
 * macOS).
 */
export function ProjectSidebar({
  selection,
  onSelectionChange,
  onOpenSpecificationDocument,
  onSelectedEntryChange,
  headerTrailing,
  footerTrailing,
  projectActionsRef,
  repositoryDock,
}: ProjectSidebarProps) {
  const { cache, ready, feed } = useWorkbenchData();
  const [query, setQuery] = useState("");
  const [searchVisible, setSearchVisible] = useState(false);
  const searchRef = useRef<HTMLInputElement>(null);
  const catalog = useCatalog(query);
  // Reopens the specification this window last showed (REQ-076.2) and remembers the one it shows.
  useStartSelection(catalog.presentation, selection, onSelectionChange);
  const [failure, setFailure] = useState<string | null>(null);
  // Projects are expanded unless the person collapsed them; that choice is saved (REQ-087.5).
  const projects = useCollapsedProjects(catalog.preferences, setFailure);
  // The project shown only because the selected specification is in it. This is not a choice of the
  // person and is never saved: the saved collapsed set stays what they chose.
  const [revealed, setRevealed] = useState<ReadonlySet<string>>(new Set());
  const marks = useSpecificationMarks();
  const joinRequests = useJoinRequests();
  const [expandedLists, setExpandedLists] = useState<ReadonlySet<string>>(new Set());
  const [busyProjects, setBusyProjects] = useState<ReadonlySet<string>>(new Set());
  const [dialog, setDialog] = useState<OpenDialog>(null);
  const importers = usePluginImporters(setFailure);
  const [menuOpen, setMenuOpen] = useState(false);
  // What the navigator lists: the projects (the default) or also each specification's files. A
  // choice for this window, not saved, like which specifications are expanded in the Files view.
  const [view, setView] = useState<NavigatorView>("projects");
  const [expandedSpecifications, setExpandedSpecifications] = useState<ReadonlySet<string>>(new Set());
  const openFolders = useAllOpenFolders();
  // The documents of the active specification, from the core's inventory (document_inventory), are
  // listed together with the files of the specifications expanded in the Files view
  // (`useSpecificationFiles`), so they are listed again whenever the catalog is stale: a scan after
  // a change on disk (`CatalogChanged`), missed notices (`Resync`) or a manual refresh, and when
  // the extensions change. They are not tree rows (REQ-087.3); selecting a specification opens one
  // of them.
  const activeSpecification = activeSpecificationId(selection);
  const listedSpecifications = useMemo(() => {
    const listed = new Set(view === "files" ? expandedSpecifications : []);
    if (activeSpecification !== null) listed.add(activeSpecification);
    return [...listed];
  }, [view, expandedSpecifications, activeSpecification]);
  const specificationFiles = useSpecificationFiles(listedSpecifications);

  const searching = query.trim() !== "";
  const presentation = catalog.presentation;
  const importProject =
    dialog?.kind === "import"
      ? currentImportProject(presentation?.projects ?? [], importers, dialog.projectId, dialog.importer)
      : undefined;
  if (dialog?.kind === "import" && importProject === undefined) {
    setDialog(null);
    setFailure("The project or extension changed. Reopen the import dialog to continue.");
  }
  // A specification that becomes selected, from the tree or from a link, the title bar or the
  // restored window, shows its project when the person collapsed it (adjusted while rendering, so
  // no frame shows the selection hidden). The saved collapsed set is not touched.
  const activeProject =
    activeSpecification === null
      ? null
      : (presentation?.projects.find((project) =>
          project.specifications.some((specification) => specification.id === activeSpecification),
        )?.id ?? null);
  const [revealedFor, setRevealedFor] = useState<string | null>(null);
  if (activeProject !== revealedFor) {
    setRevealedFor(activeProject);
    setRevealed(activeProject === null ? new Set() : new Set([activeProject]));
  }
  const projectExpanded = useCallback(
    (projectId: string) => !projects.collapsed.has(projectId) || revealed.has(projectId),
    [projects.collapsed, revealed],
  );
  /** The person expands or collapses one project: saved, and no longer shown for the selection. */
  const setProjectExpanded = (projectId: string, expand: boolean) => {
    setRevealed((current) => toggled(current, projectId, false));
    projects.setCollapsed(projectId, !expand);
  };
  const activeFiles = activeSpecification === null ? undefined : specificationFiles.get(activeSpecification);
  // Until the active specification is listed, it is loading.
  const documents = useMemo<DocumentListing | null>(
    () =>
      activeSpecification === null
        ? null
        : { specificationId: activeSpecification, documents: activeFiles ?? { kind: "loading" } },
    [activeSpecification, activeFiles],
  );

  // Selecting a specification opens a document, as in the native app: the one last shown for it in
  // this session, otherwise the first in the core's inventory order. Remembered per specification
  // for the session only, like the native `selectedDocumentBySpecification`.
  // After a restart it is the document last read (SPEC-015 Q2), once the history is read.
  const lastDocuments = useRef(new Map<string, string>());
  const readings = useReadingRecords();
  useEffect(() => {
    if (selection?.kind === "document") {
      lastDocuments.current.set(selection.specificationId, selection.path);
    }
  }, [selection]);
  useEffect(() => {
    if (selection?.kind !== "specification" || !readings.loaded) {
      return;
    }
    const remembered =
      lastDocuments.current.get(selection.id) ?? readingRecords.lastDocumentOf(selection.id) ?? undefined;
    const path = documentToOpen(documents, selection.id, remembered);
    if (path !== null) {
      onOpenSpecificationDocument({ kind: "document", specificationId: selection.id, path });
    }
  }, [selection, documents, onOpenSpecificationDocument, readings.loaded]);

  // In the Files view the shown document's specification and folders open, so its row is in view;
  // collapsing them again holds until another document is shown. The specification expands while
  // rendering, so no frame shows the shown file hidden.
  const shownInFiles =
    view === "files" && selection?.kind === "document"
      ? { specificationId: selection.specificationId, path: selection.path }
      : null;
  const revealKey = shownInFiles === null ? null : `${shownInFiles.specificationId}/${shownInFiles.path}`;
  const [revealedDocument, setRevealedDocument] = useState<string | null>(null);
  if (revealKey !== revealedDocument) {
    setRevealedDocument(revealKey);
    if (shownInFiles !== null && !expandedSpecifications.has(shownInFiles.specificationId)) {
      setExpandedSpecifications(toggled(expandedSpecifications, shownInFiles.specificationId, true));
    }
  }
  const revealedSpecification = shownInFiles?.specificationId;
  const revealedPath = shownInFiles?.path;
  useEffect(() => {
    if (revealedSpecification !== undefined && revealedPath !== undefined) {
      revealDocument(revealedSpecification, revealedPath);
    }
  }, [revealedSpecification, revealedPath]);

  const nodes = useMemo(
    () =>
      presentation === null
        ? []
        : catalogTree(presentation, {
            searching,
            expandedLists,
            selection,
            ...(view === "files" ? { specificationFiles: (id: string) => specificationFiles.get(id) } : {}),
          }),
    [presentation, searching, expandedLists, selection, view, specificationFiles],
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
      const specificationId = target.kind === "document" ? target.specificationId : target.id;
      const specification = [
        ...presentation.projects.flatMap((project) => project.specifications),
        ...presentation.standalone_specs,
        ...presentation.archived,
      ].find((candidate) => candidate.id === specificationId);
      if (specification === undefined) {
        return null;
      }
      const project = presentation.projects.find((candidate) => candidate.id === specification.project_id);
      const entry = { kind: "specification" as const, specification, project: project ?? null };
      if (target.kind !== "document" || documents?.documents.kind !== "loaded") return entry;
      const entries = documents.documents.entries;
      const document = entries.find((candidate) => candidate.relative_path === target.path);
      return document === undefined ? entry : { ...entry, document, documents: entries };
    },
    [presentation, documents],
  );

  useEffect(() => {
    onSelectedEntryChange(selection === null ? null : findEntry(selection));
  }, [selection, findEntry, onSelectedEntryChange]);

  /** The selected project, or the project of the selected specification. */
  const selectedProject = useMemo(() => {
    if (presentation === null || selection === null) {
      return undefined;
    }
    return presentation.projects.find((project) =>
      selection.kind === "project"
        ? project.id === selection.id
        : project.specifications.some(
            (specification) => specification.id === activeSpecificationId(selection),
          ),
    );
  }, [presentation, selection]);

  const repositoryPanel = useRef<RepositoryPanelHandle>(null);
  const repositoryButton = useRef<HTMLButtonElement>(null);
  const [heldRepositoryProject, setHeldRepositoryProject] = useState<ProjectRow | null>(null);
  const repositoryProjectId = heldRepositoryProject?.id;
  const repositories = useRepositories(selectedProject?.id);
  const recoveryBlockers = useRecovery().blockers;
  const needsRecovery = useMemo(() => placesNeedingRecovery(recoveryBlockers), [recoveryBlockers]);
  const selectedRepository =
    selectedProject === undefined ? undefined : repositories.entries.get(selectedProject.id);
  const unfilteredProjects = catalog.presentationFiltered ? undefined : presentation?.projects;
  const currentRepositoryProject = unfilteredProjects?.find((project) => project.id === repositoryProjectId);
  // A filtered list cannot tell us that a project was removed. A full refresh can.
  const repositoryProject =
    unfilteredProjects === undefined ? (heldRepositoryProject ?? undefined) : currentRepositoryProject;
  const removed = heldRepositoryProject !== null && repositoryProject === undefined;
  if (
    heldRepositoryProject !== null &&
    repositoryProject !== heldRepositoryProject &&
    (!removed || !repositoryDock.visible)
  ) {
    setHeldRepositoryProject(repositoryProject ?? null);
  }
  const canOpenSelectedRepository =
    ready && selectedProject !== undefined && selectedRepository?.snapshot !== null;
  const gitAvailable = canOpenSelectedRepository || repositoryProject !== undefined;
  const { reportAvailable, close: closeDock, toggle: toggleDock } = repositoryDock;
  useEffect(() => {
    reportAvailable(gitAvailable);
  }, [reportAvailable, gitAvailable]);
  const closeRepository = () => {
    setHeldRepositoryProject(null);
    closeDock();
  };
  useEffect(() => {
    if (removed) closeDock();
  }, [closeDock, removed]);
  const { refresh: refreshRepository } = repositories;
  const refreshOpenRepository = useCallback(() => {
    if (repositoryProjectId !== undefined) refreshRepository(repositoryProjectId);
  }, [repositoryProjectId, refreshRepository]);
  const showRepository = (project: ProjectRow) => {
    if (!repositoryDock.enabled) return;
    if (repositoryProjectId !== project.id && repositoryPanel.current?.canSwitchProject === false) {
      repositoryDock.show();
      return;
    }
    if (repositoryProjectId !== project.id) {
      setHeldRepositoryProject(project);
    } else if (repositoryDock.visible) {
      repositoryPanel.current?.focusSearch();
    }
    repositoryDock.show();
  };
  const openSelectedRepository = () => {
    if (!repositoryDock.enabled) return;
    const project = canOpenSelectedRepository ? selectedProject : repositoryProject;
    if (project !== undefined) showRepository(project);
  };
  const toggleRepository = () => {
    if (
      repositoryDock.visible &&
      (!canOpenSelectedRepository || selectedProject.id === repositoryProjectId)
    ) {
      repositoryPanel.current?.requestClose();
    } else openSelectedRepository();
  };
  useImperativeHandle(toggleDock, () => toggleRepository);

  const setBusy = (projectId: string, busy: boolean) => {
    setBusyProjects((current) => toggled(current, projectId, busy));
  };

  const refresh = useCallback(
    async (project: ProjectRow) => {
      setBusyProjects((current) => toggled(current, project.id, true));
      try {
        await refreshProject(newOperationId(), project.id);
        // The change feed reports it too; refreshing now keeps the tree, the documents and the
        // reader current if the feed has ended.
        cache.refresh(entityKeys.catalog);
      } catch (error: unknown) {
        if (failureCode(error) !== "cancelled") {
          setFailure(`${project.label} could not be refreshed: ${describeFailure(error)}`);
        }
      } finally {
        setBusyProjects((current) => toggled(current, project.id, false));
      }
    },
    [cache],
  );

  const close = async (project: ProjectRow) => {
    setBusy(project.id, true);
    try {
      await removeProject(project.id, project.catalog_generation);
      if (selectedProject?.id === project.id) {
        onSelectionChange(null);
      }
    } catch (error: unknown) {
      setFailure(`${project.label} could not be closed: ${describeFailure(error)}`);
    } finally {
      setBusy(project.id, false);
      catalog.reload();
    }
  };

  // Projects reorder only in the manual order and not while a search filters the list, as in the
  // native sidebar; the core computes every new order (`moved_manual_order`).
  const canReorder = sort?.projects === "Manual" && !searching && presentation !== null;
  const [moving, setMoving] = useState(false);

  const moveProject = useCallback(
    async (project: ProjectRow, gap: number) => {
      setMoving(true);
      try {
        await catalog.moveProject(project.id, gap);
      } catch (error: unknown) {
        setFailure(`${project.label} could not be moved: ${describeFailure(error)}`);
      } finally {
        setMoving(false);
      }
    },
    [catalog],
  );

  /** Move up and Move down for `project`: the keyboard alternative to dragging its row. */
  const moveActions = (project: ProjectRow): MenuAction[] => {
    const projects = presentation?.projects ?? [];
    const index = projects.findIndex((candidate) => candidate.id === project.id);
    if (!canReorder || index < 0) {
      return [];
    }
    return (["up", "down"] as const).map((direction, order) => {
      const gap = stepGap(index, projects.length, direction);
      return {
        label: direction === "up" ? "Move up" : "Move down",
        separated: order === 0,
        disabled: moving || gap === undefined,
        onSelect: () => {
          if (gap !== undefined) {
            void moveProject(project, gap);
          }
        },
      };
    });
  };

  const changeTrust = async (project: ProjectRow) => {
    const trust = project.trust === "Trusted" ? "Untrusted" : "Trusted";
    try {
      await setProjectTrust(project.id, trust);
    } catch (error: unknown) {
      setFailure(`The trust of ${project.label} could not be changed: ${describeFailure(error)}`);
    } finally {
      catalog.reload();
    }
  };

  /** Trust project / Stop trusting project (D39); the core enforces the answer. */
  const trustAction = (project: ProjectRow): MenuAction => ({
    label: project.trust === "Trusted" ? "Stop trusting project" : "Trust project",
    disabled: busyProjects.has(project.id),
    onSelect: () => void changeTrust(project),
  });

  const reveal = async (project: ProjectRow) => {
    try {
      await revealProject(project.id);
    } catch (error: unknown) {
      setFailure(`${project.label} could not be shown in the file manager: ${describeFailure(error)}`);
    }
  };

  const importActions = (project: ProjectRow): MenuItemAction[] => {
    if (project.trust !== "Trusted" || project.roots.length === 0) return [];
    const active = activeSpecification === null ? undefined : specificationFiles.get(activeSpecification);
    return importers.map((importer) => ({
      id: `import:${importer.plugin_id}:${importer.file}`,
      label: `${importer.label}…`,
      description: importer.plugin_name,
      disabled: busyProjects.has(project.id),
      onSelect: () => {
        const selected =
          project.id === selectedProject?.id &&
          active?.kind === "loaded" &&
          active.entries.some(
            (entry) =>
              entry.relative_path === importer.file &&
              entry.viewer?.plugin_id === importer.plugin_id &&
              entry.viewer.checksum === importer.checksum &&
              entry.viewer.private_installation === importer.private_installation,
          );
        setDialog({
          kind: "import",
          projectId: project.id,
          importer,
          initialId: selected ? activeSpecification : null,
        });
      },
    }));
  };

  /** A project header's ⋯ menu (REQ-087.4); Refresh and the order stay in the Projects menu. */
  const projectActions = (project: ProjectRow): MenuAction[] => {
    const busy = busyProjects.has(project.id);
    return [
      {
        label: "Add specification…",
        disabled: busy || project.roots.length === 0,
        onSelect: () => {
          setDialog({ kind: "new_specification", projectId: project.id });
        },
      },
      ...importActions(project),
      {
        label: "Open project page",
        onSelect: () => {
          onSelectionChange({ kind: "project", id: project.id });
        },
      },
      {
        label: "Git branches and worktrees…",
        separated: true,
        // A folder outside Git has nothing to browse (the footer is absent for it too).
        disabled: busy || !repositoryDock.enabled || repositories.entries.get(project.id)?.snapshot === null,
        onSelect: () => {
          if (project.id !== selectedProject?.id) onSelectionChange({ kind: "project", id: project.id });
          showRepository(project);
        },
      },
      {
        label: "Specification locations…",
        disabled: busy,
        onSelect: () => {
          setDialog({ kind: "locations", project });
        },
      },
      {
        label: "Visible specifications…",
        disabled: busy,
        onSelect: () => {
          setDialog({ kind: "visibility", project });
        },
      },
      {
        label: "Rename…",
        separated: true,
        disabled: busy,
        onSelect: () => {
          setDialog({ kind: "rename_project", project });
        },
      },
      trustAction(project),
      {
        label: fileManagerLabel(currentPlatform),
        separated: true,
        onSelect: () => void reveal(project),
      },
      {
        label: "Close project",
        separated: true,
        destructive: true,
        disabled: busy,
        onSelect: () => void close(project),
      },
    ];
  };

  useEffect(() => {
    if (projectActionsRef !== undefined) projectActionsRef.current = projectActions;
  });

  const locate = async (specification: SpecificationRow) => {
    try {
      const repaired = await locateSpecification(specification);
      if (repaired !== null) {
        cache.refresh(entityKeys.catalog);
        onSelectionChange({ kind: "specification", id: repaired.id });
      }
    } catch (error: unknown) {
      setFailure(`${specification.title} could not be located: ${describeFailure(error)}`);
    }
  };

  const changeDesignSystem = async (projectId: string, specificationId: string | null) => {
    try {
      await setDesignSystem(projectId, specificationId);
    } catch (error: unknown) {
      setFailure(`The design system could not be changed: ${describeFailure(error)}`);
    } finally {
      catalog.reload();
    }
  };

  /**
   * Use as design system / Stop using as design system (SPEC-024 D56). Use is offered only for a
   * specification whose documents are listed here and hold a design (D67), which is the selected
   * one; Stop using is offered on the design system itself. The core refuses one without designs.
   */
  const designSystemActions = (specification: SpecificationRow): MenuAction[] => {
    const project = presentation?.projects.find((candidate) => candidate.id === specification.project_id);
    if (project === undefined) {
      return [];
    }
    if (project.design_system === specification.id) {
      return [
        {
          label: "Stop using as design system",
          onSelect: () => void changeDesignSystem(project.id, null),
        },
      ];
    }
    const holdsDesigns =
      documents?.specificationId === specification.id &&
      documents.documents.kind === "loaded" &&
      documents.documents.entries.some((entry) => entry.kind === "Design");
    return holdsDesigns
      ? [
          {
            label: "Use as design system",
            onSelect: () => void changeDesignSystem(project.id, specification.id),
          },
        ]
      : [];
  };

  const specificationActions = (specification: SpecificationRow): MenuAction[] => [
    {
      label: "Rename…",
      onSelect: () => {
        setDialog({ kind: "rename_specification", specification });
      },
    },
    ...(specification.available
      ? designSystemActions(specification)
      : [{ label: "Locate…", onSelect: () => void locate(specification) }]),
  ];

  const saveOrder = (save: () => Promise<void>) => {
    save().catch((error: unknown) => {
      setFailure(`The order could not be saved: ${describeFailure(error)}`);
    });
  };

  /** The selected project row itself; Rename and Close act on it, not on a specification's project. */
  const selectedProjectRow =
    selection?.kind === "project"
      ? presentation?.projects.find((project) => project.id === selection.id)
      : undefined;

  /**
   * Add specification…, routed as the native app routes it: the selected project (or the one of the
   * selected specification), asking for its locations first when it has none, else the first project
   * that has locations. Unavailable while no project has locations.
   */
  const canStartCreation = canAddSpecification(presentation);
  const startCreation = useCallback(() => {
    const target = selectedProject ?? presentation?.projects.find((project) => project.roots.length > 0);
    if (!canStartCreation || target === undefined) {
      return;
    }
    setDialog(
      target.roots.length === 0
        ? { kind: "locations", project: target }
        : { kind: "new_specification", projectId: target.id },
    );
  }, [canStartCreation, presentation, selectedProject]);

  const sortSubmenu = <Sort extends string>(
    options: readonly { sort: Sort; label: string }[],
    current: Sort | undefined,
    save: (sort: Sort) => Promise<void>,
  ): MenuItemAction[] =>
    options.map((option) => ({
      label: option.label,
      checked: current === option.sort,
      disabled: catalog.preferences === null,
      onSelect: () => {
        saveOrder(() => save(option.sort));
      },
    }));

  /** The Projects menu in the native order and grouping (`WorkbenchView.swift`, `CatalogSortMenus.swift`). */
  const projectsMenu: MenuAction[] = [
    {
      label: "Sort projects",
      disabled: catalog.preferences === null,
      submenu: sortSubmenu(projectSortOptions, sort?.projects, catalog.saveProjectSort),
    },
    {
      label: "Sort specifications",
      disabled: catalog.preferences === null,
      submenu: sortSubmenu(specificationSortOptions, sort?.specifications, catalog.saveSpecificationSort),
    },
    {
      label: "Specification archive…",
      separated: true,
      disabled: presentation === null,
      onSelect: () => {
        setDialog({ kind: "archive" });
      },
    },
    {
      label: "Add specification…",
      separated: true,
      shortcut: addSpecificationShortcut,
      disabled: !canStartCreation,
      onSelect: startCreation,
    },
    ...(selectedProject === undefined ? [] : importActions(selectedProject)),
    ...(selectedProjectRow === undefined
      ? []
      : [
          {
            label: "Rename…",
            separated: true,
            shortcut: renameShortcut,
            disabled: busyProjects.has(selectedProjectRow.id),
            onSelect: () => {
              setDialog({ kind: "rename_project", project: selectedProjectRow });
            },
          },
          {
            label: "Close project",
            destructive: true,
            shortcut: closeShortcut,
            disabled: busyProjects.has(selectedProjectRow.id),
            onSelect: () => void close(selectedProjectRow),
          },
        ]),
    ...(selectedProject === undefined
      ? []
      : [
          {
            label: "Refresh project",
            separated: true,
            shortcut: refreshShortcut,
            disabled: busyProjects.has(selectedProject.id),
            onSelect: () => void refresh(selectedProject),
          },
          ...moveActions(selectedProject),
        ]),
  ];

  // Collapse all / expand all act on the projects of the tree; with every one collapsed the menu entry expands.
  const projectIds = presentation?.projects.map((project) => project.id) ?? [];
  const allCollapsed = projectIds.length > 0 && projectIds.every((id) => projects.collapsed.has(id));

  const viewActions: MenuAction[] = (["projects", "files"] as const).map((choice) => ({
    label: navigatorViewLabels[choice],
    checked: view === choice,
    onSelect: () => {
      setView(choice);
    },
  }));
  const headingMenu: MenuAction[] = [
    ...viewActions,
    {
      label: allCollapsed ? "Expand all projects" : "Collapse all projects",
      separated: true,
      disabled: projectIds.length === 0 || searching,
      onSelect: () => {
        setRevealed(new Set());
        projects.setAllCollapsed(projectIds, !allCollapsed);
      },
    },
    ...projectsMenu,
  ];

  const showSearch = useCallback(() => {
    setSearchVisible(true);
    // Focus after the row renders, and again on each activation.
    requestAnimationFrame(() => searchRef.current?.focus());
  }, []);

  const closeSearch = () => {
    setQuery("");
    setSearchVisible(false);
  };

  // The keymap (Ctrl+Shift+O, Ctrl+Shift+F, Ctrl+R; Cmd on macOS) and the host menu run these.
  // A command that cannot act now is not registered, so the palette does not offer it.
  const projectToChange =
    ready && selectedProjectRow !== undefined && !busyProjects.has(selectedProjectRow.id)
      ? selectedProjectRow
      : undefined;
  const projectToRefresh = ready ? selectedProject : undefined;
  useAppCommand(
    "add_project",
    () => {
      setDialog({ kind: "add" });
    },
    ready,
  );
  useAppCommand("search_projects", showSearch, ready);
  useAppCommand(
    "refresh_project",
    () => {
      if (projectToRefresh !== undefined) void refresh(projectToRefresh);
    },
    projectToRefresh !== undefined,
  );
  useAppCommand("add_specification", startCreation, ready && canStartCreation);
  useAppCommand("show_repositories", openSelectedRepository, gitAvailable && repositoryDock.enabled);
  useAppCommand(
    "rename_project",
    () => {
      if (projectToChange !== undefined) setDialog({ kind: "rename_project", project: projectToChange });
    },
    projectToChange !== undefined,
  );
  useAppCommand(
    "close_project",
    () => {
      if (projectToChange !== undefined) void close(projectToChange);
    },
    projectToChange !== undefined,
  );

  const isExpanded = useCallback(
    (node: TreeNode) => {
      switch (node.row.kind) {
        case "section":
          return true;
        case "project":
          return searching || projectExpanded(node.row.project.id);
        case "specification":
          return expandedSpecifications.has(node.row.specification.id);
        case "document_folder":
          return openFolders.get(node.row.specificationId)?.has(node.row.folder.path) === true;
        default:
          return false;
      }
    },
    [searching, projectExpanded, expandedSpecifications, openFolders],
  );

  const added = (result: AddProjectResult) => {
    setDialog(null);
    setProjectExpanded(result.project_id, true);
    catalog.reload();
    onSelectionChange({ kind: "project", id: result.project_id });
  };

  // A worktree opened from the Git dialog is a new project: show it, select its first chosen
  // specification (as the native app does) or ask which specifications to show.
  const worktreeOpened = ({ result, paths, chooseVisibility }: OpenedWorktree) => {
    const opened = result.catalog.projects.find((project) => project.id === result.project_id);
    const chosen = chooseVisibility ? undefined : firstChosenSpecification(opened, paths);
    setProjectExpanded(result.project_id, true);
    catalog.reload();
    onSelectionChange(
      chosen === undefined
        ? { kind: "project", id: result.project_id }
        : { kind: "specification", id: chosen.id },
    );
    setDialog(chooseVisibility && opened !== undefined ? { kind: "visibility", project: opened } : null);
    closeRepository();
    repositories.refresh(result.project_id);
    if (repositoryProject !== undefined) {
      repositories.refresh(repositoryProject.id);
    }
  };

  // The projects inside a deleted worktree closed with it; leave a selection that vanished.
  const worktreeDeleted = (remaining: CatalogSnapshot) => {
    if (
      selectedProject !== undefined &&
      repositoryProject !== undefined &&
      !remaining.projects.some((project) => project.id === selectedProject.id)
    ) {
      onSelectionChange({ kind: "project", id: repositoryProject.id });
    }
    catalog.reload();
  };

  const hasEntries =
    presentation !== null && (presentation.projects.length > 0 || presentation.standalone_specs.length > 0);

  let content;
  if (feed.kind === "no_host") {
    content = <p className="sidebar-placeholder">Running without the desktop host</p>;
  } else if (presentation === null && catalog.catalogFailure !== null) {
    content = (
      <div className="sidebar-empty">
        <span className="sidebar-empty-icon">
          <Icon name="warning" size={28} />
        </span>
        <p className="sidebar-empty-title">Projects unavailable</p>
        <InlineNotice>{catalog.catalogFailure}</InlineNotice>
        <Button onClick={catalog.reload}>Try again</Button>
      </div>
    );
  } else if (presentation === null) {
    content = <p className="sidebar-placeholder">Loading projects…</p>;
  } else if (!hasEntries && searching) {
    content = (
      <div className="sidebar-empty">
        <span className="sidebar-empty-icon">
          <Icon name="search" size={28} />
        </span>
        <p className="sidebar-empty-title">No matches</p>
        <p className="sidebar-empty-text">No matching projects or specifications.</p>
        <Button size="small" onClick={closeSearch}>
          Clear search
        </Button>
      </div>
    );
  } else if (!hasEntries) {
    content = (
      <div className="sidebar-empty">
        <span className="sidebar-empty-icon">
          <Icon name="project" size={32} />
        </span>
        <p className="sidebar-empty-title">No projects</p>
        <p className="sidebar-empty-text">Add a project folder or open a specification to begin.</p>
        <Button
          variant="prominent"
          onClick={() => {
            setDialog({ kind: "add" });
          }}
        >
          Add project…
        </Button>
        <p className="sidebar-empty-hint">{addProjectShortcut}</p>
      </div>
    );
  } else {
    content = (
      <CatalogTree
        nodes={nodes}
        selection={selection}
        onSelect={onSelectionChange}
        isExpanded={isExpanded}
        onExpandedChange={(node, isNowExpanded) => {
          switch (node.row.kind) {
            case "project":
              if (!searching) setProjectExpanded(node.row.project.id, isNowExpanded);
              break;
            case "specification": {
              const id = node.row.specification.id;
              setExpandedSpecifications((current) => toggled(current, id, isNowExpanded));
              break;
            }
            case "document_folder":
              setFolderOpen(node.row.specificationId, node.row.folder.path, isNowExpanded);
              break;
            default:
              break;
          }
        }}
        onShowAll={(projectId, all) => {
          setExpandedLists((current) => toggled(current, projectId, all));
        }}
        projectActions={projectActions}
        specificationActions={specificationActions}
        busyProjects={busyProjects}
        {...(canReorder && !moving
          ? {
              onMoveProject: (projectId: string, gap: number) => {
                const project = presentation.projects.find((candidate) => candidate.id === projectId);
                if (project !== undefined) {
                  void moveProject(project, gap);
                }
              },
            }
          : {})}
        projectBadge={(project) => (needsRecovery.projects.has(project.id) ? <RecoveryBadge /> : null)}
        projectBadgeLabel={(project) => {
          const snapshot = repositories.entries.get(project.id)?.snapshot;
          const parts = [
            snapshot === null || snapshot === undefined ? null : worktreeLabel(snapshot),
            needsRecovery.projects.has(project.id) ? "Needs recovery" : null,
          ].filter((part): part is string => part !== null);
          return parts.length === 0 ? null : parts.join(", ");
        }}
        specificationBadge={(specification) => {
          const asking = sidebarJoinCount(joinRequests.pending, specification.id, activeSpecification);
          const recovery = needsRecovery.specifications.has(specification.id);
          return recovery || asking !== null ? (
            <>
              {recovery && <RecoveryBadge />}
              {asking !== null && <JoinRequestDot count={asking} />}
            </>
          ) : null;
        }}
        specificationBadgeLabel={(specification) => {
          const asking = sidebarJoinCount(joinRequests.pending, specification.id, activeSpecification);
          const parts = [
            needsRecovery.specifications.has(specification.id) ? "Needs recovery" : null,
            asking === null ? null : joinDotLabel(asking),
          ].filter((part): part is string => part !== null);
          return parts.length === 0 ? null : parts.join(", ");
        }}
        specificationMarks={(specification) => marks.marks.get(specification.id)}
      />
    );
  }

  return (
    <nav className="sidebar projects-sidebar" aria-label="Navigator">
      <div className="sidebar-header">
        <span className="sidebar-heading">
          <MenuButton
            label={navigatorViewLabels[view]}
            icon={
              <>
                <span>{navigatorViewLabels[view]}</span>
                <Icon name="menu" size={12} />
              </>
            }
            variant="toolbar"
            actions={headingMenu}
            open={menuOpen}
            onOpenChange={setMenuOpen}
            align="start"
          />
        </span>
        <IconButton
          variant="toolbar"
          size="small"
          label="Search projects and specifications"
          shortcut={searchShortcut}
          icon={<Icon name="search" size={15} />}
          disabled={!ready}
          aria-pressed={searchVisible}
          onClick={searchVisible ? closeSearch : showSearch}
        />
        <IconButton
          variant="toolbar"
          size="small"
          label="Add project…"
          shortcut={addProjectShortcut}
          icon={<Icon name="add" size={15} />}
          disabled={!ready}
          onClick={() => {
            setDialog({ kind: "add" });
          }}
        />
        {headerTrailing}
      </div>
      {searchVisible && (
        <div className="sidebar-search-row">
          <div className="search-field">
            <span className="search-field-icon" aria-hidden="true">
              <Icon name="search" size={12} />
            </span>
            <input
              ref={searchRef}
              type="search"
              className="search-field-input"
              placeholder="Search projects and specifications"
              aria-label="Search projects and specifications"
              autoComplete="off"
              spellCheck={false}
              value={query}
              onChange={(event) => {
                setQuery(event.target.value);
              }}
              onKeyDown={(event) => {
                if (event.key === "Escape") {
                  event.preventDefault();
                  closeSearch();
                }
              }}
            />
            <button
              type="button"
              className="search-field-clear"
              aria-label="Clear and close search"
              title="Clear and close search"
              onClick={closeSearch}
            >
              <Icon name="clear" size={13} filled />
            </button>
          </div>
        </div>
      )}
      {failure !== null && (
        <InlineNotice
          onDismiss={() => {
            setFailure(null);
          }}
        >
          {failure}
        </InlineNotice>
      )}
      {catalog.preferencesFailure !== null && <InlineNotice>{catalog.preferencesFailure}</InlineNotice>}
      {marks.failure !== null && (
        <InlineNotice>Specification states could not be read: {marks.failure}</InlineNotice>
      )}
      {documents?.documents.kind === "failed" && (
        <InlineNotice>
          The files of the shown specification could not be listed: {documents.documents.message}
        </InlineNotice>
      )}
      {presentation !== null && catalog.catalogFailure !== null && (
        <InlineNotice>
          {searching ? "Search failed" : "Projects could not be updated"}: {catalog.catalogFailure}
        </InlineNotice>
      )}
      {(feed.kind === "ended" || feed.kind === "failed") && (
        <InlineNotice severity="warning">Changes on disk are no longer followed: {feed.message}</InlineNotice>
      )}
      <div className="sidebar-content">
        <HomeSidebarRow
          selected={selection === null}
          onSelect={() => {
            onSelectionChange(null);
          }}
        />
        {content}
      </div>
      {(footerTrailing !== undefined ||
        (selectedProject !== undefined && selectedRepository !== undefined)) && (
        <div className="sidebar-footer">
          <LinkedCheckoutFooter specificationId={activeSpecification} />
          {selectedProject !== undefined && selectedRepository !== undefined && (
            <RepositoryFooter
              project={selectedProject}
              entry={selectedRepository}
              disabled={!repositoryDock.enabled}
              open={repositoryDock.visible && repositoryProjectId === selectedProject.id}
              buttonRef={repositoryButton}
              onOpen={toggleRepository}
            />
          )}
          {footerTrailing !== undefined && <span className="sidebar-footer-trailing">{footerTrailing}</span>}
        </div>
      )}
      {dialog?.kind === "add" && (
        <AddProjectDialog
          onAdded={added}
          onCatalogMayHaveChanged={catalog.reload}
          onClose={() => {
            setDialog(null);
          }}
        />
      )}
      {dialog?.kind === "rename_project" && (
        <RenameDialog
          title="Rename project"
          initialName={dialog.project.label}
          rename={(name) => renameProject(dialog.project.id, name, dialog.project.catalog_generation)}
          onRenamed={() => {
            setDialog(null);
            catalog.reload();
          }}
          onClose={() => {
            setDialog(null);
          }}
        />
      )}
      {dialog?.kind === "rename_specification" && (
        <RenameDialog
          title="Rename specification"
          initialName={dialog.specification.title}
          rename={(name) => renameSpecification(dialog.specification.id, name)}
          onRenamed={() => {
            setDialog(null);
            catalog.reload();
          }}
          onClose={() => {
            setDialog(null);
          }}
        />
      )}
      {dialog?.kind === "locations" && (
        <SpecificationLocationsDialog
          project={dialog.project}
          onSaved={() => {
            setDialog(null);
            catalog.reload();
          }}
          onCatalogMayHaveChanged={catalog.reload}
          onClose={() => {
            setDialog(null);
          }}
        />
      )}
      {dialog?.kind === "import" && importProject !== undefined && (
        <PluginImportDialog
          project={importProject}
          importer={dialog.importer}
          initialId={dialog.initialId}
          onClose={() => {
            setDialog(null);
          }}
          onImported={(specification) => {
            setDialog(null);
            setProjectExpanded(dialog.projectId, true);
            catalog.reload();
            onSelectionChange({
              kind: "document",
              specificationId: specification.id,
              path: dialog.importer.file,
            });
          }}
        />
      )}
      {dialog?.kind === "new_specification" && presentation !== null && (
        <NewSpecificationDialog
          projects={presentation.projects.filter((project) => project.roots.length > 0)}
          initialProjectId={dialog.projectId}
          onCreated={(specification) => {
            setDialog(null);
            if (specification.project_id !== null) {
              setProjectExpanded(specification.project_id, true);
            }
            catalog.reload();
            onSelectionChange({ kind: "specification", id: specification.id });
          }}
          onClose={() => {
            setDialog(null);
          }}
        />
      )}
      {dialog?.kind === "visibility" && sort !== undefined && (
        <VisibleSpecificationsDialog
          project={dialog.project}
          sort={sort}
          onSaved={() => {
            setDialog(null);
            catalog.reload();
          }}
          onClose={() => {
            setDialog(null);
          }}
        />
      )}
      {repositoryProject !== undefined &&
        repositoryDock.host !== null &&
        createPortal(
          <RepositoryPanel
            key={repositoryProject.id}
            ref={repositoryPanel}
            focusReturn={repositoryButton}
            visible={repositoryDock.visible}
            moveControl={repositoryDock.moveControl}
            project={repositoryProject}
            entry={
              repositories.entries.get(repositoryProject.id) ?? {
                snapshot: undefined,
                loading: false,
                failure: null,
              }
            }
            onRefresh={refreshOpenRepository}
            onCatalogChanged={catalog.reload}
            onWorktreeOpened={worktreeOpened}
            onWorktreeDeleted={worktreeDeleted}
            onClose={closeRepository}
          />,
          repositoryDock.host,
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
