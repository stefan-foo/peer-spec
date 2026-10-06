import {
  type KeyboardEvent,
  type ReactNode,
  createContext,
  useCallback,
  useContext,
  useEffect,
  useId,
  useMemo,
  useRef,
  useState,
  useSyncExternalStore,
} from "react";

import { useWorkbenchData } from "../../app/workbenchData";
import { Button, Icon, IconButton } from "../../components";
import { useAnchoredOverlay, useDismissOnOutsidePress } from "../../components/anchoredOverlay";
import { agentAction, agentRun, agentRunProposal } from "../../ipc/agentRuns";
import { conversationSnapshot } from "../../ipc/discussions";
import { useComposerRegistry } from "../composer/ComposerSessions";
import { useDiscussions } from "../discussions/DiscussionsContext";
import {
  type AgentNotification,
  AgentNotificationStore,
  type NotificationsSnapshot,
} from "./agentNotifications";

import "./notifications.css";

const hostApi = { agentRun, agentAction, agentRunProposal, conversationSnapshot };

const NotificationsContext = createContext<AgentNotificationStore | null>(null);

/**
 * The window's agent notification inbox (`agent.md` §9): follows the runs the change feed reports
 * and the turns this window starts, and drops the results of a discussion once one of its
 * presentations is open. Only the main window shows it; a discussion in a detached window cannot
 * tell the main window that it is open there.
 */
export function AgentNotificationsProvider({ children }: { children: ReactNode }) {
  const { cache } = useWorkbenchData();
  const registry = useComposerRegistry();
  const { panelOpen, selectedId, inline } = useDiscussions();
  const [store] = useState(() => new AgentNotificationStore(hostApi));

  useEffect(
    () =>
      cache.observeNotices((notices) => {
        store.observeRuns(notices);
      }),
    [cache, store],
  );
  useEffect(
    () =>
      registry.observePosted((_draftId, receipt) => {
        const action = receipt.action;
        if (action === "None") return;
        if (action.TurnStarted !== undefined) store.watch(action.TurnStarted.run_id);
        else if (action.StartedNewTurn !== undefined) store.watch(action.StartedNewTurn.run_id);
      }),
    [registry, store],
  );
  useEffect(
    () =>
      registry.observeAdmitted((_draftId, run) => {
        store.watch(run.run_id);
      }),
    [registry, store],
  );

  // A discussion that is open needs no notification, and opening one dismisses the results it had.
  const shownId = panelOpen ? selectedId : null;
  const inlineId = inline?.conversationId ?? null;
  useEffect(() => {
    store.setShown((conversationId) => conversationId === shownId || conversationId === inlineId);
    if (shownId !== null) store.clearFor(shownId);
    if (inlineId !== null) store.clearFor(inlineId);
  }, [store, shownId, inlineId]);

  return <NotificationsContext.Provider value={store}>{children}</NotificationsContext.Provider>;
}

/** The inbox and what the bell does with it. */
export function useAgentNotifications(): {
  snapshot: NotificationsSnapshot;
  clearAll: () => void;
} {
  const store = useContext(NotificationsContext);
  if (store === null) throw new Error("useAgentNotifications needs an AgentNotificationsProvider");
  const snapshot = useSyncExternalStore(store.subscribe, store.getSnapshot);
  const clearAll = useCallback(() => {
    store.clearAll();
  }, [store]);
  return useMemo(() => ({ snapshot, clearAll }), [snapshot, clearAll]);
}

/**
 * The toolbar's bell (`agent.md` §9): the count of unread results, and a popover of 360 by at most
 * 360 listing each as what the agent produced and the discussion's title. Choosing one opens its
 * discussion; Clear all empties the list. The popover is a non-modal dialog: Escape closes it and
 * returns focus to the bell, and focus leaving it closes it.
 */
export function NotificationBell({ onOpen }: { onOpen: (notification: AgentNotification) => void }) {
  const { snapshot, clearAll } = useAgentNotifications();
  const { notifications, failure } = snapshot;
  const [open, setOpen] = useState(false);
  const button = useRef<HTMLButtonElement>(null);
  const popover = useRef<HTMLDivElement>(null);
  const titleId = useId();
  const count = notifications.length;

  const close = useCallback((restoreFocus: boolean) => {
    setOpen(false);
    if (restoreFocus) button.current?.focus();
  }, []);
  const dismissOnOutside = useCallback(() => {
    setOpen(false);
  }, []);
  useDismissOnOutsidePress(open, popover, button, dismissOnOutside);
  useAnchoredOverlay(open, popover, button, "end", 6);

  // The first row, or Clear all when empty, takes focus when the popover opens.
  useEffect(() => {
    if (open) popover.current?.querySelector<HTMLElement>("button:not(:disabled)")?.focus();
  }, [open]);

  const onKeyDown = (event: KeyboardEvent<HTMLElement>) => {
    if (event.key === "Escape" && open) {
      event.preventDefault();
      event.stopPropagation();
      close(true);
    }
  };

  return (
    <span className="notification-bell" onKeyDown={onKeyDown}>
      <IconButton
        ref={button}
        variant="toolbar"
        label={count === 0 ? "Agent notifications" : `Agent notifications, ${String(count)} unread`}
        icon={
          <span className="notification-bell-icon">
            <Icon name="notifications" filled={count > 0} />
            {count > 0 && <span className="notification-count">{count}</span>}
          </span>
        }
        aria-haspopup="dialog"
        aria-expanded={open}
        onClick={() => {
          setOpen(!open);
        }}
      />
      {/* A new result is announced politely once; opening or clearing the list is not. */}
      <span className="notification-announcement" role="status">
        {snapshot.announcement}
      </span>
      {open && (
        <div
          ref={popover}
          className="notification-popover"
          role="dialog"
          aria-labelledby={titleId}
          onBlur={(event) => {
            const next = event.relatedTarget;
            if (
              next instanceof Node &&
              (popover.current?.contains(next) === true || button.current === next)
            ) {
              return;
            }
            // Focus moving to nothing (a click on a row that goes away) is not leaving.
            if (next !== null) setOpen(false);
          }}
        >
          <div className="notification-header">
            <h2 className="notification-title" id={titleId}>
              Notifications
            </h2>
            <Button size="small" disabled={count === 0} onClick={clearAll}>
              Clear all
            </Button>
          </div>
          {failure !== null && <p className="notification-failure">{failure}</p>}
          {count === 0 ? (
            <div className="notification-empty">
              <Icon name="notifications" size={28} />
              <p className="notification-empty-title">No notifications</p>
              <p>Completed agent answers and suggestions appear here.</p>
            </div>
          ) : (
            <ul className="notification-list">
              {notifications.map((notification) => (
                <li key={notification.id}>
                  <button
                    type="button"
                    className="notification-row"
                    onClick={() => {
                      close(false);
                      onOpen(notification);
                    }}
                  >
                    <span className="notification-dot" aria-hidden="true" />
                    <span className="notification-text">
                      <span className="notification-detail">{notification.detail}</span>
                      <span className="notification-subject">{notification.title}</span>
                    </span>
                    <Icon name="disclosure" size={12} />
                  </button>
                </li>
              ))}
            </ul>
          )}
        </div>
      )}
    </span>
  );
}
