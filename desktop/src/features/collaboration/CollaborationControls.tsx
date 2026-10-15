import { type ReactElement, useEffect, useRef, useState } from "react";

import { commandShortcutLabel, runAppCommand } from "../../app/appCommands";
import { Button, Icon, type MenuAction, MenuButton } from "../../components";
import type { CodeContextStatus, NearbyShare, PresenceStatus, ReplicaStatus } from "../../generated/bindings";
import { leaveShare, reconnectShare, setHostOpenFile, setReplicaOpenFile } from "../../ipc/collaboration";
import { describeFailure } from "../../ipc/host";
import { AvatarRow } from "./Avatar";
import { codeNote, personFor } from "./codeContextModel";
import {
  type AvatarEntry,
  canLeave,
  canReconnect,
  guestAvatars,
  hostAvatars,
  isSharedNow,
  linkLabel,
  shareStage,
} from "./collaborationModel";
import { JoinDialog } from "./JoinDialog";
import { useJoinRequests } from "./JoinRequests";
import { askingRequests, shareButtonTooltip } from "./joinRequestModel";
import { PeoplePopover } from "./PeoplePopover";
import { ShareDialog } from "./ShareDialog";
import { useNearbyShares } from "./useNearbyShares";
import { usePresence } from "./usePresence";
import {
  useCodeContext,
  useCollaborationEnabled,
  useDisplayName,
  useOwnKeyPin,
  useSharing,
} from "./useSharing";

import "./collaboration.css";

const joinShortcut = commandShortcutLabel("join_specification");

/**
 * The specification's sharing immediately after search in the title bar (SPEC-009 revision
 * 2026-10-10, "Names"; SPEC-018 REQ-111, REQ-112). A local specification with Collaboration on has
 * the Share split button: its main part opens the Share dialog, or the people popover while people
 * ask to join (then it takes the accent tint, a count badge and a tooltip naming the first
 * requester); its arrow opens the joining side (the shares found nearby while it is open, Join with
 * link… and Share this specification…). The avatar row of the people in it follows while it is
 * shared; who is connected and which file they view come from presence. A joined
 * specification shows who shares it, its link state (Connected, Reconnecting…, Paused, Sharing
 * ended), the avatar row, Reconnect when the link is paused and Leave. A specification that is
 * not shared and not joined shows nothing, so the single-user title bar is unchanged.
 *
 * It also reports the file the person has open to the core for the others' avatars. That signal
 * is advisory: a failure to send it is shown as the avatar row's tooltip and nothing else stops.
 */
