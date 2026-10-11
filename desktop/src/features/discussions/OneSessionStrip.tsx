import { useState } from "react";

import { Icon, InlineNotice, type MenuItemAction, MenuButton } from "../../components";
import type { DiscussionSummary } from "../../generated/bindings";
import type { EditingState } from "../editing/useEditing";
import { agentModeActions } from "./agentModeMenu";
import { oneSessionLine, oneSessionStatus, requestLabel } from "./oneSessionStripModel";

type OpenMenu = "queue" | "context" | "mode";

/**
 * The slim strip at the top of the Discussions panel's list while the specification runs One
 * session (SPEC-015 REQ-099.4–6): the session's current request and how many wait, the requests in
 * line (each removable until the session reads it), the context meter and the agent mode menu. The
 * core reports no context use yet (SPEC-012), so the meter shows it as unavailable; its menu chooses
 * the context of the next request, compacted or fresh. `summaries` are the discussions the list
 * holds, which name the requests.
 */
export function OneSessionStrip({
  editing,
  summaries,
}: {
  editing: EditingState;
  summaries: ReadonlyMap<string, DiscussionSummary>;
}) {
  const [openMenu, setOpenMenu] = useState<OpenMenu | null>(null);
  const { activity, busy, actions, commandFailure } = editing;
  const status = oneSessionStatus(activity);
  if (status === null || activity === null) return null;

  const menu = (which: OpenMenu) => ({
    open: openMenu === which,
    onOpenChange: (open: boolean) => {
      setOpenMenu(open ? which : null);
    },
  });
  const queueActions: MenuItemAction[] = status.waiting.map((job) => ({
    id: job.job_id,
    label: `Remove “${requestLabel(job, summaries)}”`,
    disabled: busy,
    onSelect: () => {
      void actions?.remove(job);
    },
  }));
  const contextActions: MenuItemAction[] = [
    {
      label: "Compact before next request",
      checked: activity.next_context_action === "Compact",
      disabled: busy || activity.compact_context !== "Available",
      onSelect: () => {
        void actions?.chooseNextContext(true);
      },
    },
    {
      label: "Start fresh for next request",
      checked: activity.next_context_action === "Fresh",
      disabled: busy,
      onSelect: () => {
        void actions?.chooseNextContext(false);
      },
    },
  ];
  const line = oneSessionLine(status, summaries);

  return (
    <>
      <div className="one-session-strip" role="group" aria-label="One session">
        <span className="one-session-line" title={line}>
          {line}
        </span>
        <MenuButton
          label="Requests in line"
          icon={<Icon name="activity" />}
          actions={queueActions}
          disabled={status.waiting.length === 0}
          {...menu("queue")}
        />
        <MenuButton
          label="Context use unavailable"
          icon={<span className="one-session-meter" aria-hidden="true" />}
          actions={contextActions}
          {...menu("context")}
        />
        <MenuButton
          label="Agent mode"
          icon={<Icon name="agent" />}
          actions={agentModeActions(editing)}
          {...menu("mode")}
        />
      </div>
      {commandFailure !== null && (
        <div className="discussion-list-notice">
          <InlineNotice
            onDismiss={() => {
              actions?.dismissCommandFailure();
            }}
          >
            {commandFailure}
          </InlineNotice>
        </div>
      )}
    </>
  );
}
