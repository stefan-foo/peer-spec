import {
  type ReactElement,
  type ReactNode,
  createContext,
  useCallback,
  useContext,
  useEffect,
  useMemo,
  useRef,
  useState,
} from "react";

import { entityKeys } from "../../app/entityCache";
import { useCoalescedRead } from "../../app/useCoalescedRead";
import { Button, Icon, IconButton } from "../../components";
import type { ShareStatus } from "../../generated/bindings";
import { pendingJoinCounts, shareStatus } from "../../ipc/collaboration";
import { hasHost } from "../../ipc/host";
import { requestWindowAttention } from "../../ipc/window";
import { useCatalog } from "../projects/useCatalog";
import { personStyle } from "./Avatar";
import { initials } from "./collaborationModel";
import { personColor } from "./personColor";
import {
  type JoinRequestEntry,
  announce,
  joinRequestEntries,
  pendingBySpecification,
  sameRequests,
} from "./joinRequestModel";

import "./collaboration.css";

/** The window's join requests across every specification it hosts (SPEC-018 REQ-111). */
export interface JoinRequestsState {
  /** Pending requests per specification, from `pending_join_counts`; a specification without any is absent. */
  pending: ReadonlyMap<string, number>;
  /** The pending requests with who sent them, for the toast and Home, in the core's order. */
  requests: ReadonlyArray<JoinRequestEntry>;
  /** Shows `specificationId` and opens its people popover (Review on the toast and on Home). */
  review: (specificationId: string) => void;
  /**
   * The Share button of `specificationId` follows Review: `open` runs once for each Review of it,
   * also for one asked before the button was shown (the specification was not open yet). Returns
   * the unsubscribe.
   */
  followReview: (specificationId: string, open: () => void) => () => void;
  /**
   * The people popover of `specificationId` is open: its requests are in front of the person, so
   * their toasts leave and stay away instead of covering it. Returns the call that ends it.
   */
  peopleShown: (specificationId: string) => () => void;
}

const JoinRequestsContext = createContext<JoinRequestsState | null>(null);

/** How long a join toast stays when nobody acts on it; the request itself stays in the popover and on Home. */
const toastMilliseconds = 12_000;

/**
 * Follows the join requests of every specification this window hosts: `pending_join_counts` on each
 * `ShareChanged` notice (`entityKeys.joinRequests`), then the share status of only the specifications
 * that have requests, for the requesters' names. It shares them with the Share button, the sidebar
 * and Home, and announces each new request once for the window's lifetime: a toast that never takes
 * focus, and the taskbar or Dock's attention while the window is not focused (REQ-111.4, .6).
 * `onOpenSpecification` shows a specification for Review.
 */
export function JoinRequestsProvider({
  onOpenSpecification,
  children,
}: {
  onOpenSpecification: (specificationId: string) => void;
  children: ReactNode;
}): ReactElement {
  const [pending, setPending] = useState<ReadonlyMap<string, number>>(new Map());
  const [requests, setRequests] = useState<ReadonlyArray<JoinRequestEntry>>([]);
  const [peopleOpen, setPeopleOpen] = useState<string | null>(null);
  // A Review asked for a specification whose Share button is not shown yet, and the shown buttons.
  const unanswered = useRef<string | null>(null);
  const reviewers = useRef(new Map<string, () => void>());
  const read = useCallback(async (_id: string, isCurrent: () => boolean) => {
    try {
      const counts = pendingBySpecification(await pendingJoinCounts());
      const shares = await Promise.all([...counts.keys()].map((id) => shareStatus(id)));
      if (!isCurrent()) return;
      setPending((held) => (sameCounts(held, counts) ? held : counts));
      const entries = joinRequestEntries(shares.filter((share): share is ShareStatus => share !== null));
      setRequests((held) => (sameRequests(held, entries) ? held : entries));
    } catch {
      // Requests are advisory here: the Share dialog shows the share and its failure itself.
    }
  }, []);
  useCoalescedRead(hasHost() ? "join-requests" : null, joinRequestsKey, read);
  const review = useCallback(
    (specificationId: string) => {
      const open = reviewers.current.get(specificationId);
      unanswered.current = open === undefined ? specificationId : null;
      onOpenSpecification(specificationId);
      open?.();
    },
    [onOpenSpecification],
  );
  const followReview = useCallback((specificationId: string, open: () => void) => {
    reviewers.current.set(specificationId, open);
    if (unanswered.current === specificationId) {
      unanswered.current = null;
      open();
    }
    return () => {
      if (reviewers.current.get(specificationId) === open) reviewers.current.delete(specificationId);
    };
  }, []);
  const peopleShown = useCallback((specificationId: string) => {
    setPeopleOpen(specificationId);
    return () => {
      setPeopleOpen((open) => (open === specificationId ? null : open));
    };
  }, []);
  const state = useMemo(
    () => ({ pending, requests, review, followReview, peopleShown }),
    [pending, requests, review, followReview, peopleShown],
  );
  return (
    <JoinRequestsContext.Provider value={state}>
      {children}
      <JoinRequestToasts requests={requests} peopleOpen={peopleOpen} onReview={review} />
    </JoinRequestsContext.Provider>
  );
}

