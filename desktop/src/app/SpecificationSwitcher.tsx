import { specificationLabel } from "../features/projects/specificationLabel";
import { type ReactNode, useCallback, useMemo, useRef, useState } from "react";

import { Icon, type MenuAction, MenuPopup, useTooltip } from "../components";
import type { ProjectRow, SpecificationMarks, SpecificationRow } from "../generated/bindings";
import { activityTime } from "../features/discussions/discussionModel";
import { markDescription } from "../features/projects/specificationMarks";
import { SpecificationMarkView } from "../features/projects/SpecificationMarkView";
import { commandShortcutLabel, isAppCommandAvailable, runAppCommand, useAppCommand } from "./appCommands";

const switchShortcut = commandShortcutLabel("switch_specification");

/** A specification of another project the switcher offers under "Recent in other projects". */
export interface RecentSpecification {
  specificationId: string;
  title: string;
  /** The label of the specification's project; `null` for an opened (standalone) specification. */
  projectLabel: string | null;
}

const noRecent: readonly RecentSpecification[] = [];

interface SpecificationSwitcherProps {
  /** The specification the window shows. */
  specification: SpecificationRow;
  /** Its project, whose specifications the switcher lists; `null` for an opened (standalone) specification. */
  project: ProjectRow | null;
  /** Recently shown specifications of other projects, most recent first; none are listed when empty. */
  recent?: readonly RecentSpecification[];
  /**
   * The state marks of a listed specification, drawn at the end of its row as the navigator draws
   * them; `undefined` for no mark. Without it the rows show names only.
   */
  marks?: (specification: SpecificationRow) => SpecificationMarks | undefined;
  onSelectSpecification: (specificationId: string) => void;
  onShowProject: (projectId: string) => void;
}

function markTrailing(marks: SpecificationMarks | undefined): { trailing?: ReactNode } {
  return marks === undefined ? {} : { trailing: <SpecificationMarkView marks={marks} /> };
}

/**
 * The second line of a listed specification (prototype switcher rows): when it last had activity
 * and what its mark counts say, for example "2h · 1 discussion has changes to review". `undefined`
 * when the core reported neither.
 */
export function specificationSubline(
  specification: SpecificationRow,
  marks: SpecificationMarks | undefined,
  now: Date,
): string | undefined {
  const parts = [
    activityTime(specification.last_activity_at, now)?.text,
    marks === undefined ? undefined : markDescription(marks),
  ].filter((part): part is string => part !== undefined && part !== "");
  return parts.length === 0 ? undefined : parts.join(" · ");
}

function matches(text: string, needle: string): boolean {
  return text.toLowerCase().includes(needle);
}

/**
 * The title bar's breadcrumb for a shown specification, `project › specification`, whose
 * specification part opens the switcher (Ctrl+P): a filter field, the project's specifications in
 * the catalog's order with the shown one checked and a second line of activity and marks, recent
 * specifications of other projects under section headers, and the
 * project's actions. The actions run the navigator's own commands (Add specification…, Refresh
 * project) and Open project page, so the navigator stays the one owner of project behavior. The
 * specification name ends in an ellipsis when the bar is short; the project label keeps its room
 * and opens the project's page.
 */
export function SpecificationSwitcher({
  specification,
  project,
  recent = noRecent,
  marks,
  onSelectSpecification,
  onShowProject,
}: SpecificationSwitcherProps) {
  const [open, setOpen] = useState(false);
  const [query, setQuery] = useState("");
  const buttonRef = useRef<HTMLButtonElement>(null);
  const show = useCallback(() => {
    setOpen(true);
  }, []);
  const close = useCallback(() => {
    setOpen(false);
    setQuery("");
  }, []);
  useAppCommand("switch_specification", show);
  const tooltip = useTooltip(buttonRef, { label: "Switch specification", shortcut: switchShortcut });

  const needle = query.trim().toLowerCase();
  const actions = useMemo(
    () =>
      switcherActions({
        specification,
        project,
        recent,
        marks,
        needle,
        now: new Date(),
        onSelectSpecification,
        onShowProject,
      }),
    // The relative times are read when the menu opens or the filter changes, not on a clock.
    [specification, project, recent, marks, needle, onSelectSpecification, onShowProject],
  );

  return (
    <span className="titlebar-crumb">
      {project !== null && (
        <>
          <button
            type="button"
            className="titlebar-crumb-project"
            title={project.path}
            onClick={() => {
              onShowProject(project.id);
            }}
          >
            <span className="titlebar-crumb-project-name">{project.label}</span>
          </button>
          <Icon name="breadcrumbSeparator" size={12} />
        </>
      )}
      <button
        ref={buttonRef}
        type="button"
        className="titlebar-crumb-specification"
        aria-haspopup="menu"
        aria-expanded={open}
        aria-describedby={tooltip.describedBy}
        onClick={() => {
          if (open) close();
          else show();
        }}
        onKeyDown={(event) => {
          if (event.key === "ArrowDown" || event.key === "ArrowUp") {
            event.preventDefault();
            show();
          }
        }}
      >
        <span className="titlebar-crumb-name">{specificationLabel(specification)}</span>
        <Icon name="menu" size={10} />
      </button>
      {tooltip.bubble}
      {open && (
        <MenuPopup
          label="Switch specification"
          actions={actions}
          filter={{
            label: "Filter specifications",
            placeholder: "Switch specification…",
            shortcut: switchShortcut,
            query,
            onQueryChange: setQuery,
          }}
          anchor={buttonRef}
          align="start"
          onDismiss={close}
          onCloseAll={() => {
            close();
            buttonRef.current?.focus();
          }}
        />
      )}
    </span>
  );
}

