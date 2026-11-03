import { useEffect, useState } from "react";

import { useSettingsRevision } from "../../app/useSettingsChanged";
import type { PluginViewer, ProposalFile, ReviewSide, ReviewViewers } from "../../generated/bindings";
import { reviewViewers } from "../../ipc/plugins";
import type { ViewerDocument } from "../reader/pluginViewerMessages";

/** One side of a changed file as an extension's viewer is given it. */
export interface PreviewSide {
  side: ReviewSide;
  label: "Before" | "After";
  document: ViewerDocument;
}

/**
 * The extension viewer that draws the changed file at `path`, `null` when no enabled extension
 * does or the core has not answered. The core lists only files its extension can preview.
 */
export function previewViewer(viewers: ReviewViewers | null, path: string): PluginViewer | null {
  return viewers?.files.find((file) => file.relative_path === path)?.viewer ?? null;
}

/**
 * The sides of `file` a viewer draws, before first: the sides the change has, that is, the ones
 * the core sent a text and a revision for. An added file has no before and a deleted file no after.
 */
export function previewSides(file: ProposalFile): PreviewSide[] {
  const sides: PreviewSide[] = [];
  if (file.before_source !== null && file.before_revision !== null) {
    sides.push({
      side: "before",
      label: "Before",
      document: { path: file.relative_path, source: file.before_source, revision: file.before_revision },
    });
  }
  if (file.after_source !== null && file.after_revision !== null) {
    sides.push({
      side: "after",
      label: "After",
      document: { path: file.relative_path, source: file.after_source, revision: file.after_revision },
    });
  }
  return sides;
}

/**
 * The files of proposal `proposalId` that an extension's viewer can draw (`review_viewers`), read
 * once and again when the extensions change; `null` until read, and also when the read failed,
 * which leaves the text views as the only ones. A proposal's recorded sides never change.
 */
export function useReviewViewers(proposalId: string): ReviewViewers | null {
  const settingsRevision = useSettingsRevision("Plugins");
  const [read, setRead] = useState<{ proposalId: string; viewers: ReviewViewers } | null>(null);
  useEffect(() => {
    let active = true;
    reviewViewers(proposalId).then(
      (viewers) => {
        if (active) setRead({ proposalId, viewers });
      },
      () => {
        if (active) setRead(null);
      },
    );
    return () => {
      active = false;
    };
  }, [proposalId, settingsRevision]);
  return read?.proposalId === proposalId ? read.viewers : null;
}