export function CollaborationControls({
  specification,
  shownPath,
}: {
  specification: { id: string; title: string } | null;
  /** The specification-relative path of the document the reader shows, or `null`. */
  shownPath: string | null;
}): ReactElement | null {
  const enabled = useCollaborationEnabled();
  const displayName = useDisplayName();
  const { sharing, reload } = useSharing(specification?.id ?? null);
  const presence = usePresence(specification?.id ?? null);
  const ownPin = useOwnKeyPin(specification?.id ?? null);
  const context = useCodeContext(specification?.id ?? null, presence);
  const joinRequests = useJoinRequests();
  const [open, setOpen] = useState<"dialog" | "people" | "review" | null>(null);
  const [menuOpen, setMenuOpen] = useState(false);
  const [joining, setJoining] = useState<string | null>(null);
  const [openFileFailure, setOpenFileFailure] = useState<string | null>(null);
  const [actionFailure, setActionFailure] = useState<string | null>(null);
  const shareButton = useRef<HTMLButtonElement>(null);

  const share = sharing?.share ?? null;
  const replica = sharing?.replica ?? null;
  const specificationId = specification?.id ?? null;
  const hosting = replica === null && isSharedNow(share);
  const presenceTarget = replica !== null ? "guest" : hosting ? "host" : null;
  const connected = replica?.link === "Connected";
  const pending = hosting ? askingRequests(share.pending) : [];

  // Tell the core which file is open, whenever it changes or the share/link becomes live.
  useEffect(() => {
    if (specificationId === null || presenceTarget === null) return;
    if (presenceTarget === "guest" && !connected) return;
    let current = true;
    const report = presenceTarget === "guest" ? setReplicaOpenFile : setHostOpenFile;
    report(specificationId, shownPath).then(
      () => {
        if (current) setOpenFileFailure(null);
      },
      (error: unknown) => {
        if (current) setOpenFileFailure(describeFailure(error));
      },
    );
    return () => {
      current = false;
    };
  }, [specificationId, shownPath, presenceTarget, connected]);

  // Review on a toast or on Home opens this specification's people popover (or, once nobody asks
  // any more, its Share dialog).
  const { followReview } = joinRequests;
  useEffect(
    () =>
      specificationId === null
        ? undefined
        : followReview(specificationId, () => {
            setOpen("review");
          }),
    [followReview, specificationId],
  );

  if (specification === null || sharing === null) return null;

  if (replica !== null) {
    return (
      <div className="toolbar-group toolbar-group-sharing">
        <GuestControls
          replica={replica}
          presence={presence}
          context={context}
          selfName={displayName.saved}
          ownPin={ownPin}
          avatarNote={openFileFailure}
          failure={actionFailure}
          onFailure={setActionFailure}
        />
      </div>
    );
  }

  const stage = shareStage(share);
  if (enabled !== true && stage === "new") return null;
  const asking = pending.length > 0;
  const shown = open === "review" ? (asking ? "people" : "dialog") : open;
  const label = stage === "paused" ? "Share (paused)" : "Share";
  return (
    <div className="toolbar-group toolbar-group-sharing">
      <span className="share-split" data-attention={asking || undefined}>
        <Button
          ref={shareButton}
          size="small"
          data-state={
            asking ? "asking" : stage === "active" ? "shared" : stage === "paused" ? "paused" : undefined
          }
          aria-label={asking ? `${label}, ${String(pending.length)} asking to join` : label}
          aria-haspopup={asking ? "dialog" : undefined}
          aria-expanded={asking ? shown === "people" : undefined}
          title={shareButtonTooltip(pending, stage === "paused")}
          onClick={() => {
            setOpen(shown === "people" ? null : asking ? "people" : "dialog");
          }}
        >
          <Icon name="person" size={12} />
          <span className="share-button-label">{label}</span>
          {asking && (
            <span className="share-badge" aria-hidden="true">
              {pending.length}
            </span>
          )}
        </Button>
        <SharingMenu
          open={menuOpen}
          onOpenChange={setMenuOpen}
          onJoinNearby={(listing) => {
            setJoining(listing.session);
          }}
          onShare={() => {
            setOpen("dialog");
          }}
        />
      </span>
      {share !== null && hosting && (
        <span
          title={openFileFailure === null ? undefined : `Your open file is not shown: ${openFileFailure}`}
        >
          <AvatarRow entries={withCode(hostAvatars(share, displayName.saved, presence, ownPin), context)} />
        </span>
      )}
      {shown === "people" && share !== null && hosting && (
        <PeoplePopover
          specificationId={specification.id}
          share={share}
          presence={presence}
          hostName={displayName.saved ?? "You"}
          ownPin={ownPin}
          anchor={shareButton}
          reload={reload}
          onClose={() => {
            setOpen(null);
          }}
          onSettings={() => {
            setOpen("dialog");
          }}
        />
      )}
      {shown === "dialog" && (
        <ShareDialog
          specification={specification}
          onClose={() => {
            setOpen(null);
          }}
        />
      )}
      {joining !== null && (
        <JoinDialog
          nearbySession={joining}
          onClose={() => {
            setJoining(null);
          }}
        />
      )}
    </div>
  );
}

/**
 * The Share button's arrow (REQ-112.1): the shares found nearby, searched only while the menu is
 * open, each joining in the Join dialog; Join with link… (the app command) and Share this
 * specification….
 */
