import { useCallback, useEffect, useState } from "react";

import { entityKeys } from "../../app/entityCache";
import { useWorkbenchData } from "../../app/workbenchData";
import type { ConversationSnapshot, Message } from "../../generated/bindings";
import { conversationSnapshot, messagePage } from "../../ipc/discussions";
import { describeFailure, failureCode } from "../../ipc/host";

/** One discussion read in full: its snapshot and every posted message in submission order. */
export interface Transcript {
  snapshot: ConversationSnapshot;
  messages: ReadonlyArray<Message>;
}

/** The state of reading one discussion. */
export interface TranscriptState {
  /** The discussion that was read last, kept while it is read again. */
  transcript: Transcript | null;
  loading: boolean;
  failure: string | null;
  /**
   * Whether the core reports the discussion as deleted: a deleted discussion refuses every read
   * with a conflict (it cannot be restored), so there is nothing left to show.
   */
  gone: boolean;
  reload: () => void;
}

/** Whether two messages link to the same side chats, with the same titles and attention marks. */
function sameSideChatLinks(a: Message["side_chats"], b: Message["side_chats"]): boolean {
  return (
    a.length === b.length &&
    a.every((link, index) => {
      const other = b[index];
      return (
        other?.conversation_id === link.conversation_id &&
        other.title === link.title &&
        other.needs_you === link.needs_you
      );
    })
  );
}

/** Whether two readings show the same messages, so the content surface is not rendered again. */
function sameMessages(a: ReadonlyArray<Message>, b: ReadonlyArray<Message>): boolean {
  return (
    a.length === b.length &&
    a.every((message, index) => {
      const other = b[index];
      // An owner's decision on a request changes the message without a new version (REQ-115.3), and so does
      // a change of its side chat links (REQ-256.4).
      return (
        other?.id === message.id &&
        other.version === message.version &&
        other.agent_request?.state === message.agent_request?.state &&
        sameSideChatLinks(message.side_chats, other.side_chats)
      );
    })
  );
}

/**
 * Reads the discussion `conversationId`: its snapshot (`conversation_snapshot`) and all message
 * pages (`message_page`, the core's page size), and again when the change feed reports a change
 * to it. All pages are read so that find covers the whole discussion, as in the native app. A
 * reading with the same messages keeps the previous messages, so the transcript is not rendered
 * again. The previous reading of the same discussion stays while a new one loads or fails.
 */
export function useTranscript(conversationId: string | null): TranscriptState {
  const { cache, ready } = useWorkbenchData();
  const [state, setState] = useState<{
    id: string;
    /** The reload count the reading answered; older than the current one means a newer is in flight. */
    reloads: number;
    transcript: Transcript | null;
    failure: string | null;
    gone: boolean;
  } | null>(null);
  const [reloads, setReloads] = useState(0);
  const reload = useCallback(() => {
    setReloads((count) => count + 1);
  }, []);

  useEffect(() => {
    if (conversationId === null) return;
    return cache.subscribe(entityKeys.conversation(conversationId), reload);
  }, [cache, conversationId, reload]);

  useEffect(() => {
    if (!ready || conversationId === null) return;
    let current = true;
    const read = async (): Promise<Transcript> => {
      const snapshot = await conversationSnapshot(conversationId);
      const messages: Message[] = [];
      let after = 0;
      for (;;) {
        const page = await messagePage(conversationId, after);
        messages.push(...page.messages);
        const last = page.messages.at(-1);
        if (!page.has_more || last === undefined) break;
        after = last.ordinal;
      }
      return { snapshot, messages };
    };
    read().then(
      (transcript) => {
        if (!current) return;
        setState((previous) => ({
          id: conversationId,
          reloads,
          transcript: {
            snapshot: transcript.snapshot,
            messages:
              previous?.id === conversationId &&
              previous.transcript !== null &&
              sameMessages(previous.transcript.messages, transcript.messages)
                ? previous.transcript.messages
                : transcript.messages,
          },
          failure: null,
          gone: false,
        }));
      },
      (error: unknown) => {
        if (!current) return;
        setState((previous) => ({
          id: conversationId,
          reloads,
          transcript: previous?.id === conversationId ? previous.transcript : null,
          failure: describeFailure(error),
          gone: failureCode(error) === "conflict",
        }));
      },
    );
    return () => {
      current = false;
    };
  }, [ready, conversationId, reloads]);

  if (conversationId === null || state?.id !== conversationId) {
    return { transcript: null, loading: conversationId !== null, failure: null, gone: false, reload };
  }
  return {
    transcript: state.transcript,
    loading: state.reloads !== reloads,
    failure: state.failure,
    gone: state.gone,
    reload,
  };
}
