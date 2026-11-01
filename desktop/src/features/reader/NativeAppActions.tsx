import { Button } from "../../components";
import type { DocumentEntry, SpecificationRow } from "../../generated/bindings";
import { currentPlatform, fileManagerLabel } from "../../theme/platform";
import { useDocumentOpening } from "./useExternalOpening";

/**
 * The explicit external actions for a file the reader shows no preview of: open it with its system
 * association (never the saved editor, as in the macOS app) or show it in the file manager. Nothing
 * is launched by showing the file; the core checks the file before the host acts.
 */
export function NativeAppActions({
  specification,
  document,
}: {
  specification: SpecificationRow;
  document: DocumentEntry;
}) {
  const opening = useDocumentOpening(specification, document);
  return (
    <>
      <div className="native-app-actions">
        <Button variant="prominent" disabled={!opening.canOpen} onClick={opening.openInNativeApp}>
          Open in native app
        </Button>
        <Button
          disabled={!opening.canOpen}
          onClick={() => {
            opening.open(true);
          }}
        >
          {fileManagerLabel(currentPlatform)}
        </Button>
      </div>
      {opening.failureDialog}
    </>
  );
}
