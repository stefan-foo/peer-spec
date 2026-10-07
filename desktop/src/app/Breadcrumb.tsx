import { Icon, type IconName } from "../components";
import type { SelectedEntry } from "../features/projects/ProjectSidebar";
import type { CatalogSelection } from "../features/projects/treeModel";

interface Segment {
  key: string;
  icon: IconName;
  label: string;
  /** The full path, as the tooltip. */
  detail: string;
  selection: CatalogSelection;
}

function segmentsOf(selected: SelectedEntry | null): Segment[] {
  if (selected === null) {
    return [];
  }
  if (selected.kind === "project") {
    const { project } = selected;
    return [
      {
        key: "project",
        icon: "project",
        label: project.label,
        detail: project.path,
        selection: { kind: "project", id: project.id },
      },
    ];
  }
  const { specification, project } = selected;
  const specificationSegment: Segment = {
    key: "specification",
    icon: "file",
    label: specification.title,
    detail: specification.path,
    selection: { kind: "specification", id: specification.id },
  };
  const segments: Segment[] =
    project === null
      ? [specificationSegment]
      : [
          {
            key: "project",
            icon: "project",
            label: project.label,
            detail: project.path,
            selection: { kind: "project", id: project.id },
          },
          specificationSegment,
        ];
  if (selected.document !== undefined) {
    segments.push({
      key: "document",
      icon: "document",
      label: selected.document.title,
      detail: selected.document.relative_path,
      selection: {
        kind: "document",
        specificationId: specification.id,
        path: selected.document.relative_path,
      },
    });
  }
  return segments;
}

/**
 * The location in the title bar: repository › specification (› document with the reader), each
 * with its icon, the last one in the primary color. Unlike the native app, whose breadcrumb is
 * display only, each segment selects its entry in the sidebar (desktop/DESIGN.md, improvements).
 */
export function Breadcrumb({
  selected,
  onSelect,
}: {
  selected: SelectedEntry | null;
  onSelect: (selection: CatalogSelection) => void;
}) {
  const segments = segmentsOf(selected);
  if (segments.length === 0) {
    return null;
  }
  return (
    <nav className="breadcrumb" aria-label="Location">
      <span className="breadcrumb-divider" aria-hidden="true" />
      <ol className="breadcrumb-list">
        {segments.map((segment, index) => {
          const last = index === segments.length - 1;
          return (
            <li key={segment.key} className="breadcrumb-item" data-current={last}>
              {index > 0 && (
                <span className="breadcrumb-separator" aria-hidden="true">
                  <Icon name="breadcrumbSeparator" size={9} />
                </span>
              )}
              <button
                type="button"
                className="breadcrumb-segment"
                title={segment.detail}
                aria-current={last ? "location" : undefined}
                onClick={() => {
                  onSelect(segment.selection);
                }}
              >
                <Icon name={segment.icon} size={14} />
                <span className="breadcrumb-label">{segment.label}</span>
              </button>
            </li>
          );
        })}
      </ol>
    </nav>
  );
}
