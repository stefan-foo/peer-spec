import { useCallback, useEffect, useMemo, useRef, useState } from "react";

import { useAppCommandSources } from "../../app/appCommands";
import { AppearanceSync } from "../../app/AppearanceSync";
import { WorkbenchDataProvider } from "../../app/workbenchData";
import { OpenDocumentNotice, OpenDocumentsProvider } from "../../app/OpenDocuments";
import { InlineNotice, LoadingStatus } from "../../components";
import { conversationSnapshot } from "../../ipc/discussions";
import { describeFailure, failureCode } from "../../ipc/host";
import { closeWindow, setWindowTitle } from "../../ipc/window";
import { useAppearance } from "../../theme/useAppearance";
import { type ReaderDocument, ReaderControlsProvider } from "../reader/ReaderControls";
import { DiscussionsProvider } from "./DiscussionsContext";
import { DiscussionThread, type PageThreadChrome } from "./DiscussionThread";
import { useSpecificationRegistered } from "./useSpecificationRegistered";

import "./discussions.css";

/**
 * The detached discussion window (`conversations-review.md` §1, "Open in window"): one discussion
 * on a page of its own, opened by the host on the same packaged interface as the main window. It
 * has its own change feed and cache, shows the pane's thread over the whole window, and closes
 * itself when the discussion is deleted or its project is closed. It starts nothing in the main
 * window: documents, Show in document and Reattach stay there.
 */
export function DiscussionWindow({ conversationId }: { conversationId: string }) {
  const appearance = useAppearance();
  return (
    <WorkbenchDataProvider>
      <OpenDocumentsProvider>
        <AppearanceSync appearance={appearance} />
        <DiscussionWindowContent conversationId={conversationId} />
      </OpenDocumentsProvider>
    </WorkbenchDataProvider>
  );
}

/** The discussion’s specification, read once: the thread needs it for its anchors and links. */
type SpecificationRead =
  { kind: "loading" } | { kind: "read"; specificationId: string } | { kind: "failed"; message: string };

function DiscussionWindowContent({ conversationId }: { conversationId: string }) {
  const [specification, setSpecification] = useState<SpecificationRead>({ kind: "loading" });
  const [windowFailure, setWindowFailure] = useState<string | null>(null);

  const close = useCallback(() => {
    closeWindow().catch((error: unknown) => {
      setWindowFailure(`The window could not be closed: ${describeFailure(error)}`);
    });
  }, []);

  // Find, Find next and previous and zoom reach the window the same way as in the main window.
  useAppCommandSources();

  // Ctrl+W (Cmd+W on macOS) closes the window, as in every desktop window.
  useEffect(() => {
    const onKeyDown = (event: KeyboardEvent) => {
      if (
        (event.ctrlKey || event.metaKey) &&
        !event.altKey &&
        !event.shiftKey &&
        event.key.toLowerCase() === "w"
      ) {
        event.preventDefault();
        close();
      }
    };
    window.addEventListener("keydown", onKeyDown);
    return () => {
      window.removeEventListener("keydown", onKeyDown);
    };
  }, [close]);

  useEffect(() => {
    let current = true;
    conversationSnapshot(conversationId).then(
      (snapshot) => {
        if (!current) return;
        const specificationId = snapshot.conversation.specification_id;
        // Project discussions do not open in a window yet (SPEC-014 gate G2).
        setSpecification(
          specificationId === null
            ? { kind: "failed", message: "Project discussions do not open in a window yet." }
            : { kind: "read", specificationId },
        );
      },
      (error: unknown) => {
        if (!current) return;
        // A deleted discussion has nothing to show.
        if (failureCode(error) === "conflict") {
          close();
        } else {
          setSpecification({ kind: "failed", message: describeFailure(error) });
        }
      },
    );
    return () => {
      current = false;
    };
  }, [conversationId, close]);

  return (
    <main className="discussion-window">
      <OpenDocumentNotice />
      {windowFailure !== null && (
        <div className="discussion-window-notices">
          <InlineNotice
            onDismiss={() => {
              setWindowFailure(null);
            }}
          >
            {windowFailure}
          </InlineNotice>
        </div>
      )}
      {specification.kind === "failed" && (
        <div className="discussion-window-notices">
          <InlineNotice title="Couldn’t load the discussion">{specification.message}</InlineNotice>
        </div>
      )}
      {specification.kind === "loading" && <LoadingStatus>Loading discussion…</LoadingStatus>}
      {specification.kind === "read" && (
        <DiscussionPage
          conversationId={conversationId}
          specificationId={specification.specificationId}
          onClose={close}
          onFailure={setWindowFailure}
        />
      )}
    </main>
  );
}

function DiscussionPage({
  conversationId,
  specificationId,
  onClose,
  onFailure,
}: {
  conversationId: string;
  specificationId: string;
  onClose: () => void;
  onFailure: (message: string) => void;
}) {
  const scope = useRef<HTMLDivElement>(null);
  const registration = useSpecificationRegistered(specificationId);
  const registered = registration.registered;
  useEffect(() => {
    if (registered === false) onClose();
  }, [registered, onClose]);

  const page = useMemo<PageThreadChrome>(
    () => ({
      onGone: onClose,
      onTitle: (title) => {
        document.title = title;
        setWindowTitle(title).catch((error: unknown) => {
          onFailure(`The window title could not be set: ${describeFailure(error)}`);
        });
      },
    }),
    [onClose, onFailure],
  );
  // The window's one document is the discussion’s transcript: it is what Zoom magnifies.
  const transcript = useMemo<ReaderDocument>(
    () => ({ key: { specificationId, path: `discussion:${conversationId}` }, kind: "Markdown" }),
    [specificationId, conversationId],
  );

  return (
    <DiscussionsProvider specificationId={specificationId}>
      <ReaderControlsProvider document={transcript}>
        <div ref={scope} className="discussion-window-page">
          {registration.failure !== null && (
            <div className="discussion-window-notices">
              <InlineNotice title="Couldn’t check the project">{registration.failure}</InlineNotice>
            </div>
          )}
          <DiscussionThread
            conversationId={conversationId}
            presentation="page"
            shown
            scope={scope}
            page={page}
          />
        </div>
      </ReaderControlsProvider>
    </DiscussionsProvider>
  );
}
