import { useEffect, useLayoutEffect, useRef, useState } from "react";

import { useSettingsRevision } from "../../app/useSettingsChanged";
import { Button, InlineNotice, LoadingStatus, ModalDialog, PopUpButton } from "../../components";
import type {
  PluginImporter,
  PluginImportDestination,
  ProjectRow,
  SpecificationRow,
} from "../../generated/bindings";
import { describeFailure, hasHost } from "../../ipc/host";
import {
  importPluginDocument,
  pluginImporters,
  pluginImportSource,
  pluginViewerUrl,
  savePluginResource,
} from "../../ipc/plugins";
import { previewCreation } from "../../ipc/projects";
import { useResolvedTheme } from "../../theme/useResolvedTheme";
import { isViewerReady, isViewerResource, type ViewerResource } from "../reader/pluginViewerMessages";

/** Listing commands never starts a viewer or reads project files. */
export function usePluginImporters(onFailure: (message: string) => void): PluginImporter[] {
  const revision = useSettingsRevision("Plugins");
  const [actions, setActions] = useState<PluginImporter[]>([]);
  useEffect(() => {
    if (!hasHost()) return;
    let active = true;
    pluginImporters().then(
      (entries) => {
        if (active) setActions(entries);
      },
      (error: unknown) => {
        if (!active) return;
        setActions([]);
        onFailure(describeFailure(error));
      },
    );
    return () => {
      active = false;
    };
  }, [onFailure, revision]);
  return actions;
}

/** Match the original menu choice against the live catalog without replacing an open frame
 * when a refresh returns an identical grant. The core checks it again before disclosure and write. */
export function currentImportProject(
  projects: readonly ProjectRow[],
  importers: readonly PluginImporter[],
  projectId: string,
  importer: PluginImporter,
): ProjectRow | undefined {
  if (
    !importers.some(
      (entry) =>
        entry.plugin_id === importer.plugin_id &&
        entry.checksum === importer.checksum &&
        entry.private_installation === importer.private_installation &&
        entry.file === importer.file &&
        entry.entry === importer.entry &&
        entry.private_state === importer.private_state &&
        entry.label === importer.label &&
        entry.plugin_name === importer.plugin_name,
    )
  )
    return undefined;
  return projects.find(
    (project) => project.id === projectId && project.trust === "Trusted" && project.roots.length > 0,
  );
}

interface Props {
  project: ProjectRow;
  importer: PluginImporter;
  initialId: string | null;
  onClose: () => void;
  onImported: (specification: SpecificationRow) => void;
}

interface Target {
  title: string;
  path: string;
  destination:
    Extract<PluginImportDestination, { kind: "New" }> | { kind: "Existing"; specification_id: string };
}

/** The destination includes the revision that produced the page's input. */
interface Preview {
  source: string;
  summary: string;
  files: ViewerResource[];
  destination: PluginImportDestination;
}

const maxBytes = 2 * 1024 * 1024;

// Match the core's resource claim on the exact source, including escaped opening quotes.
function referencesFile(source: string, digest: string): boolean {
  const quoted = JSON.stringify(digest);
  for (let at = source.indexOf(quoted); at !== -1; at = source.indexOf(quoted, at + quoted.length)) {
    let start = at;
    while (start > 0 && source[start - 1] === "\\") start--;
    if ((at - start) % 2 === 0) return true;
  }
  return false;
}

function readPreview(
  data: unknown,
  destination: PluginImportDestination,
  allowFiles: boolean,
): Preview | null {
  if (typeof data !== "object" || data === null || !("source" in data) || !("summary" in data)) return null;
  const { source, summary } = data;
  if (
    typeof summary !== "string" ||
    !summary.trim() ||
    summary.length > 512 ||
    typeof source !== "string" ||
    source.length > maxBytes ||
    new TextEncoder().encode(source).length > maxBytes
  )
    return null;
  try {
    const parsed: unknown = JSON.parse(source);
    if (parsed === null || typeof parsed !== "object" || Array.isArray(parsed)) return null;
    const files = "files" in data ? data.files : undefined;
    if (files === undefined) return { source, summary, destination, files: [] };
    if (
      !Array.isArray(files) ||
      (!allowFiles && files.length > 0) ||
      files.length > 64 ||
      !files.every(isViewerResource)
    )
      return null;
    const distinct = new Map<string, ViewerResource>();
    let total = 0;
    for (const file of files) {
      total += file.bytes.size;
      if (total > 128 * 1024 * 1024 || !referencesFile(source, file.digest)) return null;
      distinct.set(file.digest, { digest: file.digest, bytes: file.bytes });
    }
    return { source, summary, destination, files: [...distinct.values()] };
  } catch {
    return null;
  }
}

