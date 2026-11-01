import {
  type CSSProperties,
  type ReactElement,
  type RefObject,
  useCallback,
  useLayoutEffect,
  useMemo,
  useRef,
  useState,
} from "react";

import { InlineNotice } from "../../components";
import type { SideChatParent } from "../../generated/bindings";
import {
  useDiscussionActions,
  useDiscussionScope,
  useSideChatId,
  useUnpostedDrafts,
} from "./DiscussionsContext";
import type { ParentSideChats, SideChatOfThread } from "./DiscussionThread";
import { SideChatCard, SideChatColumn, closeOnEscape } from "./SideChatSurfaces";
import {
  type Area,
  type SideChatForm,
  type SideChatHost,
  browserColumns,
  cardFits,
  clampSideChatSize,
  maximumColumnWidth,
} from "./sideChatModel";
import { UnpostedDiscussion } from "./UnpostedDiscussion";
import { useSideChatParent } from "./useSideChatParent";
import { useSideChatSize } from "./useSideChatSize";
import { useThreadColumnStyle } from "./useThreadColumnStyle";

import "./sideChat.css";

/** What the host passes to the thread it draws for `id`: the parts of the side chat plumbing the thread needs. */
export interface LayoutThread {
  /** Whether the thread is on screen (a parent covered by its stacked side chat is not). */
  shown: boolean;
  /** For the parent: starting and opening side chats, and revealing a message in it. */
  sideChats?: ParentSideChats;
  /** For the side chat: how it is shown and how to close it or go back to its parent. */
  sideChat?: SideChatOfThread;
}

/** Draws the thread of discussion `id`, as the host (the panel or a discussion window) does. */
export type RenderThread = (id: string, thread: LayoutThread) => ReactElement;

/** Where the panel's card hangs: the shell body it floats in, and the room beside the panel. */
interface PanelRoom {
  container: HTMLElement;
  right: number;
  bottom: number;
  area: Area;
}

/** Measures the room beside the discussions panel while `active`, following the window and the panel. */
function usePanelRoom(panel: RefObject<HTMLElement | null> | undefined, active: boolean): PanelRoom | null {
  const [room, setRoom] = useState<PanelRoom | null>(null);
  useLayoutEffect(() => {
    const aside = panel?.current?.closest<HTMLElement>(".shell-panel") ?? null;
    const container = aside?.parentElement ?? null;
    if (!active || aside === null || container === null) return;
    const measure = (): void => {
      const body = container.getBoundingClientRect();
      const panelRect = aside.getBoundingClientRect();
      const next: PanelRoom = {
        container,
        right: Math.round(body.right - panelRect.left + 8),
        bottom: Math.round(body.bottom - panelRect.bottom),
        area: {
          width: Math.round(panelRect.left - body.left),
          height: Math.round(panelRect.bottom - body.top),
        },
      };
      setRoom((previous) =>
        previous !== null &&
        previous.container === next.container &&
        previous.right === next.right &&
        previous.bottom === next.bottom &&
        previous.area.width === next.area.width &&
        previous.area.height === next.area.height
          ? previous
          : next,
      );
    };
    // The observer reports once when it starts observing, which is the first measurement.
    const observer = new ResizeObserver(measure);
    observer.observe(container);
    observer.observe(aside);
    return () => {
      observer.disconnect();
    };
  }, [panel, active]);
  return active ? room : null;
}

/** The size of `element` while `active`, following it as it resizes. */
function useElementSize(element: RefObject<HTMLElement | null>, active: boolean): Area | null {
  const [size, setSize] = useState<Area | null>(null);
  useLayoutEffect(() => {
    const target = element.current;
    if (!active || target === null) return;
    const measure = (): void => {
      setSize((previous) =>
        previous?.width === target.clientWidth && previous.height === target.clientHeight
          ? previous
          : { width: target.clientWidth, height: target.clientHeight },
      );
    };
    const observer = new ResizeObserver(measure);
    observer.observe(target);
    return () => {
      observer.disconnect();
    };
  }, [element, active]);
  return active ? size : null;
}

/**
 * The thread of a discussion with the side chat shown beside it (SPEC-033 REQ-254). It holds no state of
 * its own about which side chat is shown (the window's discussions state does, as transient view state: D17);
 * it decides how it is shown and draws the parent thread and the side chat through the host's `renderThread`:
 * - as a floating card beside the discussions panel (`panel`) or over a discussion window (`window`);
 * - as a column in the margin of the expanded browser (`browser`), narrowing the reading column when the
 *   margin is too narrow;
 * - stacked, replacing the parent, where the card at its minimum size would cover the whole parent. The parent
 *   stays laid out underneath, so its scroll position and composer are kept; Back or Escape shows it at the
 *   parent message.
 * The side chat closes when the open thread changes to another discussion (D17).
 */