const joinRequestsKey = (): string => entityKeys.joinRequests;

function sameCounts(first: ReadonlyMap<string, number>, second: ReadonlyMap<string, number>): boolean {
  return first.size === second.size && [...first].every(([id, count]) => second.get(id) === count);
}

/** The window's join requests; needs {@link JoinRequestsProvider} above. */
export function useJoinRequests(): JoinRequestsState {
  const state = useContext(JoinRequestsContext);
  if (state === null) throw new Error("useJoinRequests needs a JoinRequestsProvider");
  return state;
}

/**
 * One toast per new request, in the corner under the title bar. A request is announced once for the
 * window's lifetime (`announce`), and while the window is not focused it also asks for the taskbar or
 * Dock's attention. A toast leaves when its request does (admitted, declined, expired), on close, or
 * after a while; it is a status, so it never takes focus. While a specification's people popover is
 * open (`peopleOpen`) its requests are in front of the person already, so they get no toast.
 */
function JoinRequestToasts({
  requests,
  peopleOpen,
  onReview,
}: {
  requests: ReadonlyArray<JoinRequestEntry>;
  peopleOpen: string | null;
  onReview: (specificationId: string) => void;
}): ReactElement | null {
  const seen = useRef<ReadonlySet<string>>(new Set());
  const [shown, setShown] = useState<ReadonlyArray<JoinRequestEntry>>([]);
  useEffect(() => {
    const { fresh, seen: next } = announce(requests, seen.current);
    seen.current = next;
    const open = new Set(requests.map((entry) => entry.key));
    const covered = (entry: JoinRequestEntry) => entry.specificationId === peopleOpen;
    const toasts = fresh.filter((entry) => !covered(entry));
    setShown((held) => {
      const kept = held.filter((entry) => open.has(entry.key) && !covered(entry));
      return toasts.length === 0 && kept.length === held.length ? held : [...kept, ...toasts];
    });
    if (toasts.length > 0 && !document.hasFocus()) void requestWindowAttention().catch(() => undefined);
  }, [requests, peopleOpen]);
  const dismiss = useCallback((key: string) => {
    setShown((held) => held.filter((entry) => entry.key !== key));
  }, []);
  if (shown.length === 0) return null;
  return (
    <div className="join-toasts" data-tauri-drag-region="false">
      {shown.map((entry) => (
        <JoinRequestToast key={entry.key} entry={entry} onReview={onReview} onDismiss={dismiss} />
      ))}
    </div>
  );
}

/** "‹Name› wants to join", the specification, Review and close. */
function JoinRequestToast({
  entry,
  onReview,
  onDismiss,
}: {
  entry: JoinRequestEntry;
  onReview: (specificationId: string) => void;
  onDismiss: (key: string) => void;
}): ReactElement {
  const title = useSpecificationTitle(entry.specificationId);
  useEffect(() => {
    const timer = window.setTimeout(() => {
      onDismiss(entry.key);
    }, toastMilliseconds);
    return () => {
      window.clearTimeout(timer);
    };
  }, [entry.key, onDismiss]);
  return (
    <div className="join-toast" role="status">
      <span
        className="avatar join-toast-avatar"
        aria-hidden="true"
        style={personStyle(personColor(entry.request.pin))}
      >
        <span className="avatar-initials">{initials(entry.request.label)}</span>
      </span>
      <span className="join-toast-text">
        <span className="join-toast-title">{entry.request.label} wants to join</span>
        {title !== null && <span className="join-toast-detail">{title}</span>}
      </span>
      <Button
        size="small"
        onClick={() => {
          onDismiss(entry.key);
          onReview(entry.specificationId);
        }}
      >
        Review
      </Button>
      <IconButton
        size="small"
        label="Close"
        icon={<Icon name="close" size={10} />}
        onClick={() => {
          onDismiss(entry.key);
        }}
      />
    </div>
  );
}

/** A specification's title from the catalog, or `null` while it is not known. */
export function useSpecificationTitle(specificationId: string): string | null {
  const { presentation } = useCatalog("");
  return useMemo(() => {
    if (presentation === null) return null;
    const all = [
      ...presentation.projects.flatMap((project) => project.specifications),
      ...presentation.standalone_specs,
    ];
    return all.find((specification) => specification.id === specificationId)?.title ?? null;
  }, [presentation, specificationId]);
}