/** Each ready signal starts a fresh, authorized exchange. A reloaded iframe may still have
 * the same contentWindow. Its old reads and previews must not reach the new page. */
function ImportPage({
  projectId,
  importer,
  target,
  onPreview,
  onCancel,
}: {
  projectId: string;
  importer: PluginImporter;
  target: Target;
  onPreview: (value: Preview | null) => void;
  onCancel: (() => void) | null;
}) {
  const frame = useRef<HTMLIFrameElement>(null);
  const appearance = useResolvedTheme();
  const current = useRef({ appearance, onCancel });
  const [error, setError] = useState<string | null>(null);
  const [loading, setLoading] = useState(true);
  useLayoutEffect(() => {
    current.current = { appearance, onCancel };
  }, [appearance, onCancel]);

  useLayoutEffect(() => {
    let session: string | null = null;
    let destination: PluginImportDestination | null = null;
    const timer = setTimeout(() => {
      setLoading(false);
      setError(`${importer.plugin_name} did not start. Go back and try again.`);
    }, 15_000);

    const initialize = async (sender: Window) => {
      clearTimeout(timer);
      const token = crypto.randomUUID();
      session = token;
      destination = null;
      onPreview(null);
      setError(null);
      setLoading(true);
      const choice = target.destination;
      try {
        const document = await pluginImportSource(
          projectId,
          importer,
          choice.kind === "Existing" ? choice.specification_id : null,
        );
        if (session !== token || frame.current?.contentWindow !== sender) return;
        if (choice.kind === "Existing") {
          if (
            document === null ||
            document.specification_id !== choice.specification_id ||
            document.relative_path !== importer.file ||
            document.viewer?.plugin_id !== importer.plugin_id ||
            document.viewer.checksum !== importer.checksum ||
            document.viewer.private_installation !== importer.private_installation ||
            !document.revision
          ) {
            throw new Error(
              `Choose a folder that contains ${importer.file} for this extension or create a new folder.`,
            );
          }
          destination = { ...choice, revision: document.revision };
        } else {
          if (document !== null) throw new Error("The destination changed. Go back and choose it again.");
          destination = choice;
        }
        sender.postMessage(
          {
            type: "peer-spec/import",
            version: 1,
            appearance: current.current.appearance,
            title: target.title,
            source: document === null ? null : document.source,
            maxBytes,
            session: token,
          },
          "*",
        );
      } catch (reason: unknown) {
        if (session !== token) return;
        destination = null;
        setError(describeFailure(reason));
      } finally {
        if (session === token) setLoading(false);
      }
    };

    const receive = (event: MessageEvent<unknown>) => {
      const sender = frame.current?.contentWindow;
      if (sender == null || event.source !== sender) return;
      const data = event.data;
      if (isViewerReady(data)) {
        void initialize(sender);
        return;
      }
      if (
        session === null ||
        destination === null ||
        typeof data !== "object" ||
        data === null ||
        !("session" in data) ||
        data.session !== session ||
        !("type" in data)
      )
        return;
      if (data.type === "peer-spec/import-cancel") {
        current.current.onCancel?.();
        return;
      }
      if (data.type !== "peer-spec/import-preview") return;
      const result: unknown = "result" in data ? data.result : undefined;
      const preview = readPreview(result, destination, importer.private_state);
      onPreview(preview);
      setError(
        result !== null && preview === null
          ? "The extension returned an invalid document. Try fewer files or contact its author."
          : null,
      );
    };
    window.addEventListener("message", receive);
    return () => {
      session = null;
      clearTimeout(timer);
      window.removeEventListener("message", receive);
    };
  }, [projectId, target, importer, onPreview]);

  return (
    <>
      {loading && <LoadingStatus>Preparing import…</LoadingStatus>}
      {error !== null && <InlineNotice>{error}</InlineNotice>}
      <iframe
        ref={frame}
        aria-label={importer.plugin_name}
        src={pluginViewerUrl(importer)}
        sandbox="allow-scripts"
        referrerPolicy="no-referrer"
      />
    </>
  );
}

/** Choose a local folder first. Review retains the exact destination and document together,
 * even when the page reloads or withdraws a subsequent preview. */
