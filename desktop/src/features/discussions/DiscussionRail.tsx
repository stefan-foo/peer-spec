import { type KeyboardEvent, useLayoutEffect, useRef, useState } from "react";

import { Icon, type IconName, IconButton } from "../../components";
import { railLayout, railSizes, stackedTops, useDiscussionRailHost } from "../reader/discussionRail";
import type { AttentionBadge } from "./discussionModel";

/** One discussion of the shown document, as the rail shows it. Every value is the core's. */
export interface RailEntry {
  id: string;
  /** The title as listed ("Untitled discussion", "New discussion" for an unposted one). */
  title: string;
  /** "Line 21" or "Lines 21–28", where the core located the passage; `null` when not known. */
  location: string | null;
  unread: boolean;
  resolved: boolean;
  /** An unposted discussion: its composer card opens. */
  unposted: boolean;
  attention: AttentionBadge | null;
}

/** The header that holds the rail's toggle, which entries pass under while the document scrolls. */
const headerHeight = 28;

function glyphOf(entry: RailEntry): IconName {
  if (entry.attention !== null) return entry.attention.icon;
  if (entry.resolved) return "check";
  return entry.unposted ? "newDiscussion" : "inlineDiscussion";
}

function statusOf(entry: RailEntry): string {
  const parts = [entry.unposted ? "Not posted" : entry.resolved ? "Resolved" : "Open"];
  if (entry.attention !== null) parts.push(entry.attention.label);
  return parts.join(" · ");
}

/** The entry's second line: where the passage is, then its state. */
function captionOf(entry: RailEntry): string {
  return entry.location === null ? statusOf(entry) : `${entry.location} · ${statusOf(entry)}`;
}

function spokenLabel(entry: RailEntry): string {
  const parts = [entry.title];
  if (entry.location !== null) parts.push(entry.location);
  parts.push(entry.unposted ? "not posted" : entry.resolved ? "resolved" : "open");
  if (entry.attention !== null) parts.push(entry.attention.description);
  if (entry.unread) parts.push("unread");
  return parts.join(", ");
}

/**
 * The discussion rail of the Document view (desktop/DESIGN.md improvement 71; the native
 * `ReaderDiscussionRail.swift`): the shown document's block discussions in the margin beside the
 * text, each at the height of its block and stacked below the one before when they would overlap.
 * It lies in the content surface's scroll content like the inline card, so it scrolls with the
 * text. A wide margin shows each discussion as a two-line card (glyph and title, then the line and
 * state, and the unread dot); a narrow one shows markers only, whose hovered or focused detail names
 * the discussion and where it is; neither moves the text. A thin bar beside the text spans each
 * discussion's passage, so the card reads as belonging to it even when it was pushed down by
 * another. The entries are one tab stop in document order (arrow keys, Home and End); a click,
 * Enter or Space opens the discussion's card at its block, or closes it when it is open, and Escape
 * closes the open card. The toggle at the top hides the rail for the window.
 */
