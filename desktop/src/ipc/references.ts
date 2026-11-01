import type { DiscussionOwner, DocumentDestination, ReferenceTarget } from "../generated/bindings";
import { call } from "./host";

/**
 * `open_reference`: resolves a clicked file citation (`path:line` or `path#Lline`) in the
 * discussion's owner. The host reveals a launcher in the file manager and opens a
 * repository text file with the saved editor, else the system association; a `Specification` target is returned
 * unopened, for the reader to show. An `OutsideRepository` target stays unopened until the
 * person confirms its path; the host resolves the citation again before acting on that path.
 */
export function openReference(
  owner: DiscussionOwner,
  reference: string,
  confirmedOutsidePath?: string,
): Promise<ReferenceTarget> {
  return call("open_reference", {
    owner,
    reference,
    ...(confirmedOutsidePath === undefined ? {} : { confirmed_outside_path: confirmedOutsidePath }),
  });
}

/**
 * Explicitly opens or reveals the shown inventory document through the core's T1.26 policy. The
 * destination only picks among the saved editor, the system association and the file manager; the
 * host never receives a program from here.
 */
export function openDocumentExternally(
  specificationId: string,
  relativePath: string,
  destination: DocumentDestination,
): Promise<ReferenceTarget> {
  return call("open_document_externally", {
    specification_id: specificationId,
    relative_path: relativePath,
    destination,
  });
}

/**
 * Opens a followed web or mail link (`http`, `https` or `mailto`) in the system's default
 * application. The core checks the link again and refuses any other scheme.
 */
export function openExternalLink(url: string): Promise<void> {
  return call("open_external_link", { url });
}
