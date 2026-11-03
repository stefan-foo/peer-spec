import type { ReactElement } from "react";

import type { PluginViewer } from "../../generated/bindings";
import { PluginViewerFrame } from "../reader/PluginViewerFrame";
import type { PreviewSide } from "./extensionPreviewModel";

/**
 * The preview of a file an extension draws (SPEC-035 T14): the extension's own viewer for the
 * before and after of the change side by side, or the one side an added or deleted file has. Each
 * viewer runs in review mode: it is given that side's text, cannot save or edit anything and gets
 * answers to its requests only from that side of the proposal.
 */
export function ExtensionPreview({
  proposalId,
  specificationId,
  viewer,
  sides,
}: {
  proposalId: string;
  specificationId: string;
  viewer: PluginViewer;
  sides: readonly PreviewSide[];
}): ReactElement {
  return (
    <div className="extension-preview">
      {sides.map(({ side, label, document }) => (
        <div key={side} className="extension-preview-pane">
          {sides.length > 1 && <span className="extension-preview-label">{label}</span>}
          <PluginViewerFrame
            specificationId={specificationId}
            viewer={viewer}
            title={`${viewer.plugin_name}: ${label.toLowerCase()} of ${document.path}`}
            document={document}
            review={{ proposalId, side }}
          />
        </div>
      ))}
    </div>
  );
}
