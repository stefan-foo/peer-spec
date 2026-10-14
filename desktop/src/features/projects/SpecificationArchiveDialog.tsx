import { Button, Icon, ModalDialog } from "../../components";
import type { SpecificationRow } from "../../generated/bindings";

interface SpecificationArchiveDialogProps {
  /** The core's archive (`CatalogPresentation.archived`): specifications no longer at their folders. */
  archived: readonly SpecificationRow[];
  onOpen: (specification: SpecificationRow) => void;
  onClose: () => void;
}

/**
 * Retained local records of specifications whose source folder is unavailable, apart from the
 * current tree (the native Specification Archive sheet). Opening one selects its retained
 * history; nothing is restored on disk.
 */
export function SpecificationArchiveDialog({ archived, onOpen, onClose }: SpecificationArchiveDialogProps) {
  return (
    <ModalDialog
      title="Specification archive"
      onCancel={onClose}
      dismissOnOutsidePress
      className="archive-dialog"
    >
      <p className="dialog-note">
        These specifications are no longer available at their recorded folders. Saved discussions and captured
        history remain on this computer. Source files are not restored automatically.
      </p>
      {archived.length === 0 ? (
        <p className="empty-state">No archived specifications</p>
      ) : (
        <ul className="archive-list" aria-label="Archived specifications">
          {archived.map((specification) => (
            <li key={specification.id}>
              <button
                type="button"
                className="archive-entry"
                title={`Open retained history for ${specification.title}`}
                onClick={() => {
                  onOpen(specification);
                }}
              >
                <Icon name="archive" size={14} />
                <span className="archive-entry-text">
                  <span className="archive-entry-title">{specification.title}</span>
                  <span className="archive-entry-path">{specification.path}</span>
                </span>
                <span className="archive-entry-chevron" aria-hidden="true">
                  <Icon name="disclosure" size={10} />
                </span>
              </button>
            </li>
          ))}
        </ul>
      )}
      <div className="dialog-actions">
        <Button variant="prominent" onClick={onClose} autoFocus>
          Done
        </Button>
      </div>
    </ModalDialog>
  );
}
