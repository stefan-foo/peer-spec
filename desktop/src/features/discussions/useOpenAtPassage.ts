import { useCallback, useEffect, useRef, useState } from "react";

import { useDiscussionActions, useDiscussionAnchors, useDiscussionScope } from "./DiscussionsContext";
import { attachmentOf } from "./discussionModel";

interface Request {
  specificationId: string;
  id: string;
}

/**
 * Opens an inline discussion of a specification that is not shown yet (Home's waiting strip) where
 * it lives: its thread in the Discussions panel with the document scrolled to its passage, once the
 * caller shows that specification and its anchors are read, or only its thread when the core cannot
 * locate the passage, where it can be reattached. The returned function only records the request; the caller shows the
 * specification. Showing another specification meanwhile abandons the request.
 */
export function useOpenAtPassage(): (specificationId: string, id: string) => void {
  const { specificationId } = useDiscussionScope();
  const anchors = useDiscussionAnchors();
  const { selectAtPassage, openDiscussion } = useDiscussionActions();
  const [request, setRequest] = useState<Request | null>(null);
  const handled = useRef<Request | null>(null);
  const { loaded, anchors: located } = anchors;

  if (request !== null && specificationId !== null && specificationId !== request.specificationId) {
    setRequest(null);
  }

  useEffect(() => {
    if (request === null || request.specificationId !== specificationId || !loaded) return;
    if (handled.current === request) return;
    handled.current = request;
    const anchor = located.get(request.id);
    if (anchor !== undefined && attachmentOf(anchor).kind === "attached") selectAtPassage(request.id);
    else openDiscussion(request.id);
  }, [request, specificationId, loaded, located, selectAtPassage, openDiscussion]);

  return useCallback((targetSpecificationId: string, id: string) => {
    setRequest({ specificationId: targetSpecificationId, id });
  }, []);
}