interface SwitcherActionsInput extends Pick<SpecificationSwitcherProps, "specification" | "project"> {
  marks: SpecificationSwitcherProps["marks"] | undefined;
  recent: readonly RecentSpecification[];
  /** The filter, lowercased and trimmed. */
  needle: string;
  now: Date;
  onSelectSpecification: (specificationId: string) => void;
  onShowProject: (projectId: string) => void;
}

/** The menu entries: the project's specifications, recent ones of other projects, then the project's actions. */
function switcherActions({
  specification,
  project,
  recent,
  marks,
  needle,
  now,
  onSelectSpecification,
  onShowProject,
}: SwitcherActionsInput): MenuAction[] {
  const projectSpecifications = project === null ? [specification] : project.specifications;
  const listed: MenuAction[] = projectSpecifications
    .filter((candidate) => matches(specificationLabel(candidate), needle))
    .map((candidate) => {
      const candidateMarks = marks?.(candidate);
      const subline = specificationSubline(candidate, candidateMarks, now);
      return {
        id: `specification:${candidate.id}`,
        label: specificationLabel(candidate),
        ...(subline === undefined ? {} : { description: subline }),
        ...markTrailing(candidateMarks),
        checked: candidate.id === specification.id,
        onSelect: () => {
          onSelectSpecification(candidate.id);
        },
      };
    });
  const others: MenuAction[] = recent
    .filter((entry) => entry.specificationId !== specification.id && matches(entry.title, needle))
    .map((entry) => ({
      id: `recent:${entry.specificationId}`,
      label: entry.title,
      // The project is the quiet second line, as under the project's own specifications: a long
      // project label ends in an ellipsis there instead of taking the room of the title.
      ...(entry.projectLabel === null ? {} : { description: entry.projectLabel }),
      onSelect: () => {
        onSelectSpecification(entry.specificationId);
      },
    }));

  const entries: MenuAction[] = [];
  if (listed.length > 0) {
    entries.push(
      ...(project === null
        ? listed
        : [{ id: "heading:project", kind: "header" as const, label: project.label }, ...listed]),
    );
  }
  if (others.length > 0) {
    entries.push(
      {
        id: "heading:recent",
        kind: "header",
        label: "Recent in other projects",
        ...(entries.length > 0 ? { separated: true } : {}),
      },
      ...others,
    );
  }
  if (entries.length === 0) {
    entries.push({
      id: "none",
      label: "No matching specifications",
      disabled: true,
      onSelect: () => undefined,
    });
  }

  const projectActions: MenuAction[] = [];
  if (project !== null) {
    projectActions.push({
      id: "project:open",
      label: "Open project page",
      onSelect: () => {
        onShowProject(project.id);
      },
    });
  }
  projectActions.push({
    id: "project:add-specification",
    label: "Add specification…",
    shortcut: commandShortcutLabel("add_specification"),
    disabled: !isAppCommandAvailable("add_specification"),
    onSelect: () => {
      runAppCommand("add_specification");
    },
  });
  if (project !== null) {
    projectActions.push({
      id: "project:refresh",
      label: "Refresh project",
      shortcut: commandShortcutLabel("refresh_project"),
      disabled: !isAppCommandAvailable("refresh_project"),
      onSelect: () => {
        runAppCommand("refresh_project");
      },
    });
  }
  const [first, ...rest] = projectActions;
  return [...entries, ...(first === undefined ? [] : [{ ...first, separated: true }, ...rest])];
}
