import { useEffect, useRef, useState } from "react";

import { Icon, IconButton } from "../../components";
import { QueueBadge } from "../editing/QueueBadge";
import { displayTitle } from "./discussionModel";

/** One discussion on the block, as its tab shows it. */
export interface BlockTab {
  id: string;
  title: string;
  unread: boolean;
  /** The place of the discussion's waiting request in the specification's queue, when it has one. */
  queuePosition: number | null;
}

/** How far of the strip's width an arrow scrolls it. */
const arrowStep = 0.8;

/**
 * The tabs of the discussions on one block, above the card's thread (`conversations-review.md`
 * §3): a strip that scrolls sideways with arrows when the tabs do not fit, and a button for a new
 * discussion on the block. A tab is a pill with the title (one line, cut with an ellipsis) and a
 * dot while unread; the selected one is accent filled. New discussion starts a composer on the same
 * block, through the renderer's own block control.
 */
export function BlockDiscussionTabs({
  tabs,
  selectedId,
  onSelect,
  onNew,
}: {
  tabs: ReadonlyArray<BlockTab>;
  selectedId: string;
  onSelect: (id: string) => void;
  /** Starts a discussion on the block these tabs are on; `null` where the person may not (a Viewer). */
  onNew: (() => void) | null;
}) {
  const strip = useRef<HTMLDivElement>(null);
  const [overflow, setOverflow] = useState({ before: false, after: false, scrolls: false });

  // Which arrows are needed and enabled follows the strip's size, scroll offset and the tabs.
  useEffect(() => {
    const element = strip.current;
    if (element === null) return;
    const measure = () => {
      const scrolls = element.scrollWidth > element.clientWidth + 1;
      const before = element.scrollLeft > 1;
      const after = element.scrollLeft + element.clientWidth < element.scrollWidth - 1;
      // Scrolling measures on every event; only a change re-renders.
      setOverflow((current) =>
        current.scrolls === scrolls && current.before === before && current.after === after
          ? current
          : { scrolls, before, after },
      );
    };
    measure();
    element.addEventListener("scroll", measure, { passive: true });
    const observer = new ResizeObserver(measure);
    observer.observe(element);
    return () => {
      element.removeEventListener("scroll", measure);
      observer.disconnect();
    };
  }, [tabs]);

  // The selected tab stays in view; the strip is moved by hand because the card's ancestors clip.
  useEffect(() => {
    const element = strip.current;
    const selected = element?.querySelector<HTMLElement>('[aria-current="true"]');
    if (element === null || selected === null || selected === undefined) return;
    if (selected.offsetLeft < element.scrollLeft) {
      element.scrollLeft = selected.offsetLeft;
    } else if (selected.offsetLeft + selected.offsetWidth > element.scrollLeft + element.clientWidth) {
      element.scrollLeft = selected.offsetLeft + selected.offsetWidth - element.clientWidth;
    }
  }, [selectedId, tabs]);

  // The arrows are `aria-disabled`, not `disabled`, at the strip's ends: focus stays on the arrow
  // that was used, and it does nothing there.
  const scrollBy = (direction: -1 | 1) => {
    const element = strip.current;
    if (direction === -1 ? !overflow.before : !overflow.after) return;
    element?.scrollBy({ left: direction * element.clientWidth * arrowStep });
  };

  return (
    <div className="block-tabs">
      {overflow.scrolls && (
        <IconButton
          variant="borderless"
          size="small"
          label="Scroll tabs left"
          icon={<Icon name="disclosure" size={12} />}
          aria-disabled={!overflow.before}
          data-direction="before"
          onClick={() => {
            scrollBy(-1);
          }}
        />
      )}
      <div ref={strip} className="block-tabs-strip" role="group" aria-label="Discussions on this block">
        {tabs.map((tab, index) => (
          <button
            key={tab.id}
            type="button"
            className="block-tab"
            aria-current={tab.id === selectedId ? "true" : undefined}
            aria-label={`${displayTitle(tab.title)}, discussion ${String(index + 1)} of ${String(tabs.length)}${tab.queuePosition === null ? "" : `, queued, position ${String(tab.queuePosition)}`}${tab.unread ? ", unread" : ""}`}
            title={displayTitle(tab.title)}
            onClick={() => {
              onSelect(tab.id);
            }}
          >
            <span className="block-tab-title">{displayTitle(tab.title)}</span>
            {tab.queuePosition !== null && <QueueBadge position={tab.queuePosition} />}
            {tab.unread && <span className="block-tab-unread" aria-hidden="true" />}
          </button>
        ))}
      </div>
      {overflow.scrolls && (
        <IconButton
          variant="borderless"
          size="small"
          label="Scroll tabs right"
          icon={<Icon name="disclosure" size={12} />}
          aria-disabled={!overflow.after}
          onClick={() => {
            scrollBy(1);
          }}
        />
      )}
      {onNew !== null && (
        <IconButton
          size="small"
          label="New discussion on this block"
          icon={<Icon name="add" size={12} />}
          onClick={onNew}
        />
      )}
    </div>
  );
}
