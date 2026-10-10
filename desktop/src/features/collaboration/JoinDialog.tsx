import { type ReactElement, useCallback, useEffect, useRef, useState } from "react";

import { Button, InlineNotice, ModalDialog } from "../../components";
import type { JoinId, JoinTarget, NearbyShare } from "../../generated/bindings";
import {
  beginJoin,
  cancelJoin,
  joinStatus,
  nearbyShares,
  startNearbyBrowse,
  stopNearbyBrowse,
} from "../../ipc/collaboration";
import { describeFailure } from "../../ipc/host";
import {
  invitationLink,
  joinSettled,
  joinView,
  nearbyDetail,
  usableName,
  type JoinView,
} from "./collaborationModel";
import { useCollaborationEnabled, useDisplayName } from "./useSharing";

import "./collaboration.css";

/** How often the nearby list and a join in progress are read while the dialog is open. */
const nearbyPollMilliseconds = 1000;
const joinPollMilliseconds = 500;

/** A join the dialog started: what it was for, and its identity in the core. */
interface StartedJoin {
  id: JoinId;
  /** The host's name when the person chose a nearby listing; none for an invitation link. */
  hostName: string | null;
}

/**
 * The Join dialog (SPEC-009 revision 2026-10-10, "Names"): "Your name", the shares found nearby
 * (searched only while the dialog is open), and Join with link; then the progress of the join:
 * Connecting, the code to compare with the host's screen (Codes differ cancels), waiting for the
 * host to admit, and Joined, which opens the specification. The pairing, the code and the
 * admission are the core's; the dialog only follows `join_status` while a join is in progress.
 */
export function JoinDialog({
  onClose,
  onJoined,
}: {
  onClose: () => void;
  /** The join completed: the specification now exists in the catalog. */
  onJoined: (specificationId: string) => void;
}): ReactElement {
  const enabled = useCollaborationEnabled();
  const displayName = useDisplayName();
  // The field shows the saved name or the suggestion until the person types their own.
  const [typedName, setTypedName] = useState<string | null>(null);
  const name = typedName ?? displayName.suggestion;
  const [link, setLink] = useState("");
  const [started, setStarted] = useState<StartedJoin | null>(null);
  const [starting, setStarting] = useState(false);
  const [failure, setFailure] = useState<string | null>(null);
  const usable = usableName(name);

  const begin = useCallback(
    async (target: JoinTarget, hostName: string | null) => {
      if (usable === null) return;
      setStarting(true);
      setFailure(null);
      try {
        if (usable !== displayName.saved) await displayName.save(usable);
        setStarted({ id: await beginJoin(target, usable), hostName });
      } catch (error: unknown) {
        setFailure(describeFailure(error));
      } finally {
        setStarting(false);
      }
    },
    [usable, displayName],
  );

  const close = useCallback(() => {
    if (started !== null) void cancelJoin(started.id).catch(() => undefined);
    onClose();
  }, [started, onClose]);

  return (
    <ModalDialog title="Join a shared specification" onCancel={close} busy={starting} className="join-dialog">
      <div className="share-body">
        {enabled === false && (
          <InlineNotice severity="warning">
            Collaboration is off. Turn it on in Settings, then join.
          </InlineNotice>
        )}
        {started === null ? (
          <JoinChoices
            active={enabled === true}
            name={name}
            onName={(value) => {
              setTypedName(value);
            }}
            link={link}
            onLink={setLink}
            canJoin={usable !== null && !starting}
            onNearby={(share) => {
              void begin({ Nearby: { session: share.session } }, share.host_name);
            }}
            onLinkJoin={() => {
              const pasted = invitationLink(link);
              if (pasted !== null) void begin({ Invitation: { link: pasted } }, null);
            }}
          />
        ) : (
          <JoinProgress
            started={started}
            onJoined={onJoined}
            onBack={() => {
              setStarted(null);
            }}
          />
        )}
        {failure !== null && <InlineNotice>{failure}</InlineNotice>}
      </div>
      {started === null && (
        <div className="dialog-actions">
          <Button disabled={starting} onClick={close}>
            Cancel
          </Button>
        </div>
      )}
    </ModalDialog>
  );
}