export function PluginImportDialog({ project, importer, initialId, onClose, onImported }: Props) {
  const existing = project.specifications.filter((row) => row.available && row.project_id === project.id);
  const [id, setId] = useState(existing.some((row) => row.id === initialId) ? (initialId ?? "") : "");
  const [root, setRoot] = useState(
    project.roots.find((path) => !path.startsWith(".")) ?? project.roots[0] ?? "",
  );
  const [folder, setFolder] = useState("");
  const [target, setTarget] = useState<Target | null>(null);
  const [preview, setPreview] = useState<Preview | null>(null);
  const [review, setReview] = useState<Preview | null>(null);
  const [committed, setCommitted] = useState<SpecificationRow | null>(null);
  const [seenInCatalog, setSeenInCatalog] = useState(false);
  const [busy, setBusy] = useState(false);
  const [failure, setFailure] = useState<string | null>(null);
  const form = useRef<HTMLDivElement>(null);
  const selected = existing.find((row) => row.id === id);
  const canStart = id === "" ? project.roots.includes(root) && folder.trim() !== "" : selected !== undefined;

  // A catalog update can move a folder while the sheet is open. Drop any pending read,
  // document or review instead of reusing it for a different destination.
  const lostSelection = id !== "" && (!selected || (target !== null && selected.path !== target.path));
  const lostRoot =
    id === "" &&
    project.roots.length > 0 &&
    (!project.roots.includes(root) ||
      (target?.destination.kind === "New" && target.destination.root !== root));
  // A newly published folder can appear in the catalog while its files are still
  // copying. Absence means removal only after the catalog has shown that folder.
  const listed = committed && project.specifications.find((row) => row.id === committed.id);
  if (listed && !seenInCatalog) setSeenInCatalog(true);
  const moved =
    lostSelection ||
    lostRoot ||
    (committed !== null && (listed ? !listed.available || listed.path !== committed.path : seenInCatalog));
  const destinationLost = useRef(false);
  useLayoutEffect(() => {
    destinationLost.current = moved;
    return () => {
      destinationLost.current = true;
    };
  }, [moved]);
  if (moved && !committed && !(busy && review)) {
    setTarget(null);
    setPreview(null);
    setReview(null);
    setId("");
    setRoot(project.roots[0] ?? "");
    setFailure("That destination is no longer available. Choose another folder.");
  }

  useLayoutEffect(() => {
    if (review) form.current?.querySelector<HTMLElement>(".import-summary")?.focus();
    else if (target) form.current?.querySelector("iframe")?.focus();
    else (form.current?.querySelector("input") ?? form.current?.querySelector("select"))?.focus();
  }, [target, review]);

  const start = async () => {
    if (busy || !canStart) return;
    setFailure(null);
    if (selected) {
      setTarget({
        title: selected.title,
        path: selected.path,
        destination: { kind: "Existing", specification_id: selected.id },
      });
      return;
    }
    setBusy(true);
    try {
      const plan = await previewCreation(project.id, root, folder.trim());
      setTarget({
        title: folder.trim(),
        path: plan.destination,
        destination: { kind: "New", root, folder: folder.trim(), plan_id: plan.plan_id },
      });
    } catch (error: unknown) {
      setFailure(describeFailure(error));
    } finally {
      setBusy(false);
    }
  };

  const save = async () => {
    if (!review || busy || moved) return;
    setBusy(true);
    setFailure(null);
    let row = committed;
    // The dialog can close or lose its destination during any await below.
    const requireDestination = () => {
      if (destinationLost.current) throw new Error("The destination has changed.");
    };
    try {
      // The journal publishes one document. A private file failure must never cause
      // a retry to create another folder or append the reviewed material again.
      if (!row) {
        for (const file of review.files) {
          requireDestination();
          const hash = await crypto.subtle.digest("SHA-256", await file.bytes.arrayBuffer());
          const digest = Array.from(new Uint8Array(hash), (byte) => byte.toString(16).padStart(2, "0")).join(
            "",
          );
          if (digest !== file.digest)
            throw new Error("One of the files does not match the reviewed document.");
        }
        requireDestination();
        row = await importPluginDocument({
          project_id: project.id,
          importer,
          destination: review.destination,
          source: review.source,
        });
      }
      requireDestination();
      if (review.files.length) {
        setCommitted(row);
        const doc = await pluginImportSource(project.id, importer, row.id);
        if (
          !doc ||
          doc.source !== review.source ||
          !doc.viewer?.private_state ||
          doc.viewer.checksum !== importer.checksum ||
          doc.viewer.private_installation !== importer.private_installation ||
          doc.viewer.plugin_id !== importer.plugin_id ||
          doc.specification_id !== row.id ||
          doc.relative_path !== importer.file
        ) {
          throw new Error("The document or its local file permissions changed.");
        }
        const identity = {
          specification_id: row.id,
          plugin_id: importer.plugin_id,
          path: importer.file,
          revision: doc.revision,
          checksum: importer.checksum,
          ...(importer.private_installation ? { private_installation: importer.private_installation } : {}),
        };
        for (const file of review.files) {
          requireDestination();
          await savePluginResource(identity, file.digest, file.bytes);
        }
      }
      requireDestination();
      onImported(row);
    } catch (error: unknown) {
      setFailure(describeFailure(error));
      setBusy(false);
    }
  };

  const close = () => {
    if (committed && !moved) onImported(committed);
    else onClose();
  };

  const back = () => {
    setFailure(null);
    if (review !== null) setReview(null);
    else {
      setTarget(null);
      setPreview(null);
    }
  };

  return (
    <ModalDialog
      title={review ? "Review import" : importer.label}
      onCancel={close}
      busy={busy}
      className={target !== null && !review ? "import-dialog" : "import-destination"}
    >
      <div
        className="dialog-form"
        ref={form}
        onKeyDownCapture={(event) => {
          if (event.key === "Enter" && event.repeat) event.preventDefault();
        }}
      >
        <div className="dialog-subtitle">
          <span className="dialog-subtitle-text" title={target?.path ?? project.path}>
            {project.label}
            {target ? ` / ${target.title}` : ""} · {importer.plugin_name}
          </span>
        </div>
        {target === null ? (
          <>
            {existing.length > 0 && (
              <div className="dialog-field">
                <span>Destination</span>
                <PopUpButton
                  label="Destination"
                  value={id}
                  disabled={busy}
                  onChange={(value) => {
                    setFailure(null);
                    setId(value);
                  }}
                  options={[
                    { value: "", label: "New folder" },
                    ...existing.map((row) => ({ value: row.id, label: row.relative_path })),
                  ]}
                />
              </div>
            )}
            {id === "" ? (
              <>
                <div className="dialog-field">
                  <span>Location</span>
                  {project.roots.length > 1 ? (
                    <PopUpButton
                      label="Location"
                      value={root}
                      disabled={busy}
                      onChange={(value) => {
                        setFailure(null);
                        setRoot(value);
                      }}
                      options={project.roots.map((path) => ({ value: path, label: path }))}
                    />
                  ) : (
                    <span>{root}</span>
                  )}
                </div>
                <label className="dialog-field">
                  <span>Folder name</span>
                  <input
                    autoFocus
                    autoComplete="off"
                    disabled={busy}
                    value={folder}
                    onChange={(event) => {
                      setFolder(event.target.value);
                      setFailure(null);
                    }}
                    onKeyDown={(event) => {
                      if (
                        event.key === "Enter" &&
                        !event.defaultPrevented &&
                        !event.nativeEvent.isComposing
                      ) {
                        event.preventDefault();
                        void start();
                      }
                    }}
                  />
                </label>
              </>
            ) : (
              <span>
                {importer.plugin_name} will read {importer.file} in this folder to prepare your update.
              </span>
            )}
          </>
        ) : (
          <div className="import-page" hidden={review !== null}>
            <ImportPage
              projectId={project.id}
              importer={importer}
              target={target}
              onPreview={setPreview}
              onCancel={review || busy ? null : onClose}
            />
          </div>
        )}
        {review !== null && target !== null && (
          <>
            <div className="import-summary" tabIndex={-1}>
              {review.summary}
            </div>
            <div className="import-path">
              {review.destination.kind === "New" ? "Create" : "Update"} {importer.file} in {target.path}
            </div>
            <span>
              Anyone with access to this folder can read the imported content. Your original files stay where
              they are.
            </span>
            {review.files.length > 0 && (
              <span>
                PeerSpec keeps {review.files.length} {review.files.length === 1 ? "file" : "files"} on this
                device only (
                {(review.files.reduce((sum, file) => sum + file.bytes.size, 0) / (1024 * 1024)).toFixed(1)}{" "}
                MiB). These copies are available to this extension for this document.
              </span>
            )}
            <details className="import-output">
              <summary>Inspect document</summary>
              <textarea readOnly aria-label="Document to import" value={review.source} />
            </details>
          </>
        )}
        {failure !== null && (
          <InlineNotice
            title={
              committed ? "Document imported. Some local files were not saved." : "Import did not finish"
            }
          >
            {committed && moved
              ? "The destination is no longer available. Close this import and reopen the project to locate the document."
              : failure}
          </InlineNotice>
        )}
        <div className="dialog-actions">
          {target !== null && !committed && (
            <Button onClick={back} disabled={busy}>
              Back
            </Button>
          )}
          <Button onClick={close} disabled={busy}>
            {committed ? (moved ? "Close" : "Open document") : "Cancel"}
          </Button>
          {target === null ? (
            <Button
              key="continue"
              variant="prominent"
              onClick={() => void start()}
              disabled={busy || !canStart}
            >
              Continue
            </Button>
          ) : review === null ? (
            <Button
              key="review"
              variant="prominent"
              onClick={() => {
                setReview(preview);
              }}
              disabled={!preview}
            >
              Review import
            </Button>
          ) : (
            <Button key="import" variant="prominent" onClick={() => void save()} disabled={busy || moved}>
              {committed ? (busy ? "Copying files…" : "Retry local files") : "Import"}
            </Button>
          )}
        </div>
      </div>
    </ModalDialog>
  );
}
