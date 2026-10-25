import { type RefObject, useRef, useState } from "react";

import { Icon, pluralize } from "../../components";
import type { BlockedKind, BlockedReason, DesignViewAccounting } from "../../generated/bindings";
import { DesignPopover } from "./DesignPopover";

const kindLabels: Readonly<Record<BlockedKind, string>> = {
  Navigation: "Navigation",
  File: "File",
  Script: "Script",
  Style: "Stylesheet",
  Font: "Font",
  Image: "Image",
  Media: "Media",
  Connection: "Connection",
  Frame: "Frame",
  Form: "Form",
  Worker: "Worker",
  Other: "Other",
};

/** Why a request was blocked, in words. */
function reasonLabel(reason: BlockedReason): string {
  if (typeof reason === "object") return `Not allowed (${reason.Policy.directive})`;
  switch (reason) {
    case "OutsideProject":
      return "Outside the project";
    case "NotShared":
      return "Not shared with you";
    case "Skipped":
      return "In a folder Peer Spec skips";
    case "Missing":
      return "No such file";
    case "TooLarge":
      return "Too large";
    case "Unreadable":
      return "Can’t be read";
    case "Changed":
      return "The design changed";
    case "InvalidPath":
      return "Not a plain path";
    case "NavigationBlocked":
      return "A design stays in its frame";
  }
}

/**
 * The quiet shield icon with the count of blocked requests at the end of the design bar (SPEC-024
 * REQ-173.5, D66): drawn only when the view blocked something, its popover lists each refused
 * request with its kind, address and reason.
 */
export function BlockedRequests({ accounting }: { accounting: DesignViewAccounting | null }) {
  const [open, setOpen] = useState(false);
  const button = useRef<HTMLButtonElement>(null);
  if (accounting === null || accounting.blocked_count === 0) return null;
  return (
    <>
      <button
        ref={button}
        type="button"
        className="design-bar-text-button"
        aria-label={blockedLabel(accounting)}
        title={blockedLabel(accounting)}
        aria-haspopup="dialog"
        aria-expanded={open}
        onClick={() => {
          setOpen((current) => !current);
        }}
      >
        <Icon name="shield" size={14} />
        <span className="design-blocked-count">{accounting.blocked_count}</span>
      </button>
      {open && (
        <BlockedPopover
          accounting={accounting}
          anchor={button}
          onClose={() => {
            setOpen(false);
          }}
        />
      )}
    </>
  );
}

/** "‹n› requests blocked". */
export function blockedLabel(accounting: DesignViewAccounting): string {
  return `${pluralize(accounting.blocked_count, "request")} blocked`;
}

/** The list of blocked requests under `anchor`: kind, address and reason of each. */
export function BlockedPopover({
  accounting,
  anchor,
  onClose,
}: {
  accounting: DesignViewAccounting;
  anchor: RefObject<HTMLElement | null>;
  onClose: () => void;
}) {
  const hidden = accounting.blocked_count - accounting.blocked.length;
  return (
    <DesignPopover label="Blocked requests" anchor={anchor} onClose={onClose}>
          <ul className="design-blocked-list">
            {accounting.blocked.map((entry, index) => (
              <li key={index} className="design-blocked-entry">
                <span className="design-blocked-kind">{kindLabels[entry.kind]}</span>
                <span className="design-blocked-url" title={entry.url}>
                  {entry.url === "" ? "—" : entry.url}
                </span>
                <span className="design-blocked-reason">{reasonLabel(entry.reason)}</span>
              </li>
            ))}
          </ul>
          {hidden > 0 && <p className="design-popover-note">{`and ${String(hidden)} more`}</p>}
    </DesignPopover>
  );
}
