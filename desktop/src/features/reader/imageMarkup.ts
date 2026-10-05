import rendererProtocol from "../../../../renderer/protocol.json";

const { asset } = rendererProtocol.references;

function escapeAttribute(value: string): string {
  return value
    .replaceAll("&", "&amp;")
    .replaceAll('"', "&quot;")
    .replaceAll("<", "&lt;")
    .replaceAll(">", "&gt;");
}

/**
 * Renderer markup that shows one specification image as a document of its own: the image
 * reference the core puts in rendered documents (`renderer/protocol.json`, `references.asset`),
 * which the renderer maps to the asset protocol. `revision` is the image's content digest from the
 * core, so an image that changed on disk is refused and shown as unavailable.
 */
export function imageMarkup(specificationId: string, path: string, revision: string, title: string): string {
  const attributes = [
    [asset.attribute, path],
    [asset.specificationAttribute, specificationId],
    [asset.revisionAttribute, revision],
    ["alt", title],
  ]
    .map(([name, value]) => `${name ?? ""}="${escapeAttribute(value ?? "")}"`)
    .join(" ");
  return `<p><img ${attributes}></p>`;
}
