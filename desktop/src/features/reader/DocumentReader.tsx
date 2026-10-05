import { useEffect, useState } from "react";

import { InlineNotice } from "../../components";
import type { DocumentEntry, DocumentSnapshot, SpecificationRow } from "../../generated/bindings";
import { readDocument } from "../../ipc/documents";
import { describeFailure } from "../../ipc/host";
import { ContentSurface } from "./ContentSurface";

type Opened = { kind: "loaded"; document: DocumentSnapshot } | { kind: "failed"; message: string };

/**
 * A minimal reader (T2.4): the document selected in the sidebar, rendered by the core and shown in
 * the content surface. The full reader (source view, find, outline, magnification, images and
 * other file kinds) is T2.9.
 */
export function DocumentReader({
  specification,
  document,
}: {
  specification: SpecificationRow;
  document: DocumentEntry;
}) {
  const path = document.relative_path;
  // The outcome for `path`; one for another path is stale and not shown.
  const [opened, setOpened] = useState<{ path: string; result: Opened } | null>(null);

  useEffect(() => {
    if (document.kind !== "Markdown") {
      return;
    }
    let current = true;
    readDocument(specification.id, path).then(
      (snapshot) => {
        if (current) setOpened({ path, result: { kind: "loaded", document: snapshot } });
      },
      (error: unknown) => {
        if (current) setOpened({ path, result: { kind: "failed", message: describeFailure(error) } });
      },
    );
    return () => {
      current = false;
    };
  }, [specification.id, path, document.kind]);

  if (document.kind !== "Markdown") {
    return <p className="empty-state">This file is not shown in this version yet</p>;
  }
  const result = opened?.path === path ? opened.result : null;
  return (
    <section className="document-reader" aria-label={document.title}>
      {result?.kind === "failed" && (
        <InlineNotice title="Couldn't open the document">{result.message}</InlineNotice>
      )}
      <ContentSurface document={result?.kind === "loaded" ? result.document : null} title={document.title} />
    </section>
  );
}
