import { type RefObject, useEffect, useRef, useState } from "react";

/**
 * How long the newest message stays in view, in a focused window, before the discussion counts as
 * read. Moving the selection through the list (selection follows focus) cancels it, so arrowing
 * past a discussion does not read it.
 */
export const readDwellMilliseconds = 800;

/**
 * The element at the end of a content surface's scroll content, which is in view only when the
 * transcript is scrolled to its end (`ContentSurface` keeps it after the frame).
 */
const transcriptEndSelector = ".content-surface-trailing-space";

/** What decides whether the newest message of a discussion counts as seen. */
export interface ReadAcknowledgementState {
  /** The thread is on screen. */
  shown: boolean;
  conversationId: string | null;
  /** The newest message version the person has acknowledged, once the discussion is read. */
  readVersion: number | undefined;
  /** The newest message version, once the discussion is read. */
  messageVersion: number | undefined;
  /** The end of the transcript is within the visible part of its scroll area. */
  endVisible: boolean;
  /** The window has focus and is not hidden. */
  windowActive: boolean;
}

/**
 * The message version to acknowledge once the dwell passed, or `null` while there is nothing to
 * acknowledge or the newest message is not (yet) seen. The version is the one that was shown, so a
 * message that arrives later stays unread until it is seen in turn.
 */
export function versionToAcknowledge(state: ReadAcknowledgementState): number | null {
  const { conversationId, readVersion, messageVersion } = state;
  if (
    !state.shown ||
    !state.endVisible ||
    !state.windowActive ||
    conversationId === null ||
    readVersion === undefined ||
    messageVersion === undefined ||
    readVersion >= messageVersion
  ) {
    return null;
  }
  return messageVersion;
}

function windowIsActive(): boolean {
  return document.hasFocus() && document.visibilityState === "visible";
}

/**
 * Acknowledges a discussion as read only once its newest message was seen: the transcript's end
 * was in view in a focused window for {@link readDwellMilliseconds}. Showing a discussion, or
 * keyboard traversal of the list, is not reading it. The acknowledgement is per version, so with
 * several writers each new message needs to be seen in turn. A failed acknowledgement is reported
 * and tried again when the discussion changes or is shown again.
 *
 * @param area The element around the transcript, which holds the content surface.
 * @param onAcknowledge Records the read version with the core.
 * @param onFailure Reports a failed acknowledgement.
 */
export function useReadAcknowledgement({
  area,
  shown,
  conversationId,
  readVersion,
  messageVersion,
  onAcknowledge,
  onFailure,
}: {
  area: RefObject<HTMLElement | null>;
  shown: boolean;
  conversationId: string | null;
  readVersion: number | undefined;
  messageVersion: number | undefined;
  onAcknowledge: (conversationId: string, version: number) => Promise<unknown>;
  onFailure: (error: unknown) => void;
}): void {
  // What the observer last reported, for the discussion and newest message it observed: a report
  // about earlier content does not count for the current one.
  const [endReport, setEndReport] = useState<{ key: string; visible: boolean } | null>(null);
  const contentKey = `${conversationId ?? ""}:${String(messageVersion)}`;
  const endVisible = endReport?.key === contentKey && endReport.visible;
  const [windowActive, setWindowActive] = useState(windowIsActive);
  const handlers = useRef({ onAcknowledge, onFailure });
  useEffect(() => {
    handlers.current = { onAcknowledge, onFailure };
  });
  const acknowledged = useRef<string | null>(null);

  // Whether the end of the transcript is in view. The observer starts over when the discussion or
  // its newest message changes, and reports afresh.
  useEffect(() => {
    const end = area.current?.querySelector(transcriptEndSelector);
    if (end == null || conversationId === null) return;
    const observer = new IntersectionObserver((entries) => {
      const latest = entries.at(-1);
      if (latest !== undefined) setEndReport({ key: contentKey, visible: latest.isIntersecting });
    });
    observer.observe(end);
    return () => {
      observer.disconnect();
    };
  }, [area, conversationId, contentKey]);

  useEffect(() => {
    const update = () => {
      setWindowActive(windowIsActive());
    };
    window.addEventListener("focus", update);
    window.addEventListener("blur", update);
    document.addEventListener("visibilitychange", update);
    return () => {
      window.removeEventListener("focus", update);
      window.removeEventListener("blur", update);
      document.removeEventListener("visibilitychange", update);
    };
  }, []);

  useEffect(() => {
    const version = versionToAcknowledge({
      shown,
      conversationId,
      readVersion,
      messageVersion,
      endVisible,
      windowActive,
    });
    if (conversationId === null || version === null) return;
    const token = `${conversationId}:${String(version)}`;
    if (acknowledged.current === token) return;
    const timer = window.setTimeout(() => {
      acknowledged.current = token;
      handlers.current.onAcknowledge(conversationId, version).catch((error: unknown) => {
        acknowledged.current = null;
        handlers.current.onFailure(error);
      });
    }, readDwellMilliseconds);
    return () => {
      window.clearTimeout(timer);
    };
  }, [shown, conversationId, readVersion, messageVersion, endVisible, windowActive]);
}
