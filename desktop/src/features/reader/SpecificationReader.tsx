import { useEffect, useState } from "react";

import { InlineNotice, PopUpButton } from "../../components";
import type { DocumentEntry, DocumentSnapshot, SpecificationRow } from "../../generated/bindings";
import { listDocuments, readDocument } from "../../ipc/documents";
import { describeFailure } from "../../ipc/host";
import { ContentSurface } from "./ContentSurface";

type Loaded<T> = { kind: "loading" } | { kind: "loaded"; value: T } | { kind: "failed"; message: string };

/**
 * A minimal reader for one specification (T2.4): pick one of its Markdown documents and see it
 * rendered in the content surface. The full reader (source view, find, outline, magnification) is
 * T2.9.
 */
export function SpecificationReader({ specification }: { specification: SpecificationRow }) {
  const [documents, setDocuments] = useState<Loaded<DocumentEntry[]>>({ kind: "loading" });
  const [chosen, setChosen] = useState<string | null>(null);
  // The outcome for the document at path; a stale one (another path) is not shown.
  const [opened, setOpened] = useState<{ path: string; document: Loaded<DocumentSnapshot> } | null>(null);

  useEffect(() => {
    // The parent keys this component by specification, so the state starts as loading.
    let current = true;
    listDocuments(specification.id).then(
      (entries) => {
        if (!current) return;
        const markdown = entries.filter((entry) => entry.kind === "Markdown");
        setDocuments({ kind: "loaded", value: markdown });
        setChosen(markdown[0]?.relative_path ?? null);
      },
      (error: unknown) => {
        if (current) setDocuments({ kind: "failed", message: describeFailure(error) });
      },
    );
    return () => {
      current = false;
    };
  }, [specification.id]);

  useEffect(() => {
    if (chosen === null) {
      return;
    }
    let current = true;
    readDocument(specification.id, chosen).then(
      (snapshot) => {
        if (current) setOpened({ path: chosen, document: { kind: "loaded", value: snapshot } });
      },
      (error: unknown) => {
        if (current)
          setOpened({ path: chosen, document: { kind: "failed", message: describeFailure(error) } });
      },
    );
    return () => {
      current = false;
    };
  }, [specification.id, chosen]);

  if (documents.kind === "loading") {
    return <p className="empty-state">Loading documents…</p>;
  }
  if (documents.kind === "failed") {
    return <InlineNotice title="Couldn't list the documents">{documents.message}</InlineNotice>;
  }
  if (chosen === null) {
    return <p className="empty-state">This specification has no Markdown documents</p>;
  }
  const document: Loaded<DocumentSnapshot> = opened?.path === chosen ? opened.document : { kind: "loading" };
  return (
    <section className="specification-reader" aria-label={specification.title}>
      <div className="specification-reader-bar">
        <PopUpButton
          label="Document"
          size="small"
          options={documents.value.map((entry) => ({
            value: entry.relative_path,
            label: entry.relative_path,
          }))}
          value={chosen}
          onChange={setChosen}
        />
      </div>
      {document.kind === "failed" && (
        <InlineNotice title="Couldn't open the document">{document.message}</InlineNotice>
      )}
      <ContentSurface document={document.kind === "loaded" ? document.value : null} title={chosen} />
    </section>
  );
}
