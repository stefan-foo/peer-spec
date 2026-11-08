import type { ReactElement, ReactNode } from "react";

import { Button, Icon, IconButton, type IconName } from "../../components";
import type { EditingJob } from "../../generated/bindings";
import { instructionExcerpt } from "./editingModel";
import { sessionJobLabel } from "./oneSessionModel";

import "./activity.css";

/** One action of a pending item: an icon button, or a small text button. */
export type PendingItemAction = {
  /** The accessible name. */
  label: string;
  /** What the action does, shown on hover; for a disabled action, why it is unavailable. */
  title: string;
  /** Unavailable for this item only (the whole list is disabled while busy). */
  disabled?: boolean;
  onSelect: () => void;
} & ({ kind: "icon"; icon: IconName } | { kind: "text"; text: string });

/** A message waiting above a composer. */
export interface PendingItem {
  id: string;
  /** The full text, shown on hover; the row shows an excerpt. */
  text: string;
  /** Readable context attached to this item, separate from its editable text. */
  context?: ReactNode;
  /** Where it waits (“Queued · 2”), or why it is held. */
  status: string;
  /** It waits for the person, not for its turn: the status is a badge, with why on hover. */
  badge?: { detail: string | null };
  actions: readonly PendingItemAction[];
}

/**
 * Messages waiting above a composer as compact pending items, the way Claude Code shows messages
 * typed while the agent works (decision 5, DESIGN.md 60): a discussion's queued editing requests
 * ({@link PendingRequests}) and its follow-ups (SPEC-008 D42). Each row shows an excerpt, where it
 * waits and its actions. Renders nothing without items.
 */
export function PendingItemList({
  label,
  items,
  busy,
}: {
  /** The list's accessible name. */
  label: string;
  items: readonly PendingItem[];
  busy: boolean;
}): ReactElement | null {
  if (items.length === 0) return null;
  return (
    <ul className="pending-requests" aria-label={label}>
      {items.map((item) => (
        <li key={item.id} className="pending-request" title={item.text}>
          <span className="pending-request-content">
            {item.context}
            <span className="pending-request-text">{instructionExcerpt(item.text, 120)}</span>
          </span>
          <span
            className="pending-request-position"
            data-held={item.badge === undefined ? undefined : "true"}
            title={item.badge?.detail ?? undefined}
          >
            {item.status}
          </span>
          {item.actions.map((action) =>
            action.kind === "text" ? (
              <Button
                key={action.label}
                size="small"
                variant="borderless"
                aria-label={action.label}
                title={action.title}
                disabled={busy || action.disabled === true}
                onClick={action.onSelect}
              >
                {action.text}
              </Button>
            ) : (
              <IconButton
                key={action.label}
                size="small"
                variant="borderless"
                label={action.label}
                title={action.title}
                icon={<Icon name={action.icon} size={12} />}
                disabled={busy || action.disabled === true}
                onClick={action.onSelect}
              />
            ),
          )}
        </li>
      ))}
    </ul>
  );
}

/**
 * A discussion's waiting requests as pending items right above its composer: each runs on its
 * own when the queue reaches it. Before it starts, **Edit** takes it out of the queue and its
 * message out of the discussion, and puts the text back into the composer as a draft; **Remove** takes it out of the queue; neither pauses
 * anything. The queue position is the core's. Renders nothing without waiting requests.
 */
export function PendingRequests({
  jobs,
  busy,
  onEdit,
  onRemove,
}: {
  /** The discussion's waiting requests, in queue order. */
  jobs: readonly EditingJob[];
  busy: boolean;
  /**
   * Takes the request back into the composer, its message out of the discussion; absent where no
   * composer can take it. Unavailable for a request the core cannot take back (`can_take_back`).
   */
  onEdit?: (job: EditingJob) => void;
  onRemove: (job: EditingJob) => void;
}): ReactElement | null {
  const items: PendingItem[] = jobs.map((job) => {
    const excerpt = instructionExcerpt(job.instruction, 30);
    const actions: PendingItemAction[] = [];
    if (onEdit !== undefined) {
      actions.push({
        label: `Edit queued request “${excerpt}”`,
        title: job.can_take_back
          ? "Take this request out of the queue and edit it in the composer"
          : "Its message stays in the discussion, so it can’t be edited here. Remove the request instead.",
        disabled: !job.can_take_back,
        kind: "icon",
        icon: "rename",
        onSelect: () => {
          onEdit(job);
        },
      });
    }
    actions.push({
      label: `Remove queued request “${excerpt}”`,
      title: "Remove this request from the queue; its comment stays in the discussion",
      kind: "icon",
      icon: "close",
      onSelect: () => {
        onRemove(job);
      },
    });
    return {
      id: job.job_id,
      text: job.instruction,
      status:
        sessionJobLabel(job) ??
        (job.queue_position === null ? "Queued" : `Queued · ${String(job.queue_position)}`),
      actions,
    };
  });
  return <PendingItemList label="Queued requests" items={items} busy={busy} />;
}
