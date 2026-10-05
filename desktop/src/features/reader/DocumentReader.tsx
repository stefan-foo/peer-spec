import { useCallback, useEffect, useMemo, useRef, useState } from "react";

import { InlineNotice } from "../../components";
import type { DocumentEntry, DocumentSnapshot, SpecificationRow } from "../../generated/bindings";
import { describeImage, listDocuments, readDocument } from "../../ipc/documents";
import { describeFailure } from "../../ipc/host";
import { type AnchorReveal, ContentSurface, type SurfaceContent } from "./ContentSurface";
import { FindBar, type FindTarget } from "./FindBar";
import { imageMarkup } from "./imageMarkup";
import { useReaderControls } from "./ReaderControls";
import { SourceView } from "./SourceView";

/** What opening a document produced: its text and rendering, or an image reference. */
type Opened =
  | { kind: "text"; snapshot: DocumentSnapshot }
  | { kind: "image"; markup: string }
  | { kind: "failed"; message: string };

/**
 * The reader of one document (SPEC-008 T2.4, T2.9): the document selected in the sidebar, in the
 * presentation the toolbar chose. A Markdown document is rendered by the core and shown in the
 * content surface, or as its saved source in the read-only source view; a source text file is
 * shown as source; an image is shown by the content surface; any other file is named, not
 * previewed. The find bar searches whichever view is shown. Links to other documents of the
 * specification open them through `onOpenDocument`, after the core's inventory confirms the path.
 */
export function DocumentReader({
  specification,
  document,
  onOpenDocument,
}: {
  specification: SpecificationRow;
  document: DocumentEntry;
  onOpenDocument: (specificationId: string, path: string) => void;
}) {
  const path = document.relative_path;
  const controls = useReaderControls();
  const { mode, zoom, positions, find, closeFind } = controls;
  // The outcome for `path`; one for another path is stale and not shown.
  const [opened, setOpened] = useState<{ path: string; result: Opened } | null>(null);
  const [linkFailure, setLinkFailure] = useState<string | null>(null);
  const [reveal, setReveal] = useState<AnchorReveal | null>(null);
  const revealSerial = useRef(0);
  const [readTarget, setReadTarget] = useState<FindTarget | null>(null);
  const [sourceTarget, setSourceTarget] = useState<FindTarget | null>(null);

  useEffect(() => {
    if (document.kind === "Unsupported") {
      return;
    }
    let current = true;
    const settle = (result: Opened) => {
      if (current) setOpened({ path, result });
    };
    const failed = (error: unknown) => {
      settle({ kind: "failed", message: describeFailure(error) });
    };
    if (document.kind === "Image") {
      describeImage(specification.id, path).then((image) => {
        settle({
          kind: "image",
          markup: imageMarkup(specification.id, path, image.revision, document.title),
        });
      }, failed);
    } else {
      readDocument(specification.id, path).then((snapshot) => {
        settle({ kind: "text", snapshot });
      }, failed);
    }
    return () => {
      current = false;
    };
  }, [specification.id, path, document.kind, document.title]);

  // A link to a document: confirm the path against the core's inventory, then open it and, for a
  // heading link, scroll to the heading once it is shown.
  const openLink = useCallback(
    (linkPath: string, fragment: string | null) => {
      listDocuments(specification.id).then(
        (entries) => {
          if (!entries.some((entry) => entry.relative_path === linkPath)) {
            setLinkFailure(
              `The linked path is not in this specification's approved document inventory: ${linkPath}`,
            );
            return;
          }
          setLinkFailure(null);
          if (fragment !== null) {
            setReveal({ path: linkPath, anchor: fragment, serial: ++revealSerial.current });
          }
          if (linkPath !== path) onOpenDocument(specification.id, linkPath);
        },
        (error: unknown) => {
          setLinkFailure(describeFailure(error));
        },
      );
    },
    [specification.id, path, onOpenDocument],
  );
  const revealed = useCallback((serial: number) => {
    setReveal((current) => (current?.serial === serial ? null : current));
  }, []);

  const key = useMemo(() => ({ specificationId: specification.id, path }), [specification.id, path]);
  const result = opened?.path === path ? opened.result : null;
  // The surface re-renders when its content changes, so the content keeps its identity until then.
  const surface = useMemo<SurfaceContent | null>(() => {
    if (result?.kind === "text" && document.kind === "Markdown") {
      return { document: key, markup: result.snapshot.html };
    }
    return result?.kind === "image" ? { document: key, markup: result.markup } : null;
  }, [result, document.kind, key]);

  if (document.kind === "Unsupported") {
    return (
      <section className="document-reader" aria-label={document.title}>
        <p className="empty-state">{`${document.title}: Peer Spec can’t preview this file.`}</p>
      </section>
    );
  }
  const showsSurface = document.kind === "Markdown" || document.kind === "Image";
  const showsSource = mode === "source" && result?.kind === "text";
  const canFind = document.kind === "Markdown" || document.kind === "SourceText";

  return (
    <section className="document-reader" aria-label={document.title}>
      {find.open && canFind && (
        <FindBar
          target={mode === "source" ? sourceTarget : readTarget}
          focusRequest={find.focusRequest}
          onClose={closeFind}
        />
      )}
      {result?.kind === "failed" && (
        <InlineNotice title="Couldn't open the document">{result.message}</InlineNotice>
      )}
      {linkFailure !== null && (
        <InlineNotice
          title="Linked document unavailable"
          onDismiss={() => {
            setLinkFailure(null);
          }}
        >
          {linkFailure}
        </InlineNotice>
      )}
      <div className="reader-views">
        {showsSurface && (
          <ContentSurface
            title={document.title}
            content={surface}
            hidden={mode === "source"}
            zoom={zoom}
            positions={positions}
            reveal={reveal}
            onRevealed={revealed}
            onOpenDocument={openLink}
            onFindTarget={setReadTarget}
          />
        )}
        {showsSource && (
          <SourceView
            text={result.snapshot.source}
            documentKey={key}
            zoom={zoom}
            positions={positions}
            onFindTarget={setSourceTarget}
          />
        )}
      </div>
    </section>
  );
}
