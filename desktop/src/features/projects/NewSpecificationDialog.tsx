import { useEffect, useId, useState } from "react";

import { Button, Icon, InlineNotice, ModalDialog, PopUpButton } from "../../components";
import type { CreationPlan, ProjectRow, SpecificationRow } from "../../generated/bindings";
import { describeFailure } from "../../ipc/host";
import { createSpecification, previewCreation } from "../../ipc/projects";
import { RecoveryBlockerList } from "../recovery/RecoveryBlockerList";

/** How long typing pauses before the core plans the destination. */
const PREVIEW_DELAY_MS = 150;

interface NewSpecificationDialogProps {
  /** The projects with at least one specification location. */
  projects: readonly ProjectRow[];
  initialProjectId: string;
  onCreated: (specification: SpecificationRow) => void;
  onClose: () => void;
}

type Preview =
  | { kind: "idle" }
  | { kind: "checking" }
  | { kind: "planned"; plan: CreationPlan }
  | { kind: "failed"; message: string };

/**
 * Add specification (the native sheet): the project and one of its locations, a title and the
 * folder name. The core plans the exact destination and the parent folders it would create
 * (`preview_creation`) while the folder name is typed; Create works only from a current plan and
 * is the one action that writes. A failed creation shows its reason and plans again.
 */
export function NewSpecificationDialog({
  projects,
  initialProjectId,
  onCreated,
  onClose,
}: NewSpecificationDialogProps) {
  const [projectId, setProjectId] = useState(initialProjectId);
  const project = projects.find((candidate) => candidate.id === projectId) ?? projects[0];
  const [root, setRoot] = useState(project?.roots[0] ?? "");
  const [title, setTitle] = useState("");
  const [folder, setFolder] = useState("");
  const [replans, setReplans] = useState(0);
  const [creating, setCreating] = useState(false);
  const [failure, setFailure] = useState<string | null>(null);
  const folderId = useId();
  const resolvedProject = project?.id ?? "";

  // The preview belongs to the inputs it was requested for; any other input shows "checking"
  // until its own answer arrives, so an old plan can never be created.
  const [answer, setAnswer] = useState<{ inputs: string; result: Preview } | null>(null);
  const inputs = JSON.stringify([resolvedProject, root, folder, replans]);
  const planned = resolvedProject !== "" && root !== "" && folder.trim() !== "";
  const preview: Preview = !planned
    ? { kind: "idle" }
    : answer?.inputs === inputs
      ? answer.result
      : { kind: "checking" };

  useEffect(() => {
    if (!planned) {
      return;
    }
    let current = true;
    const answerWith = (result: Preview) => {
      if (current) {
        setAnswer({ inputs, result });
      }
    };
    const timer = setTimeout(() => {
      previewCreation(resolvedProject, root, folder).then(
        (plan) => {
          answerWith({ kind: "planned", plan });
        },
        (error: unknown) => {
          answerWith({ kind: "failed", message: describeFailure(error) });
        },
      );
    }, PREVIEW_DELAY_MS);
    return () => {
      current = false;
      clearTimeout(timer);
    };
  }, [planned, inputs, resolvedProject, root, folder]);

  if (project === undefined) {
    return null;
  }

  const create = async () => {
    if (preview.kind !== "planned" || creating || title.trim() === "") {
      return;
    }
    setCreating(true);
    setFailure(null);
    try {
      onCreated(await createSpecification(project.id, root, title, folder, preview.plan.plan_id));
    } catch (error: unknown) {
      setFailure(describeFailure(error));
      setReplans((count) => count + 1);
    } finally {
      setCreating(false);
    }
  };

  const chooseProject = (id: string) => {
    const next = projects.find((candidate) => candidate.id === id);
    setProjectId(id);
    if (next !== undefined && !next.roots.includes(root)) {
      setRoot(next.roots[0] ?? "");
    }
  };

  const canCreate = preview.kind === "planned" && !creating && title.trim() !== "";

  return (
    <ModalDialog title="Add specification" onCancel={onClose} busy={creating} className="add-project-dialog">
      <form
        className="dialog-form"
        onSubmit={(event) => {
          event.preventDefault();
          void create();
        }}
      >
        <div className="dialog-field">
          <span>Project</span>
          <PopUpButton
            label="Project"
            value={project.id}
            options={projects.map((candidate) => ({ value: candidate.id, label: candidate.label }))}
            disabled={creating}
            onChange={chooseProject}
          />
        </div>
        <div className="dialog-field">
          <span>Location</span>
          <PopUpButton
            label="Location"
            value={root}
            options={project.roots.map((candidate) => ({ value: candidate, label: candidate }))}
            disabled={creating}
            onChange={setRoot}
          />
        </div>
        <label className="dialog-field">
          <span>Title</span>
          <input
            type="text"
            autoComplete="off"
            value={title}
            disabled={creating}
            autoFocus
            onChange={(event) => {
              setTitle(event.target.value);
              setFailure(null);
            }}
          />
        </label>
        <div className="dialog-field">
          <label htmlFor={folderId}>Folder name</label>
          <input
            id={folderId}
            type="text"
            autoComplete="off"
            value={folder}
            spellCheck={false}
            disabled={creating}
            onChange={(event) => {
              setFolder(event.target.value);
              setFailure(null);
            }}
          />
        </div>
        <section className="destination-preview" aria-label="Destination preview" aria-live="polite">
          {preview.kind === "idle" && (
            <p className="destination-hint">Enter a folder name to see the exact destination.</p>
          )}
          {preview.kind === "checking" && <p className="destination-hint">Checking destination…</p>}
          {preview.kind === "failed" && <InlineNotice>{preview.message}</InlineNotice>}
          {preview.kind === "planned" && (
            <>
              <span className="destination-heading">Destination</span>
              <span className="destination-path">{preview.plan.destination}</span>
              {preview.plan.parents_to_create.length > 0 && (
                <>
                  <span className="destination-heading">Parent folders to create</span>
                  <ul className="destination-parents">
                    {preview.plan.parents_to_create.map((path) => (
                      <li key={path}>
                        <Icon name="project" size={12} />
                        <span className="destination-path">{path}</span>
                      </li>
                    ))}
                  </ul>
                </>
              )}
            </>
          )}
        </section>
        {failure !== null && <InlineNotice>{failure}</InlineNotice>}
        <RecoveryBlockerList placement={{ kind: "project", id: project.id }} />
        <div className="dialog-actions">
          <Button disabled={creating} onClick={onClose}>
            Cancel
          </Button>
          <Button variant="prominent" submit disabled={!canCreate}>
            Create
          </Button>
        </div>
      </form>
    </ModalDialog>
  );
}
