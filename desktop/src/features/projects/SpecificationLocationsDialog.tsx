import { useEffect, useId, useLayoutEffect, useRef, useState } from "react";

import { Button, Icon, IconButton, InfoButton, InlineNotice, ModalDialog } from "../../components";
import { useAnchoredOverlay } from "../../components/anchoredOverlay";
import type { ProjectRow } from "../../generated/bindings";
import { describeFailure, failureCode } from "../../ipc/host";
import {
  cancelOperation,
  completeProjectLocation,
  newOperationId,
  setProjectRoots,
} from "../../ipc/projects";
import { completionFor } from "./locationCompletion";

// Suggestions only. Save still goes through the core's normal validation and discovery.
const locationPresets = [
  { label: "Spec Kit", paths: ["specs"] },
  { label: "OpenSpec", paths: ["openspec/changes", "openspec/specs"] },
];

interface SpecificationLocationsDialogProps {
  project: ProjectRow;
  onSaved: () => void;
  /** Called after a cancelled save too: the core may have saved the locations before it stopped. */
  onCatalogMayHaveChanged: () => void;
  onClose: () => void;
}

interface LocationFieldProps {
  projectId: string;
  value: string;
  label: string;
  disabled: boolean;
  autoFocus: boolean;
  onChange: (value: string) => void;
  onFailure: (message: string | null) => void;
}

/**
 * A project-relative folder field. Tab asks the core to complete the typed folder: one match
 * completes it, several complete their shared prefix and then open as choices (arrows and Return
 * choose, Escape dismisses). Shift+Tab moves back as usual.
 */
function LocationField({
  projectId,
  value,
  label,
  disabled,
  autoFocus,
  onChange,
  onFailure,
}: LocationFieldProps) {
  const listId = useId();
  const [choices, setChoices] = useState<readonly string[]>([]);
  const [highlighted, setHighlighted] = useState(0);
  const open = choices.length > 0;
  const optionId = (index: number) => `${listId}-option-${String(index)}`;

  // The choices are a fixed popup under the field, as wide as the field, so the scrolling list of
  // locations cannot clip them.
  const field = useRef<HTMLSpanElement>(null);
  const popup = useRef<HTMLUListElement>(null);
  useLayoutEffect(() => {
    if (open && popup.current !== null && field.current !== null) {
      popup.current.style.width = `${String(field.current.offsetWidth)}px`;
    }
  }, [open]);
  useAnchoredOverlay(open, popup, field, "start", 2);

  const choose = (choice: string) => {
    setChoices([]);
    onChange(choice);
  };

  // The latest completion request; an edit, losing focus or removing the field makes an answer to
  // an earlier request stale, and it is dropped (the native field cancels the request instead).
  const request = useRef(0);
  useEffect(
    () => () => {
      request.current += 1;
    },
    [],
  );

  const complete = () => {
    onFailure(null);
    request.current += 1;
    const current = request.current;
    completeProjectLocation(projectId, value).then(
      (candidates) => {
        if (request.current !== current) {
          return;
        }
        const outcome = completionFor(value, candidates);
        if (outcome.kind === "complete") {
          onChange(outcome.value);
        } else if (outcome.kind === "choose") {
          setChoices(outcome.choices);
          setHighlighted(0);
        }
      },
      (error: unknown) => {
        if (request.current === current) {
          onFailure(describeFailure(error));
        }
      },
    );
  };

  return (
    <span ref={field} className="location-field">
      <input
        type="text"
        autoComplete="off"
        value={value}
        aria-label={label}
        placeholder="Relative location"
        spellCheck={false}
        disabled={disabled}
        autoFocus={autoFocus}
        role="combobox"
        aria-expanded={open}
        aria-controls={listId}
        aria-activedescendant={open ? optionId(highlighted) : undefined}
        aria-autocomplete="list"
        onChange={(event) => {
          request.current += 1;
          setChoices([]);
          onChange(event.target.value);
        }}
        onBlur={() => {
          request.current += 1;
          setChoices([]);
        }}
        onKeyDown={(event) => {
          // Tab completes only with the caret at the end of the text, anywhere else it moves focus
          // on, as in the native field. An empty field also moves on (the native one lists the
          // project's folders there), so Tab never traps the keyboard in a field with no match.
          const atEnd = event.currentTarget.selectionEnd === value.length;
          if (
            event.key === "Tab" &&
            !event.shiftKey &&
            value.trim() !== "" &&
            atEnd &&
            !event.nativeEvent.isComposing
          ) {
            event.preventDefault();
            if (open) {
              const choice = choices[highlighted];
              if (choice !== undefined) {
                choose(choice);
              }
            } else {
              complete();
            }
          } else if (open && (event.key === "ArrowDown" || event.key === "ArrowUp")) {
            event.preventDefault();
            const step = event.key === "ArrowDown" ? 1 : -1;
            setHighlighted((highlighted + step + choices.length) % choices.length);
          } else if (open && event.key === "Enter") {
            // Choosing must not submit the dialog.
            event.preventDefault();
            event.stopPropagation();
            const choice = choices[highlighted];
            if (choice !== undefined) {
              choose(choice);
            }
          } else if (open && event.key === "Escape") {
            event.preventDefault();
            event.stopPropagation();
            setChoices([]);
          }
        }}
      />
      {/* Mounted always, so the count is announced when the choices open. */}
      <span className="ps-visually-hidden" role="status">
        {open ? `${String(choices.length)} matching folders` : ""}
      </span>
      {open && (
        <ul ref={popup} id={listId} role="listbox" className="location-choices" aria-label="Matching folders">
          {choices.map((choice, index) => (
            <li
              key={choice}
              id={optionId(index)}
              role="option"
              aria-selected={index === highlighted}
              data-highlighted={index === highlighted}
              onMouseDown={(event) => {
                // Keep focus in the field so its blur does not close the list first.
                event.preventDefault();
                choose(choice);
              }}
            >
              {choice}
            </li>
          ))}
        </ul>
      )}
    </span>
  );
}