/** The fields and the nearby list before a join starts. */
function JoinChoices({
  active,
  name,
  onName,
  link,
  onLink,
  canJoin,
  onNearby,
  onLinkJoin,
}: {
  active: boolean;
  name: string;
  onName: (name: string) => void;
  link: string;
  onLink: (link: string) => void;
  canJoin: boolean;
  onNearby: (share: NearbyShare) => void;
  onLinkJoin: () => void;
}): ReactElement {
  const nearby = useNearbyShares(active);
  return (
    <>
      <label className="dialog-field">
        <span>Your name</span>
        <input
          type="text"
          autoComplete="off"
          value={name}
          onChange={(event) => {
            onName(event.target.value);
          }}
        />
      </label>
      <section className="share-section" aria-labelledby="join-nearby-title">
        <h3 id="join-nearby-title" className="share-section-title">
          Nearby
        </h3>
        {nearby.failure !== null && <InlineNotice>{nearby.failure}</InlineNotice>}
        {nearby.shares.length === 0 ? (
          <p className="share-empty" role="status">
            {active ? "Looking for shared specifications on this network…" : "Not searching."}
          </p>
        ) : (
          <ul className="join-nearby">
            {nearby.shares.map((share) => (
              <li key={share.session} className="join-nearby-row">
                <span className="share-person-name">
                  {share.title}
                  <span className="share-person-detail">
                    {nearbyDetail(share.host_name, share.join_mode, share.known_host)}
                  </span>
                </span>
                <Button
                  size="small"
                  disabled={!canJoin}
                  aria-label={`Join ${share.title}`}
                  onClick={() => {
                    onNearby(share);
                  }}
                >
                  Join
                </Button>
              </li>
            ))}
          </ul>
        )}
      </section>
      <form
        className="dialog-field"
        onSubmit={(event) => {
          event.preventDefault();
          if (canJoin) onLinkJoin();
        }}
      >
        <label htmlFor="join-link-field">Join with link</label>
        <div className="dialog-field-row">
          <input
            id="join-link-field"
            type="text"
            autoComplete="off"
            spellCheck={false}
            placeholder="Paste an invite link"
            value={link}
            onChange={(event) => {
              onLink(event.target.value);
            }}
          />
          <Button submit disabled={!canJoin || invitationLink(link) === null}>
            Join
          </Button>
        </div>
      </form>
    </>
  );
}

/**
 * The shares found nearby, polled about once a second while `active` and the dialog is open. The
 * search starts when the dialog opens and stops when it closes; nothing is searched otherwise.
 */
function useNearbyShares(active: boolean): { shares: NearbyShare[]; failure: string | null } {
  const [shares, setShares] = useState<NearbyShare[]>([]);
  const [failure, setFailure] = useState<string | null>(null);
  useEffect(() => {
    if (!active) return;
    let current = true;
    let timer: number | undefined;
    const poll = () => {
      nearbyShares().then(
        (found) => {
          if (!current) return;
          setShares(found);
          timer = window.setTimeout(poll, nearbyPollMilliseconds);
        },
        (error: unknown) => {
          if (current) setFailure(describeFailure(error));
        },
      );
    };
    startNearbyBrowse().then(
      () => {
        if (current) poll();
      },
      (error: unknown) => {
        if (current) setFailure(describeFailure(error));
      },
    );
    return () => {
      current = false;
      window.clearTimeout(timer);
      void stopNearbyBrowse().catch(() => undefined);
    };
  }, [active]);
  return { shares, failure };
}

/**
 * Follows a started join with `join_status` until it settles. A settled join is never polled
 * again: Joined is reported once through `onJoined`.
 */
function useJoinView(id: JoinId, onJoined: (specificationId: string) => void): JoinView {
  const [view, setView] = useState<JoinView>({ kind: "connecting" });
  const announced = useRef(false);
  const latestJoined = useRef(onJoined);
  useEffect(() => {
    latestJoined.current = onJoined;
  });
  useEffect(() => {
    let current = true;
    let timer: number | undefined;
    const poll = () => {
      joinStatus(id).then(
        (status) => {
          if (!current) return;
          const next = joinView(status);
          setView(next);
          if (next.kind === "joined" && !announced.current) {
            announced.current = true;
            latestJoined.current(next.specificationId);
          }
          if (!joinSettled(next)) timer = window.setTimeout(poll, joinPollMilliseconds);
        },
        (error: unknown) => {
          if (current) setView({ kind: "failed", message: describeFailure(error), cancelled: false });
        },
      );
    };
    poll();
    return () => {
      current = false;
      window.clearTimeout(timer);
    };
  }, [id]);
  return view;
}

/** The progress of a join, with the one action that fits each step. */
function JoinProgress({
  started,
  onJoined,
  onBack,
}: {
  started: StartedJoin;
  onJoined: (specificationId: string) => void;
  onBack: () => void;
}): ReactElement {
  const view = useJoinView(started.id, onJoined);
  const host = started.hostName ?? "the host";
  const cancel = () => {
    void cancelJoin(started.id).catch(() => undefined);
  };
  return (
    <div className="join-progress" role="status" aria-live="polite">
      {view.kind === "connecting" && (
        <>
          <p className="join-step">Connecting to {host}…</p>
          <div className="dialog-actions">
            <Button onClick={cancel}>Cancel</Button>
          </div>
        </>
      )}
      {view.kind === "compare" && (
        <>
          <p className="join-step">Check that {host} sees the same code:</p>
          <p className="share-code-digits join-code" aria-label={`Code ${view.code}`}>
            {view.code}
          </p>
          <div className="dialog-actions">
            <Button onClick={cancel}>Codes differ</Button>
          </div>
        </>
      )}
      {view.kind === "waiting" && (
        <>
          <p className="join-step">Waiting for {host} to admit you…</p>
          <div className="dialog-actions">
            <Button onClick={cancel}>Cancel</Button>
          </div>
        </>
      )}
      {view.kind === "joined" && <p className="join-step">Joined. Opening the specification…</p>}
      {view.kind === "failed" && (
        <>
          <InlineNotice severity={view.cancelled ? "information" : "error"}>{view.message}</InlineNotice>
          <div className="dialog-actions">
            <Button variant="prominent" onClick={onBack}>
              Back
            </Button>
          </div>
        </>
      )}
    </div>
  );
}
