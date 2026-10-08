import { useCallback, useEffect, useMemo, useRef, useState } from "react";

import { useAppCommandSources } from "../../app/appCommands";
import { AppearanceSync } from "../../app/AppearanceSync";
import { WorkbenchDataProvider } from "../../app/workbenchData";
import { OpenDocumentNotice, OpenDocumentsProvider } from "../../app/OpenDocuments";
import { InlineNotice, LoadingStatus } from "../../components";
import type { DiscussionOwner } from "../../generated/bindings";
import { ownerKey } from "../../ipc/composer";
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
 * itself when the discussion is deleted or, for a specification's discussion, its project is
 * closed. A project discussion's window shows its thread the same way. It starts nothing in the
 * main window: documents, Show in document and Reattach stay there.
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

/** The discussion’s owner, read once: the thread needs a specification's for its anchors and links. */
type OwnerRead =
  { kind: "loading" } | { kind: "read"; owner: DiscussionOwner } | { kind: "failed"; message: string };

function DiscussionWindowContent({ conversationId }: { conversationId: string }) {
  const [owner, setOwner] = useState<OwnerRead>({ kind: "loading" });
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
        const { specification_id: specificationId, project_id: projectId } = snapshot.conversation;
        setOwner(
          specificationId !== null
            ? { kind: "read", owner: { Specification: { specification_id: specificationId } } }
            : projectId !== null
              ? { kind: "read", owner: { Project: { project_id: projectId } } }
              : { kind: "failed", message: "The discussion names neither a specification nor a project." },
        );
      },
      (error: unknown) => {
        if (!current) return;
        // A deleted discussion has nothing to show.
        if (failureCode(error) === "conflict") {
          close();
        } else {
          setOwner({ kind: "failed", message: describeFailure(error) });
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
      {owner.kind === "failed" && (
        <div className="discussion-window-notices">
          <InlineNotice title="Couldn’t load the discussion">{owner.message}</InlineNotice>
        </div>
      )}
      {owner.kind === "loading" && <LoadingStatus>Loading discussion…</LoadingStatus>}
      {owner.kind === "read" && "Specification" in owner.owner && (
        <SpecificationRegistration
          specificationId={owner.owner.Specification.specification_id}
          onClose={close}
        />
      )}
      {owner.kind === "read" && (
        <DiscussionPage
          conversationId={conversationId}
          owner={owner.owner}
          onClose={close}
          onFailure={setWindowFailure}
        />
      )}
    </main>
  );
}

/** Closes the window once the catalog no longer holds the discussion's specification (its project was closed). */
function SpecificationRegistration({
  specificationId,
  onClose,
}: {
  specificationId: string;
  onClose: () => void;
}) {
  const registration = useSpecificationRegistered(specificationId);
  const registered = registration.registered;
  useEffect(() => {
    if (registered === false) onClose();
  }, [registered, onClose]);
  if (registration.failure === null) return null;
  return (
    <div className="discussion-window-notices">
      <InlineNotice title="Couldn’t check the project">{registration.failure}</InlineNotice>
    </div>
  );
}

function DiscussionPage({
  conversationId,
  owner,
  onClose,
  onFailure,
}: {
  conversationId: string;
  owner: DiscussionOwner;
  onClose: () => void;
  onFailure: (message: string) => void;
}) {
  const scope = useRef<HTMLDivElement>(null);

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
  // The window's one document is the discussion’s transcript: it is what Zoom magnifies. The key
  // only tells presentation state apart, so the owner's key stands for a project's.
  const transcript = useMemo<ReaderDocument>(
    () => ({
      key: {
        specificationId: "Specification" in owner ? owner.Specification.specification_id : ownerKey(owner),
        path: `discussion:${conversationId}`,
      },
      kind: "Markdown",
    }),
    [owner, conversationId],
  );

  return (
    <DiscussionsProvider owner={owner}>
      <ReaderControlsProvider document={transcript}>
        <div ref={scope} className="discussion-window-page">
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