/**
 * Specification locations (the native sheet): the project-relative folders the core searches for
 * specifications. Save hands the whole list to the core, which validates it, saves it and scans
 * the locations; an empty list turns automatic discovery off. While saving, Cancel stops the
 * scan and keeps the draft.
 */
export function SpecificationLocationsDialog({
  project,
  onSaved,
  onCatalogMayHaveChanged,
  onClose,
}: SpecificationLocationsDialogProps) {
  // Rows keep a key of their own so editing or removing one never moves another's field state.
  const nextKey = useRef(project.roots.length);
  const [rows, setRows] = useState(() => project.roots.map((value, key) => ({ key, value })));
  const [failure, setFailure] = useState<string | null>(null);
  const [operationId, setOperationId] = useState<string | null>(null);
  const saving = operationId !== null;
  const valid = rows.every((row) => row.value.trim() !== "");

  const save = async () => {
    if (!valid || saving) {
      return;
    }
    const id = newOperationId();
    setOperationId(id);
    setFailure(null);
    try {
      await setProjectRoots(
        id,
        project.id,
        rows.map((row) => row.value),
      );
      onSaved();
    } catch (error: unknown) {
      onCatalogMayHaveChanged();
      if (failureCode(error) !== "cancelled") {
        setFailure(describeFailure(error));
      }
    } finally {
      setOperationId(null);
    }
  };

  const cancel = () => {
    if (operationId === null) {
      onClose();
      return;
    }
    cancelOperation(operationId).catch((error: unknown) => {
      setFailure(`The scan could not be cancelled: ${describeFailure(error)}`);
    });
  };

  return (
    <ModalDialog
      title="Specification locations"
      onCancel={cancel}
      busy={saving}
      className="add-project-dialog"
    >
      <form
        className="dialog-form"
        onSubmit={(event) => {
          event.preventDefault();
          void save();
        }}
      >
        <div className="dialog-subtitle">
          <span className="dialog-subtitle-text">{project.label}</span>
          <InfoButton
            title="About specification locations"
            details="PeerSpec searches these folders, relative to the project folder, for specifications. Press Tab to complete a folder name, then Tab again to continue into it. With several matches, use the arrow keys and Return to choose, or Escape to dismiss. Existing catalog entries remain visible if a scan fails. Without any location, automatic discovery is off."
          />
        </div>
        <ul className="location-list" aria-label="Specification locations">
          {rows.map((row, index) => (
            <li key={row.key} className="location-row">
              <LocationField
                projectId={project.id}
                value={row.value}
                label={`Location ${String(index + 1)}`}
                disabled={saving}
                autoFocus={row.value === ""}
                onChange={(value) => {
                  setRows((current) =>
                    current.map((existing) => (existing.key === row.key ? { ...existing, value } : existing)),
                  );
                }}
                onFailure={setFailure}
              />
              <IconButton
                size="small"
                label={row.value === "" ? "Remove location" : `Remove ${row.value}`}
                icon={<Icon name="remove" size={12} />}
                disabled={saving}
                onClick={() => {
                  setRows((current) => current.filter((existing) => existing.key !== row.key));
                }}
              />
            </li>
          ))}
        </ul>
        <div className="location-actions">
          <Button
            size="small"
            disabled={saving}
            onClick={() => {
              const key = nextKey.current++;
              setRows((current) => [...current, { key, value: "" }]);
            }}
          >
            <Icon name="add" size={12} /> Add location
          </Button>
          {locationPresets.map(({ label, paths }) => {
            const missing = paths.filter((path) => !rows.some((row) => row.value === path));
            return (
              <Button
                key={label}
                size="small"
                title={paths.join(", ")}
                disabled={saving || missing.length === 0}
                onClick={() => {
                  const additions = missing.map((value) => ({ key: nextKey.current++, value }));
                  setRows((current) => [...current, ...additions]);
                }}
              >
                <Icon name="add" size={12} /> {label}
              </Button>
            );
          })}
        </div>
        {failure !== null && <InlineNotice>{failure}</InlineNotice>}
        <div className="dialog-actions">
          <span className="dialog-status" role="status">
            {saving ? "Scanning locations…" : ""}
          </span>
          <Button onClick={cancel}>Cancel</Button>
          <Button variant="prominent" submit disabled={saving || !valid}>
            Save
          </Button>
        </div>
      </form>
    </ModalDialog>
  );
}