export function DiscussionRail({
  entries,
  openId,
  shown,
  onToggle,
  onActivate,
  onClose,
}: {
  /** The discussions on blocks of the shown document. */
  entries: readonly RailEntry[];
  /** The discussion whose card is open, or `null`. */
  openId: string | null;
  shown: boolean;
  onToggle: () => void;
  /** Opens the discussion's card, or closes it when it is the open one. */
  onActivate: (id: string) => void;
  /** Closes the open card. */
  onClose: () => void;
}) {
  const host = useDiscussionRailHost();
  const layer = useRef<HTMLDivElement>(null);
  const [size, setSize] = useState({ width: 0, height: 0 });
  const [active, setActive] = useState<string | null>(null);

  // The frame's width decides the margin; its height (which the layer follows) the entries' places.
  useLayoutEffect(() => {
    const element = layer.current;
    if (element === null) return;
    const measure = () => {
      const width = element.clientWidth;
      const height = element.clientHeight;
      setSize((current) =>
        current.width === width && current.height === height ? current : { width, height },
      );
    };
    measure();
    const observer = new ResizeObserver(measure);
    observer.observe(element);
    return () => {
      observer.disconnect();
    };
  }, []);

  const extents = host.extents;
  const layout = railLayout(size.width, host.zoom);
  const entryHeight = layout.mode === "entries" ? railSizes.entryHeight : railSizes.markerHeight;
  const frameHeight = host.frameHeight();
  const placed =
    extents === null || frameHeight <= 0
      ? []
      : entries
          .flatMap((entry, order) => {
            const extent = extents[entry.id];
            return extent === undefined ? [] : [{ entry, order, anchor: extent.start * frameHeight }];
          })
          .sort((a, b) => a.anchor - b.anchor || a.order - b.order);
  const tops = stackedTops(
    placed.map((item) => item.anchor),
    entryHeight,
    railSizes.spacing,
    headerHeight + railSizes.spacing,
  );
  const ids = placed.map((item) => item.entry.id);
  const current =
    active !== null && ids.includes(active)
      ? active
      : openId !== null && ids.includes(openId)
        ? openId
        : (ids[0] ?? null);

  const focusEntry = (id: string) => {
    setActive(id);
    layer.current
      ?.querySelector<HTMLElement>(`[data-entry-id="${CSS.escape(id)}"]`)
      ?.focus({ preventScroll: false });
  };
  const handleKeyDown = (event: KeyboardEvent<HTMLElement>) => {
    if (event.ctrlKey || event.altKey || event.metaKey) return;
    const index = current === null ? -1 : ids.indexOf(current);
    const target =
      event.key === "ArrowDown"
        ? ids[Math.min(ids.length - 1, index + 1)]
        : event.key === "ArrowUp"
          ? ids[Math.max(0, index - 1)]
          : event.key === "Home"
            ? ids[0]
            : event.key === "End"
              ? ids.at(-1)
              : undefined;
    if (target !== undefined) {
      event.preventDefault();
      focusEntry(target);
    } else if (event.key === "Escape" && openId !== null) {
      event.preventDefault();
      onClose();
    }
  };

  const count = entries.length;
  const toggleLabel = shown
    ? "Hide discussions beside the text"
    : `Show discussions beside the text (${String(count)})`;
  return (
    <div ref={layer} className="discussion-rail" data-mode={layout.mode}>
      {extents !== null && size.width > 0 && (
        <div className="discussion-rail-column" style={{ left: layout.left, width: layout.width }}>
          <div className="discussion-rail-header" style={{ height: headerHeight }}>
            {shown && layout.mode === "entries" && (
              <span className="discussion-rail-count" aria-hidden="true">
                {count === 1 ? "1 discussion" : `${String(count)} discussions`}
              </span>
            )}
            <IconButton
              variant="borderless"
              size="small"
              label={toggleLabel}
              aria-pressed={shown}
              icon={<Icon name={shown ? "sidebar" : "inlineDiscussion"} size={14} />}
              data-rail-toggle={shown ? "hide" : "show"}
              onClick={onToggle}
            />
          </div>
          {shown &&
            layout.gap >= railSizes.extentBarGap &&
            placed.map(({ entry, anchor }) => {
              const extent = extents[entry.id];
              return extent === undefined ? null : (
                <span
                  key={entry.id}
                  className="discussion-rail-extent"
                  data-open={entry.id === openId || undefined}
                  data-needs-you={entry.attention !== null || undefined}
                  aria-hidden="true"
                  style={{ top: anchor, height: Math.max(3, (extent.end - extent.start) * frameHeight) }}
                />
              );
            })}
          {shown && placed.length > 0 && (
            <div
              className="discussion-rail-entries"
              role="toolbar"
              aria-orientation="vertical"
              aria-label="Discussions in this document"
              onKeyDown={handleKeyDown}
            >
              {placed.map(({ entry }, index) => (
                <button
                  key={entry.id}
                  type="button"
                  className="discussion-rail-entry"
                  data-entry-id={entry.id}
                  data-resolved={entry.resolved || undefined}
                  data-tone={entry.attention?.tone}
                  aria-pressed={entry.id === openId}
                  aria-label={spokenLabel(entry)}
                  title={layout.mode === "entries" ? entry.title : undefined}
                  tabIndex={entry.id === current ? 0 : -1}
                  style={{ top: tops[index], height: entryHeight }}
                  onFocus={() => {
                    setActive(entry.id);
                  }}
                  onClick={() => {
                    setActive(entry.id);
                    onActivate(entry.id);
                  }}
                >
                  <span className="discussion-rail-glyph">
                    <Icon name={glyphOf(entry)} size={14} />
                  </span>
                  {layout.mode === "entries" && (
                    <span className="discussion-rail-text">
                      <span className="discussion-rail-title">{entry.title}</span>
                      <span className="discussion-rail-caption">{captionOf(entry)}</span>
                    </span>
                  )}
                  {entry.unread && <span className="discussion-rail-unread" aria-hidden="true" />}
                  {layout.mode === "markers" && (
                    <span className="discussion-rail-detail" aria-hidden="true">
                      <span className="discussion-rail-detail-title">{entry.title}</span>
                      <span className="discussion-rail-detail-line">{captionOf(entry)}</span>
                    </span>
                  )}
                </button>
              ))}
            </div>
          )}
        </div>
      )}
    </div>
  );
}
