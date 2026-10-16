import { type ReactElement, useCallback, useEffect, useRef, useState } from "react";

import { Button, InlineNotice, ModalDialog } from "../../components";
import type { JoinTarget, NearbyShare } from "../../generated/bindings";
import { beginJoin } from "../../ipc/collaboration";
import { describeFailure } from "../../ipc/host";
import { invitationLink, nearbyDetail, usableName } from "./collaborationModel";
import { type PendingJoin, cancelPendingJoin, followJoin, forgetJoin, usePendingJoin } from "./pendingJoin";
import { useNearbyShares } from "./useNearbyShares";
import { useCollaborationEnabled, useDisplayName } from "./useSharing";

import "./collaboration.css";

/**
 * The Join dialog (SPEC-018 REQ-112.2): the shares found nearby first (searched only while the
 * dialog is open), the invite link below them, and "Your name"; then the progress of the join:
 * Connecting, the code to compare with the host's screen (Codes differ cancels), and admitted. The
 * join is the window's ({@link usePendingJoin}), not the dialog's: closing the dialog leaves it to the
 * title bar's waiting chip, and the window opens the specification once joined
 * (`usePendingJoinFollower`). The dialog closes itself when the join it showed completes. The
 * pairing, the code and the admission are the core's.
 */
export function JoinDialog({
  onClose,
  nearbySession,
}: {
  onClose: () => void;
  /** Joins this nearby listing as soon as it is found and a name is usable (Join on Home and in the Share menu). */
  nearbySession?: string;
}): ReactElement {
  const enabled = useCollaborationEnabled();
  const displayName = useDisplayName();
  const pending = usePendingJoin();
  // The field shows the saved name or the suggestion until the person types their own.
  const [typedName, setTypedName] = useState<string | null>(null);
  const name = typedName ?? displayName.suggestion;
  const [link, setLink] = useState("");
  const [starting, setStarting] = useState(false);
  const [failure, setFailure] = useState<string | null>(null);
  const usable = usableName(name);
  const joining = useRef(false);
  // Back remounts the choices, but the nearby selection is attempted only once per dialog.
  const requestedNearby = useRef(false);

  // The join this dialog showed completed (the window forgot it): the specification opens.
  const showed = useRef<string | null>(null);
  useEffect(() => {
    if (pending !== null) showed.current = pending.id;
    else if (showed.current !== null) onClose();
  }, [pending, onClose]);

  const begin = useCallback(
    async (target: JoinTarget, hostName: string | null) => {
      if (usable === null || joining.current) return;
      joining.current = true;
      setStarting(true);
      setFailure(null);
      try {
        if (usable !== displayName.saved) await displayName.save(usable);
        followJoin(await beginJoin(target, usable), hostName);
      } catch (error: unknown) {
        setFailure(describeFailure(error));
      } finally {
        joining.current = false;
        setStarting(false);
      }
    },
    [usable, displayName],
  );

  const requestNearby = useCallback(
    (share: NearbyShare) => {
      if (requestedNearby.current) return;
      requestedNearby.current = true;
      void begin({ Nearby: { session: share.session } }, share.host_name);
    },
    [begin],
  );

  // A join in progress goes on behind the chip; a settled one has nothing left to show.
  const close = useCallback(() => {
    if (pending !== null && pending.view.kind === "failed") {
      showed.current = null;
      forgetJoin();
    }
    onClose();
  }, [pending, onClose]);

  const back = useCallback(() => {
    showed.current = null;
    forgetJoin();
  }, []);

  return (
    <ModalDialog title="Join a shared specification" onCancel={close} busy={starting} className="join-dialog">
      <div className="share-body">
        {enabled === false && (
          <InlineNotice severity="warning">
            Collaboration is off. Turn it on in Settings, then join.
          </InlineNotice>
        )}
        {pending === null ? (
          <JoinChoices
            active={enabled === true}
            name={name}
            onName={(value) => {
              setTypedName(value);
            }}
            link={link}
            onLink={setLink}
            canJoin={usable !== null && !starting}
            nearbySession={nearbySession}
            onRequestedNearby={requestNearby}
            onNearby={(share) => {
              void begin({ Nearby: { session: share.session } }, share.host_name);
            }}
            onLinkJoin={() => {
              const pasted = invitationLink(link);
              if (pasted !== null) void begin({ Invitation: { link: pasted } }, null);
            }}
          />
        ) : (
          <JoinProgress pending={pending} onBack={back} onClose={close} />
        )}
        {failure !== null && <InlineNotice>{failure}</InlineNotice>}
      </div>
      {pending === null && (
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
  nearbySession,
  onRequestedNearby,
  onNearby,
  onLinkJoin,
}: {
  active: boolean;
  name: string;
  onName: (name: string) => void;
  link: string;
  onLink: (link: string) => void;
  canJoin: boolean;
  nearbySession: string | undefined;
  onRequestedNearby: (share: NearbyShare) => void;
  onNearby: (share: NearbyShare) => void;
  onLinkJoin: () => void;
}): ReactElement {
  const nearby = useNearbyShares(active);
  // The listing the person chose on Home is joined once, as soon as it is found.
  const requestedShare = nearby.shares.find((share) => share.session === nearbySession);
  useEffect(() => {
    if (requestedShare === undefined || !canJoin) return;
    onRequestedNearby(requestedShare);
  }, [requestedShare, canJoin, onRequestedNearby]);
  return (
    <>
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
        <label htmlFor="join-link-field">Or paste an invite link</label>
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
    </>
  );
}

/** The progress of the window's join, with the one action that fits each step. */
function JoinProgress({
  pending,
  onBack,
  onClose,
}: {
  pending: PendingJoin;
  onBack: () => void;
  onClose: () => void;
}): ReactElement {
  const { view } = pending;
  const host = pending.hostName ?? "the host";
  return (
    <div className="join-progress" role="status" aria-live="polite">
      {view.kind === "connecting" && (
        <>
          <p className="join-step">Connecting to {host}…</p>
          <div className="dialog-actions">
            <Button onClick={cancelPendingJoin}>Cancel</Button>
            <Button variant="prominent" onClick={onClose}>
              Close
            </Button>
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
            <Button onClick={cancelPendingJoin}>Codes differ</Button>
            <Button variant="prominent" onClick={onClose}>
              Close
            </Button>
          </div>
        </>
      )}
      {view.kind === "waiting" && <p className="join-step">Admitted. Receiving the specification…</p>}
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
