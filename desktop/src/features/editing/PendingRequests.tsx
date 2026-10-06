import type { ReactElement } from "react";

import { Button, Icon, IconButton, type IconName } from "../../components";
import type { EditingJob } from "../../generated/bindings";
import { instructionExcerpt } from "./editingModel";

import "./activity.css";

/** One action of a pending item: an icon button, or a small text button when it has no icon. */
export interface PendingItemAction {
  /** The accessible name. */
  label: string;
  /** What the action does, shown on hover. */
  title: string;
  icon?: IconName;
  /** The visible text of a text button. */
  text?: string;
  onSelect: () => void;
}

/** A message waiting above a composer. */
export interface PendingItem {
  id: string;
  /** The full text, shown on hover; the row shows an excerpt. */
  text: string;
  /** Where it waits (“Queued · 2”), or why it is held. */
  status: string;
  /** It waits for the person, not for its turn: the status is a badge. */
  held?: boolean;
  /** Why it is held, shown on hover of the badge. */
  statusDetail?: string;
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
          <span className="pending-request-text">{instructionExcerpt(item.text, 120)}</span>
          <span
            className="pending-request-position"
            data-held={item.held === true ? "true" : undefined}
            title={item.statusDetail}
          >
            {item.status}
          </span>
          {item.actions.map((action) =>
            action.icon === undefined ? (
              <Button
                key={action.label}
                size="small"
                variant="borderless"
                aria-label={action.label}
                title={action.title}
                disabled={busy}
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
                disabled={busy}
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
 * own when the queue reaches it. Before it starts, **Edit** takes it out of the queue and puts its
 * text back into the composer as a draft, and **Remove** takes it out of the queue; neither pauses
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
  /** Withdraws the request and returns its text to the composer; absent where no composer can take it. */
  onEdit?: (job: EditingJob) => void;
  onRemove: (job: EditingJob) => void;
}): ReactElement | null {
  const items: PendingItem[] = jobs.map((job) => {
    const excerpt = instructionExcerpt(job.instruction, 30);
    const actions: PendingItemAction[] = [];
    if (onEdit !== undefined) {
      actions.push({
        label: `Edit queued request “${excerpt}”`,
        title: "Take this request out of the queue and edit it in the composer",
        icon: "rename",
        onSelect: () => {
          onEdit(job);
        },
      });
    }
    actions.push({
      label: `Remove queued request “${excerpt}”`,
      title: "Remove this request from the queue; its comment stays in the discussion",
      icon: "close",
      onSelect: () => {
        onRemove(job);
      },
    });
    return {
      id: job.job_id,
      text: job.instruction,
      status: job.queue_position === null ? "Queued" : `Queued · ${String(job.queue_position)}`,
      actions,
    };
  });
  return <PendingItemList label="Queued requests" items={items} busy={busy} />;
}
