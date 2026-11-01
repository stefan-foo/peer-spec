import { Icon } from "../../components";
import type { DocumentEntry, SpecificationRow } from "../../generated/bindings";
import { NativeAppActions } from "./NativeAppActions";

/**
 * What the reader shows for a file it cannot preview (a PDF, an archive, any other format): the
 * file's name, why there is no preview and the external actions. The same statement and actions as
 * the macOS app's unavailable-preview screen.
 */
export function UnsupportedFileView({
  specification,
  document,
}: {
  specification: SpecificationRow;
  document: DocumentEntry;
}) {
  return (
    <div className="unsupported-file">
      <span className="unsupported-file-icon">
        <Icon name="file" size={40} />
      </span>
      <h1 className="reader-selection-title">{document.title}</h1>
      <p className="reader-selection-detail">Peer Spec can’t preview this file.</p>
      <NativeAppActions specification={specification} document={document} />
    </div>
  );
}
