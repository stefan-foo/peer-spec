import { useEffect, useState } from "react";

import { Button, InlineNotice, ModalDialog } from "../../components";
import type { DiscussionCursor, DiscussionListScope, ResolutionTarget } from "../../generated/bindings";
import { discussionSummaries, resolveDiscussions } from "../../ipc/discussions";
import { describeFailure } from "../../ipc/host";

/**
 * Resolve all (native: a button; here with the count first, an improvement over the native app that
 * resolves without asking). It reads every open discussion of the scope (or of both scopes), whatever page the list
 * shows, and resolves exactly those at the versions it read: the core refuses all of them if any
 * changed. Drafts, source and history are not touched.
 */
export function ResolveAllDialog({
  specificationId,
  scope,
  onResolved,
  onClose,
}: {
  specificationId: string;
  scope: DiscussionListScope;
  onResolved: () => void;
  onClose: () => void;
}) {
  const [targets, setTargets] = useState<ResolutionTarget[] | null>(null);
  const [failure, setFailure] = useState<string | null>(null);
  const [resolving, setResolving] = useState(false);

  useEffect(() => {
    let current = true;
    const read = async () => {
      const found: ResolutionTarget[] = [];
      let cursor: DiscussionCursor | null = null;
      for (;;) {
        const page = await discussionSummaries(specificationId, scope, "Open", "OldestCreated", cursor);
        for (const item of page.items) {
          found.push({
            conversation_id: item.id,
            message_version: item.message_version,
            resolution_version: item.resolution_version,
          });
        }
        if (!page.has_more || page.next_cursor === null) return found;
        cursor = page.next_cursor;
      }
    };
    read().then(
      (found) => {
        if (current) setTargets(found);
      },
      (error: unknown) => {
        if (current) setFailure(describeFailure(error));
      },
    );
    return () => {
      current = false;
    };
  }, [specificationId, scope]);

  const resolve = () => {
    if (targets === null) return;
    setResolving(true);
    setFailure(null);
    resolveDiscussions(specificationId, scope, targets).then(
      () => {
        setResolving(false);
        onResolved();
      },
      (error: unknown) => {
        setResolving(false);
        setFailure(describeFailure(error));
      },
    );
  };

  // Both scopes together need no qualifier: "Resolve all discussions?".
  const kind = scope === "Global" ? "global " : scope === "Inline" ? "inline " : "";
  const count = targets?.length ?? 0;
  return (
    <ModalDialog title={`Resolve all ${kind}discussions?`} onCancel={onClose} busy={resolving}>
      <div className="dialog-form">
        {/* One status line from counting to the result; a failed count shows only the notice. */}
        {(targets !== null || failure === null) && (
          <p className="dialog-note" role="status">
            {targets === null
              ? "Counting open discussions…"
              : count === 0
                ? `There are no open ${kind}discussions.`
                : `${String(count)} open ${kind}${count === 1 ? "discussion" : "discussions"} will be resolved, including those the list has not loaded. Source files and history stay unchanged.`}
          </p>
        )}
        {failure !== null && <InlineNotice>{failure}</InlineNotice>}
        <div className="dialog-actions">
          <Button disabled={resolving} onClick={onClose}>
            {count === 0 && targets !== null ? "Close" : "Cancel"}
          </Button>
          {count > 0 && (
            <Button variant="prominent" disabled={resolving} onClick={resolve}>
              Resolve all
            </Button>
          )}
        </div>
      </div>
    </ModalDialog>
  );
}
