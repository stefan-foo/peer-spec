import { useEffect, useMemo, useRef } from "react";

import { setTyping } from "../../ipc/collaboration";
import { TypingReport } from "./typingReport";

/**
 * Reports this person's typing in a posted, shared discussion to the core (SPEC-018 REQ-119.3):
 * every change of `text` after the composer loaded is a keystroke, an emptied text (a send) ends
 * typing, and so do leaving the discussion or the composer. Nothing is reported while `shared` is
 * false, before the discussion is posted (`conversationId` null) or for a project discussion. A
 * report that fails is dropped: typing is advisory and the next keystroke reports again.
 */
export function useTypingReport(
  specificationId: string | null,
  conversationId: string | null,
  text: string,
  shared: boolean,
): void {
  const typing = useMemo(
    () =>
      specificationId === null
        ? null
        : new TypingReport((discussion) => {
            setTyping(specificationId, discussion).catch(() => undefined);
          }),
    [specificationId],
  );
  const previous = useRef<{ conversationId: string; text: string } | null>(null);

  useEffect(() => {
    if (!shared || typing === null || conversationId === null) {
      previous.current = null;
      return;
    }
    const before = previous.current;
    previous.current = { conversationId, text };
    // The first text of a discussion is the loaded draft, not a keystroke.
    if (before?.conversationId !== conversationId || before.text === text) return;
    if (text.trim() === "") typing.stop();
    else typing.keystroke(conversationId, Date.now());
  }, [shared, typing, conversationId, text]);

  useEffect(
    () => () => {
      typing?.stop();
    },
    [typing, conversationId, shared],
  );
}
