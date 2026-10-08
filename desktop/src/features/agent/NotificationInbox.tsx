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

import { commandShortcutLabel, useAppCommand } from "../../app/appCommands";
import { entityKeys } from "../../app/entityCache";
import { useEntityRevision } from "../../app/useEntityRevision";
import { useWorkbenchData } from "../../app/workbenchData";
import { Button, Icon, IconButton, useMinuteClock } from "../../components";
import { useAnchoredOverlay, useDismissOnOutsidePress } from "../../components/anchoredOverlay";
import { agentAction, agentRun, agentRunProposal } from "../../ipc/agentRuns";
import { specificationTitles } from "../../ipc/catalog";
import { describeFailure } from "../../ipc/host";
import { conversationSnapshot } from "../../ipc/discussions";
import { useComposerRegistry } from "../composer/ComposerSessions";
import { useDiscussions } from "../discussions/DiscussionsContext";
import {
  type AgentNotification,
  AgentNotificationStore,
  type NotificationsSnapshot,
  notificationAge,
} from "./agentNotifications";

import "./notifications.css";

const hostApi = { agentRun, agentAction, agentRunProposal, conversationSnapshot };

const notificationsShortcut = commandShortcutLabel("show_notifications");

/** The full date and time a result was recorded, for its row's tooltip. */
const recordedTime = new Intl.DateTimeFormat(undefined, { dateStyle: "medium", timeStyle: "medium" });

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
  const { view, selectedId, inline } = useDiscussions();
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

  // A discussion on screen (selected in the Discussions view, or its card open in Document) needs no
  // notification, and showing one dismisses the results it had.
  const shownId = view === "discussions" ? selectedId : null;
  const inlineId = view === "document" ? (inline?.conversationId ?? null) : null;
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
  dismiss: (id: string) => void;
} {
  const store = useContext(NotificationsContext);
  if (store === null) throw new Error("useAgentNotifications needs an AgentNotificationsProvider");
  const snapshot = useSyncExternalStore(store.subscribe, store.getSnapshot);
  const { clearAll, dismiss } = store;
  return useMemo(() => ({ snapshot, clearAll, dismiss }), [snapshot, clearAll, dismiss]);
}

const noTitles: ReadonlyMap<string, string> = new Map();

/**
 * The titles of every registered specification by id, for naming the inbox's rows, and why they
 * could not be read. Read while `enabled` (the list is open and has rows) and again on each
 * catalog change, so recording a result never depends on the catalog and a failed read loses no
 * result.
 */
function useSpecificationTitles(enabled: boolean): {
  titles: ReadonlyMap<string, string>;
  failure: string | null;
} {
  const catalogRevision = useEntityRevision(entityKeys.catalog);
  const [state, setState] = useState<{ titles: ReadonlyMap<string, string>; failure: string | null }>({
    titles: noTitles,
    failure: null,
  });
  useEffect(() => {
    if (!enabled) return;
    let current = true;
    specificationTitles().then(
      (titles) => {
        if (current) setState({ titles, failure: null });
      },
      (error: unknown) => {
        if (current) {
          setState({
            titles: noTitles,
            failure: `Specification names could not be read: ${describeFailure(error)}`,
          });
        }
      },
    );
    return () => {
      current = false;
    };
  }, [enabled, catalogRevision]);
  return state;
}

/**
 * The toolbar's bell (`agent.md` §9): the count of unread results, and a popover of 360 by at most
 * 360 listing each as what the agent produced and the discussion's title. Choosing one opens its
 * discussion and names its specification and how long ago it finished; Dismiss removes one result
 * and Clear all empties the list. Ctrl+Shift+N (`show_notifications`) opens or closes it. The popover is a non-modal dialog: Escape closes it and
 * returns focus to the bell, and focus leaving it closes it.
 */
export function NotificationBell({ onOpen }: { onOpen: (notification: AgentNotification) => void }) {
  const { snapshot, clearAll, dismiss } = useAgentNotifications();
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
  const toggle = useCallback(() => {
    if (open) close(true);
    else setOpen(true);
  }, [open, close]);
  useAppCommand("show_notifications", toggle);
  useAnchoredOverlay(open, popover, button, "end", 6);

  const titles = useSpecificationTitles(open && count > 0);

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
        shortcut={notificationsShortcut}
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
          tabIndex={-1}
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
          {titles.failure !== null && <p className="notification-failure">{titles.failure}</p>}
          {count === 0 ? (
            <div className="notification-empty">
              <Icon name="notifications" size={28} />
              <p className="notification-empty-title">No notifications</p>
              <p>Completed agent answers and suggestions appear here.</p>
            </div>
          ) : (
            <ul className="notification-list">
              {notifications.map((notification) => (
                <li key={notification.id} className="notification-item">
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
                      <NotificationMeta
                        notification={notification}
                        specificationTitle={titles.titles.get(notification.specificationId) ?? null}
                      />
                    </span>
                    <Icon name="disclosure" size={12} />
                  </button>
                  <IconButton
                    variant="borderless"
                    size="small"
                    label={`Dismiss notification: ${notification.title}`}
                    icon={<Icon name="close" size={12} />}
                    onClick={(event) => {
                      // Focus stays in the list: on the neighbouring row, else on the popover itself.
                      const item = event.currentTarget.closest("li");
                      const neighbour = item?.nextElementSibling ?? item?.previousElementSibling ?? null;
                      (
                        neighbour?.querySelector<HTMLElement>(".notification-row") ?? popover.current
                      )?.focus();
                      dismiss(notification.id);
                    }}
                  />
                </li>
              ))}
            </ul>
          )}
        </div>
      )}
    </span>
  );
}

/**
 * Which specification a result belongs to (`null` while the names are read, when they could not
 * be, or once its project is closed) and how long ago it finished, with its full date and time as
 * the tooltip. The age follows the window's minute clock.
 */
function NotificationMeta({
  notification,
  specificationTitle,
}: {
  notification: AgentNotification;
  specificationTitle: string | null;
}) {
  const now = useMinuteClock().getTime();
  const recorded = new Date(notification.recordedAt);
  return (
    <span className="notification-meta">
      {specificationTitle !== null && (
        <>
          <span className="notification-specification" translate="no">
            {specificationTitle}
          </span>
          <span aria-hidden="true">·</span>
        </>
      )}
      <time dateTime={recorded.toISOString()} title={recordedTime.format(recorded)}>
        {notificationAge(notification.recordedAt, now)}
      </time>
    </span>
  );
}