export function SideChatLayout({
  host,
  parentId,
  shown,
  panelRef,
  renderThread,
}: {
  host: SideChatHost;
  /** The open discussion, the side chat's parent. */
  parentId: string;
  /** The thread is on screen; a hidden panel hides its card too. */
  shown: boolean;
  /** For the `panel` host: the panel the card floats beside. */
  panelRef?: RefObject<HTMLElement | null>;
  renderThread: RenderThread;
}): ReactElement {
  const actions = useDiscussionActions();
  const { specificationId } = useDiscussionScope();
  const sideChatId = useSideChatId(parentId);
  const origin = useSideChatParent(specificationId, sideChatId);
  const unposted = useUnpostedDrafts().find((draft) => draft.id === sideChatId);
  const [size, saveSize] = useSideChatSize();
  const root = useRef<HTMLDivElement>(null);
  const probe = useRef<HTMLDivElement>(null);
  const [readingFailure, setReadingFailure] = useState<string | null>(null);
  const reportReadingFailure = useCallback((message: string) => {
    setReadingFailure(message);
  }, []);
  const columnStyle = useThreadColumnStyle(reportReadingFailure);
  const open = sideChatId !== null;

  const room = usePanelRoom(panelRef, open && host === "panel" && shown);
  const rootSize = useElementSize(root, open && host !== "panel");
  const probeSize = useElementSize(probe, open && host === "browser");

  let form: SideChatForm | null = null;
  let columnPadding = 0;
  if (open) {
    if (host === "panel") {
      if (room !== null) form = cardFits("panel", room.area) ? "card" : "stacked";
    } else if (host === "window") {
      if (rootSize !== null) form = cardFits("window", rootSize) ? "card" : "stacked";
    } else if (rootSize !== null && probeSize !== null) {
      const columns = browserColumns(rootSize.width, probeSize.width, size.width);
      form = columns.fits ? "column" : "stacked";
      if (columns.fits) columnPadding = columns.parentPaddingEnd;
    }
  }

  const [reveal, setReveal] = useState<{ messageId: string; excerpt: string; serial: number } | null>(null);
  // Each request has a serial of its own, so a repeated one for the same message is not taken for a stale one.
  const [revealCount, setRevealCount] = useState(0);
  const revealInParent = (parent: SideChatParent): void => {
    setRevealCount(revealCount + 1);
    setReveal({ messageId: parent.message_id, excerpt: parent.excerpt, serial: revealCount + 1 });
  };
  const parent = origin.kind === "sideChat" ? origin.parent : null;

  const parentSideChats = useMemo<ParentSideChats>(
    () => ({
      onStart: (messageId, excerpt) => actions.startSideChat(parentId, messageId, excerpt),
      onOpen: (conversationId) => {
        actions.showSideChat(parentId, conversationId);
      },
      reveal,
      onRevealed: (serial) => {
        setReveal((current) => (current?.serial === serial ? null : current));
      },
    }),
    [actions, parentId, reveal],
  );

  const sideChat: SideChatOfThread | undefined =
    form === null
      ? undefined
      : {
          form,
          parent,
          onClose: () => {
            actions.closeSideChat(parentId);
          },
          onBackToParent: () => {
            if (parent !== null) revealInParent(parent);
            actions.closeSideChat(parentId);
          },
          onRevealInParent: () => {
            if (parent !== null) revealInParent(parent);
          },
        };

  const sideChatThread =
    sideChatId === null || sideChat === undefined ? null : unposted !== undefined ? (
      <UnpostedDiscussion key={unposted.id} draft={unposted} panel={undefined} sideChat={sideChat} />
    ) : (
      renderThread(sideChatId, { shown: shown, sideChat })
    );

  const stacked = form === "stacked";
  const style = {
    ...columnStyle,
    "--side-chat-parent-padding": `${String(columnPadding)}px`,
  } as CSSProperties;
  return (
    <div
      ref={root}
      className="side-chat-layout"
      data-host={host}
      data-form={form ?? undefined}
      style={style}
      onKeyDown={(event) => {
        if (sideChat === undefined || !stacked) return;
        closeOnEscape(event, sideChat.onBackToParent);
      }}
    >
      {readingFailure !== null && (
        <div className="side-chat-notice">
          <InlineNotice
            onDismiss={() => {
              setReadingFailure(null);
            }}
          >
            {readingFailure}
          </InlineNotice>
        </div>
      )}
      <div className="side-chat-parent" inert={stacked}>
        {renderThread(parentId, { shown: shown && !stacked, sideChats: parentSideChats })}
      </div>
      {host === "browser" && open && <div ref={probe} className="side-chat-probe" aria-hidden="true" />}
      {form === "card" && sideChat !== undefined && host === "panel" && room !== null && (
        <SideChatCard
          placement={{
            host: "panel",
            container: room.container,
            right: room.right,
            bottom: room.bottom,
            area: room.area,
          }}
          size={size}
          onResize={saveSize}
          onClose={sideChat.onClose}
        >
          {sideChatThread}
        </SideChatCard>
      )}
      {form === "card" && sideChat !== undefined && host === "window" && rootSize !== null && (
        <SideChatCard
          placement={{ host: "window", area: rootSize }}
          size={size}
          onResize={saveSize}
          onClose={sideChat.onClose}
        >
          {sideChatThread}
        </SideChatCard>
      )}
      {form === "column" && sideChat !== undefined && rootSize !== null && (
        <SideChatColumn
          width={clampSideChatSize(size, { width: rootSize.width, height: rootSize.height }).width}
          maximumWidth={maximumColumnWidth(rootSize.width)}
          onResize={(width) => {
            saveSize({ width, height: size.height });
          }}
          onClose={sideChat.onClose}
        >
          {sideChatThread}
        </SideChatColumn>
      )}
      {stacked && <div className="side-chat-stacked">{sideChatThread}</div>}
    </div>
  );
}
