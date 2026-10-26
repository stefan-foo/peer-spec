import { useEffect, useState } from "react";

import { Button, InfoButton, InlineNotice, ModalDialog, SearchField } from "../../components";
import type { CatalogSort, ProjectRow } from "../../generated/bindings";
import { catalogView } from "../../ipc/catalog";
import { describeFailure } from "../../ipc/host";
import { projectSpecificationSelections, saveProjectSpecificationSelection } from "../../ipc/projects";
import { filterSpecificationChoices } from "../repositories/repositoryModel";

interface VisibleSpecificationsDialogProps {
  project: ProjectRow;
  /** The displayed catalog order, so the complete list has the order of the sidebar. */
  sort: CatalogSort;
  onSaved: () => void;
  onClose: () => void;
}

/** One specification the dialog can show or hide, by project-relative path. */
interface Choice {
  path: string;
  title: string;
  available: boolean;
}

type Draft =
  | { kind: "loading" }
  | { kind: "failed"; message: string }
  | { kind: "ready"; choices: Choice[]; showAll: boolean; selected: ReadonlySet<string> };

/**
 * Visible specifications (the native sheet): which of a project's specifications the sidebar
 * shows. All specifications is the default and also shows specifications found later; otherwise
 * the chosen relative paths are saved, including paths that are missing for now, so a choice
 * survives a branch change. Hidden specifications keep their source, drafts and history.
 */
export function VisibleSpecificationsDialog({
  project,
  sort,
  onSaved,
  onClose,
}: VisibleSpecificationsDialogProps) {
  const [draft, setDraft] = useState<Draft>({ kind: "loading" });
  const [saving, setSaving] = useState(false);
  const [failure, setFailure] = useState<string | null>(null);
  const [query, setQuery] = useState("");

  useEffect(() => {
    let current = true;
    // The sidebar presentation omits hidden specifications, so the complete catalog lists them.
    Promise.all([catalogView(sort, "", "Complete"), projectSpecificationSelections()]).then(
      ([presentation, selections]) => {
        if (!current) {
          return;
        }
        const discovered = presentation.projects.find((candidate) => candidate.id === project.id);
        const saved = selections.find((selection) => selection.project_id === project.id);
        // Recreated folders retain archived identities at the same path. Visibility belongs to
        // the path, so show one choice and prefer the current source's title and availability.
        const choicesByPath = new Map<string, Choice>();
        for (const specification of discovered?.specifications ?? []) {
          const prior = choicesByPath.get(specification.relative_path);
          if (prior === undefined || (specification.available && !prior.available)) {
            choicesByPath.set(specification.relative_path, {
              path: specification.relative_path,
              title: specification.title,
              available: specification.available,
            });
          }
        }
        const choices = [...choicesByPath.values()];
        // Saved paths that nothing matches now stay listed and selected, so they are not dropped.
        for (const path of saved?.relative_paths ?? []) {
          if (!choices.some((choice) => choice.path === path)) {
            choices.push({ path, title: path, available: false });
          }
        }
        setDraft({
          kind: "ready",
          choices,
          showAll: saved === undefined,
          selected: new Set(saved?.relative_paths ?? choices.map((choice) => choice.path)),
        });
      },
      (error: unknown) => {
        if (current) {
          setDraft({ kind: "failed", message: describeFailure(error) });
        }
      },
    );
    return () => {
      current = false;
    };
  }, [project.id, sort]);

  const save = async () => {
    if (draft.kind !== "ready") {
      return;
    }
    setSaving(true);
    setFailure(null);
    try {
      await saveProjectSpecificationSelection(
        project.id,
        draft.showAll
          ? null
          : draft.choices.filter((choice) => draft.selected.has(choice.path)).map((choice) => choice.path),
      );
      onSaved();
    } catch (error: unknown) {
      setFailure(describeFailure(error));
    } finally {
      setSaving(false);
    }
  };

  const shownChoices = draft.kind === "ready" ? filterSpecificationChoices(draft.choices, query) : [];

  return (
    <ModalDialog
      title="Visible specifications"
      onCancel={onClose}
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
          <span className="dialog-subtitle-text" title={project.path}>
            {project.label}
          </span>
          <InfoButton
            title="About visible specifications"
            details="Choose which specifications appear under this project in the navigator. Hidden specifications keep their source, drafts and history. Your choices use relative paths and stay saved when branches change. Use All specifications to include newly discovered ones too. Entries marked Source unavailable in this checkout appear in the navigator only when their specification files return, for example after switching to a branch that contains them. Selecting an entry does not restore its files."
          />
        </div>
        {draft.kind === "loading" && <p className="dialog-note">Loading specifications…</p>}
        {draft.kind === "failed" && <InlineNotice>{draft.message}</InlineNotice>}
        {draft.kind === "ready" && (
          <>
            <label className="dialog-check">
              <input
                type="checkbox"
                checked={draft.showAll}
                disabled={saving}
                onChange={(event) => {
                  setDraft({ ...draft, showAll: event.target.checked });
                }}
              />
              <span>All specifications</span>
            </label>
            {draft.choices.length > 0 && (
              <SearchField label="Find specification" query={query} onQueryChange={setQuery} />
            )}
            <ul className="visibility-list" aria-label="Specifications">
              {shownChoices.map((choice) => (
                <li key={choice.path}>
                  <label className="dialog-check">
                    <input
                      type="checkbox"
                      checked={draft.showAll || draft.selected.has(choice.path)}
                      disabled={draft.showAll || saving}
                      onChange={(event) => {
                        const selected = new Set(draft.selected);
                        if (event.target.checked) {
                          selected.add(choice.path);
                        } else {
                          selected.delete(choice.path);
                        }
                        setDraft({ ...draft, selected });
                      }}
                    />
                    <span className="visibility-name">
                      <span>{choice.title}</span>
                      {choice.title !== choice.path && (
                        <span className="tree-secondary" title={choice.path}>
                          {choice.path}
                        </span>
                      )}
                      {!choice.available && (
                        <span className="tree-secondary">Source unavailable in this checkout</span>
                      )}
                    </span>
                  </label>
                </li>
              ))}
              {draft.choices.length === 0 && <li className="location-empty">No specifications found.</li>}
              {draft.choices.length > 0 && shownChoices.length === 0 && (
                <li className="location-empty">No matching specifications.</li>
              )}
            </ul>
          </>
        )}
        {failure !== null && <InlineNotice>{failure}</InlineNotice>}
        <div className="dialog-actions">
          <Button disabled={saving} onClick={onClose}>
            Cancel
          </Button>
          <Button variant="prominent" submit disabled={saving || draft.kind !== "ready"}>
            Save
          </Button>
        </div>
      </form>
    </ModalDialog>
  );
}