function SharingMenu({
  open,
  onOpenChange,
  onJoinNearby,
  onShare,
}: {
  open: boolean;
  onOpenChange: (open: boolean) => void;
  onJoinNearby: (listing: NearbyShare) => void;
  onShare: () => void;
}): ReactElement {
  const nearby = useNearbyShares(open);
  const actions: MenuAction[] = [
    {
      kind: "header",
      id: "nearby",
      label: nearby.shares.length === 0 ? "Nearby" : `Nearby · ${String(nearby.shares.length)}`,
    },
    ...(nearby.shares.length === 0
      ? [
          {
            id: "nearby-none",
            label: nearby.failure === null ? "Looking on this network…" : "Could not look nearby",
            disabled: true,
            onSelect: () => undefined,
          },
        ]
      : nearby.shares.map((listing) => ({
          id: `nearby:${listing.session}`,
          label: listing.title,
          description: `${listing.host_name} · ${listing.join_mode}`,
          detail: "Join",
          onSelect: () => {
            onJoinNearby(listing);
          },
        }))),
    {
      label: "Join with link…",
      separated: true,
      shortcut: joinShortcut,
      onSelect: () => {
        runAppCommand("join_specification");
      },
    },
    { label: "Share this specification…", onSelect: onShare },
  ];
  return (
    <MenuButton
      label="More sharing options"
      icon={<Icon name="menu" size={9} />}
      actions={actions}
      open={open}
      onOpenChange={onOpenChange}
    />
  );
}

/** Avatars with each person's checkout in the tooltip (D16), when the core reported one. */
function withCode(entries: AvatarEntry[], context: CodeContextStatus | null): AvatarEntry[] {
  return entries.map((entry) => {
    const person = personFor(context, entry);
    return person === null ? entry : { ...entry, code: codeNote(person) };
  });
}

/** The joined specification's indicator, avatars and its Reconnect and Leave actions. */
function GuestControls({
  replica,
  presence,
  context,
  selfName,
  ownPin,
  avatarNote,
  failure,
  onFailure,
}: {
  replica: ReplicaStatus;
  presence: PresenceStatus | null;
  context: CodeContextStatus | null;
  /** The name the person saved, which names and initials their own avatar. */
  selfName: string | null;
  /** This device's key pin, which colours their own avatar. */
  ownPin: string | null;
  avatarNote: string | null;
  failure: string | null;
  onFailure: (message: string | null) => void;
}): ReactElement {
  const [busy, setBusy] = useState(false);
  const [menuOpen, setMenuOpen] = useState(false);
  const act = (action: () => Promise<unknown>) => {
    setBusy(true);
    onFailure(null);
    action()
      .catch((error: unknown) => {
        onFailure(describeFailure(error));
      })
      .finally(() => {
        setBusy(false);
      });
  };
  const state = linkLabel(replica.link);
  const reconnect = canReconnect(replica.link);
  const leave = canLeave(replica.link);
  const reconnectNow = () => {
    act(() => reconnectShare(replica.specification_id));
  };
  const leaveNow = () => {
    act(() => leaveShare(replica.specification_id));
  };
  return (
    <>
      <span
        className="shared-by"
        data-link={typeof replica.link === "object" ? "Reconnecting" : replica.link}
        title={`Shared by ${replica.host_label} · ${state} · You are a ${replica.role.toLowerCase()}`}
      >
        <span className="shared-by-dot" aria-hidden="true" />
        <span className="shared-by-text">Shared by {replica.host_label}</span>
        <span className="shared-by-state">{state}</span>
      </span>
      <span title={avatarNote === null ? undefined : `Your open file is not shown: ${avatarNote}`}>
        <AvatarRow entries={withCode(guestAvatars(replica, presence, selfName, ownPin), context)} />
      </span>
      {/* Reconnect and Leave as buttons, or in one menu where the bar is narrow (TitleBar.css). */}
      <span className="shared-actions-inline">
        {reconnect && (
          <Button size="small" disabled={busy} onClick={reconnectNow}>
            Reconnect
          </Button>
        )}
        {leave && (
          <Button size="small" variant="borderless" disabled={busy} onClick={leaveNow}>
            Leave
          </Button>
        )}
      </span>
      {(reconnect || leave) && (
        <span className="shared-actions-menu">
          <MenuButton
            variant="toolbar"
            size="small"
            label="Sharing actions"
            icon={<Icon name="more" />}
            open={menuOpen}
            onOpenChange={setMenuOpen}
            actions={[
              ...(reconnect ? [{ label: "Reconnect", disabled: busy, onSelect: reconnectNow }] : []),
              ...(leave ? [{ label: "Leave", disabled: busy, onSelect: leaveNow }] : []),
            ]}
          />
        </span>
      )}
      {failure !== null && (
        <span className="toolbar-note" role="alert" title={failure}>
          Could not complete
        </span>
      )}
    </>
  );
}
