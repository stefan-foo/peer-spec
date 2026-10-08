import type { ComponentProps } from "react";

import { Icon } from "../../components";
import type { WaitingDiscussion } from "../../ipc/discussions";
import { waitingRow } from "./homeModel";

import "./home.css";

/** Shared row look and wording for Home and Agent Status; the core supplies its group/state. */
export function InboxRow({
  item,
  now,
  onOpen,
  ...buttonProps
}: {
  item: WaitingDiscussion;
  now: Date;
  onOpen: (item: WaitingDiscussion) => void;
} & Omit<ComponentProps<"button">, "onClick" | "children">) {
  const row = waitingRow(item, now);
  return (
    <button
      type="button"
      className="home-waiting-row"
      aria-label={row.spoken}
      {...buttonProps}
      onClick={() => {
        onOpen(item);
      }}
    >
      <span className="home-waiting-kind">
        <Icon name={row.icon} size={14} />
      </span>
      <span className="home-waiting-title" title={row.title}>
        {row.title}
      </span>
      <span className="home-waiting-specification" title={row.specificationTitle}>
        {row.specificationTitle}
      </span>
      {row.badge !== null && (
        <span className="home-waiting-badge" data-tone={row.badge.tone} title={row.badge.description}>
          <Icon name={row.badge.icon} size={12} />
          {row.badge.label}
        </span>
      )}
      {row.badge === null && item.discussion.group === "Working" && (
        <span className="home-waiting-badge">Working</span>
      )}
      {row.unread && <span className="home-waiting-unread" title="Unread messages" />}
      <span className="home-waiting-time" title={row.time?.full}>
        {row.time?.text}
      </span>
    </button>
  );
}
