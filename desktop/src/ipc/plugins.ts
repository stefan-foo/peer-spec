import { convertFileSrc } from "@tauri-apps/api/core";

import type {
  InstalledPlugin,
  PluginPackagePreview,
  PluginViewer,
  ReviewSide,
  ReviewViewers,
  ViewerAsk,
  ViewerAskReceipt,
  ViewerAskRequest,
  ViewerEditReceipt,
  ViewerDraftRequest,
  Draft,
} from "../generated/bindings";
import { call } from "./host";

/**
 * `choose_plugin_package`: the system file dialog for an extension package; `null` when the person
 * cancels.
 */
export function choosePluginPackage(title: string): Promise<string | null> {
  return call("choose_plugin_package", { title });
}

/** `inspect_plugin_package`: what installing the package at `path` would do, read without installing. */
export function inspectPluginPackage(path: string): Promise<PluginPackagePreview> {
  return call("inspect_plugin_package", { path });
}

/**
 * `install_plugin`: installs the package at `path`; the core refuses it when its checksum is no
 * longer the one the person confirmed (`checksum` from the preview), or when a suffix it claims
 * belongs to another enabled extension.
 */
export function installPlugin(path: string, checksum: string): Promise<InstalledPlugin> {
  return call("install_plugin", { path, checksum });
}

/** `list_plugins`: the installed extensions. */
export function listPlugins(): Promise<InstalledPlugin[]> {
  return call("list_plugins", {});
}

/** `set_plugin_enabled`: turns an extension on or off. */
export function setPluginEnabled(pluginId: string, enabled: boolean): Promise<InstalledPlugin> {
  return call("set_plugin_enabled", { plugin_id: pluginId, enabled });
}

/** `uninstall_plugin`: removes an extension and its files. */
export function uninstallPlugin(pluginId: string): Promise<null> {
  return call("uninstall_plugin", { plugin_id: pluginId });
}

/**
 * `plugin_preferences`: the preferences the viewer of extension `pluginId` saved, as the text of a
 * JSON object; `null` when it saved none.
 */
export function pluginPreferences(pluginId: string): Promise<string | null> {
  return call("plugin_preferences", { plugin_id: pluginId });
}

/**
 * `save_plugin_preferences`: replaces the saved preferences of extension `pluginId` with
 * `preferences`, the text of a JSON object of at most 16 KiB; the core refuses anything else.
 */
export function savePluginPreferences(pluginId: string, preferences: string): Promise<null> {
  return call("save_plugin_preferences", { plugin_id: pluginId, preferences });
}

/**
 * `plugin_request`: asks the program of extension `pluginId` to answer `method` with `params` for
 * its viewer of `path` at `revision`. The core refuses a stale revision or a document that
 * extension no longer draws; the result is the program's JSON.
 */
export function pluginRequest(
  specificationId: string,
  pluginId: string,
  path: string,
  revision: string,
  method: string,
  params: unknown,
): Promise<unknown> {
  return call("plugin_request", {
    specification_id: specificationId,
    plugin_id: pluginId,
    path,
    revision,
    method,
    params,
  });
}

/** Reveals an opaque artifact resolved and checked by the installed viewer's program and core. */
export async function revealViewerArtifact(
  specificationId: string,
  pluginId: string,
  path: string,
  revision: string,
  artifactId: string,
): Promise<void> {
  await call("reveal_viewer_artifact", {
    specification_id: specificationId,
    plugin_id: pluginId,
    path,
    revision,
    artifact_id: artifactId,
  });
}

/**
 * `edit_from_viewer`: changes the document at `revision` as the person's own change that the
 * program of extension `pluginId` computes for `method` with `params`. The core writes it in local
 * history when the program says it changed the document; `change` names that entry.
 */
export function editFromViewer(
  specificationId: string,
  pluginId: string,
  path: string,
  revision: string,
  method: string,
  params: unknown,
): Promise<ViewerEditReceipt> {
  return call("edit_from_viewer", {
    specification_id: specificationId,
    plugin_id: pluginId,
    path,
    revision,
    method,
    params,
  });
}

/** `undo_edit_from_viewer`: undoes the person's own change `change` of the document at `path`. */
export async function undoEditFromViewer(
  specificationId: string,
  path: string,
  change: number,
): Promise<void> {
  await call("undo_edit_from_viewer", { specification_id: specificationId, path, change });
}

/**
 * `ask_from_viewer`: sends a viewer's request about a passage to your own agent in the background,
 * continuing the viewer's ongoing discussion of the document or starting one applied directly.
 * Idempotent by `request.submission_id`.
 */
export function askFromViewer(request: ViewerAskRequest, snapshotTarget?: string): Promise<ViewerAskReceipt> {
  return call("ask_from_viewer", { request, snapshot_target: snapshotTarget ?? null });
}

/** Opens an unsent own-agent draft with its original selection and private viewer context. */
export function startViewerDraft(request: ViewerDraftRequest): Promise<Draft> {
  return call("start_viewer_draft", { request });
}

/** `viewer_asks`: the open discussions the viewer of `pluginId` started on the document, newest first. */
export function viewerAsks(
  specificationId: string,
  relativePath: string,
  pluginId: string,
): Promise<ViewerAsk[]> {
  return call("viewer_asks", {
    specification_id: specificationId,
    relative_path: relativePath,
    plugin_id: pluginId,
  });
}

/**
 * `review_viewers`: the files of proposal `proposalId` that an extension's viewer can draw on the
 * review page, each with its entry kind and viewer. Reads the proposal's record, no file.
 */
export function reviewViewers(proposalId: string): Promise<ReviewViewers> {
  return call("review_viewers", { proposal_id: proposalId });
}

/**
 * `plugin_review_request`: asks the program of extension `pluginId` to answer `method` with
 * `params` for its viewer of the `side` of `path` in proposal `proposalId`. The core reads that
 * side's retained text and answers only the methods the extension names for previews; anything
 * else is refused.
 */
export function pluginReviewRequest(
  proposalId: string,
  pluginId: string,
  path: string,
  side: ReviewSide,
  method: string,
  params: unknown,
): Promise<unknown> {
  return call("plugin_review_request", {
    proposal_id: proposalId,
    plugin_id: pluginId,
    path,
    side,
    method,
    params,
  });
}

/**
 * The page of an extension's viewer, on the host's `peerspec-plugin` protocol. The runtime decides
 * the URL form, so it is not written here; each path segment is encoded.
 */
export function pluginViewerUrl(viewer: PluginViewer): string {
  const entry = viewer.entry.split("/").map(encodeURIComponent).join("/");
  return `${convertFileSrc("", "peerspec-plugin")}${encodeURIComponent(viewer.plugin_id)}/${entry}`;
}
