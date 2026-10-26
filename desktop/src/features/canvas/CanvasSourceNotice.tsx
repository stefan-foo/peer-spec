import { InlineNotice } from "../../components";
import { canvasProblemText } from "./CanvasSurface";
import { useCanvasDocument } from "./useCanvasDocument";

/**
 * Above a canvas's source: why the canvas cannot be shown, with the parse error's position
 * (SPEC-024 REQ-231.4); nothing for a canvas that parses. Reads only.
 */
export function CanvasSourceNotice({
  specificationId,
  path,
  revision,
}: {
  specificationId: string;
  path: string;
  revision: string;
}) {
  const reading = useCanvasDocument(specificationId, path, revision);
  if (reading.kind !== "loaded" || !("Invalid" in reading.canvas.content)) {
    return null;
  }
  return (
    <InlineNotice severity="warning" title="This canvas can’t be shown">
      {canvasProblemText(reading.canvas.content.Invalid)}
    </InlineNotice>
  );
}
