import { useEffect, useState } from "react";

import { designRequestPlaces } from "../../ipc/design";
import { type DesignPlaceKind, designPlaceKind } from "./discussionModel";

/**
 * Whether the design request that started the discussion `conversationId` is about an area or the
 * whole design (`null`: an element, or not a design request, or not loaded yet).
 */
export function useDesignPlaceKind(
  conversationId: string | null,
  isDesignRequest: boolean,
): DesignPlaceKind | null {
  const [found, setFound] = useState<{ id: string; kind: DesignPlaceKind | null } | null>(null);
  useEffect(() => {
    if (conversationId === null || !isDesignRequest) return;
    let active = true;
    designRequestPlaces(conversationId).then(
      (shown) => {
        if (active) setFound({ id: conversationId, kind: designPlaceKind(shown) });
      },
      () => {
        if (active) setFound(null);
      },
    );
    return () => {
      active = false;
    };
  }, [conversationId, isDesignRequest]);
  return found !== null && found.id === conversationId ? found.kind : null;
}
