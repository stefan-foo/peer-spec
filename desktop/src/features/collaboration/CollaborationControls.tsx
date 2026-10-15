import { type ReactElement, useCallback, useEffect, useRef, useState } from "react";

import { commandShortcutLabel, runAppCommand } from "../../app/appCommands";
import { entityKeys } from "../../app/entityCache";
import { useWorkbenchData } from "../../app/workbenchData";
import { Button, Icon, type MenuAction, MenuButton } from "../../components";
import type {
  CodeContextStatus,
  NearbyShare,
  PersonContext,
  PresenceStatus,
  ReplicaStatus,
} from "../../generated/bindings";
import { leaveShare, reconnectShare, setHostOpenFile, setReplicaOpenFile } from "../../ipc/collaboration";
import { describeFailure } from "../../ipc/host";
import { chooseAndLinkCheckout } from "./CodeContext";
import { firstChosenSpecification } from "../repositories/repositoryModel";
import type { OpenedWorktree } from "../repositories/WorktreeCheckoutDialog";
import { Avatar, type AvatarActions, AvatarRow } from "./Avatar";
import { codeNote, codeSummary, personFor } from "./codeContextModel";
import {
  type AvatarEntry,
  canReconnect,
  guestAvatars,
  hostAvatars,
  isSharedNow,
  linkLabel,
  shareStage,
} from "./collaborationModel";
import { GuestSharePopover } from "./GuestSharePopover";
import { JoinDialog } from "./JoinDialog";
import { useJoinRequests } from "./JoinRequests";
import { askingRequests, shareButtonTooltip } from "./joinRequestModel";
import { PeoplePopover } from "./PeoplePopover";
import { PersonCheckoutFlow, type PersonCheckoutRequest } from "./PersonCheckoutFlow";
import { type PersonCodeChoice, PersonCodeMenu } from "./PersonCodeMenu";
import { hasPersonCode } from "./personCodeModel";
import { ShareDialog } from "./ShareDialog";
import { useNearbyShares } from "./useNearbyShares";
import { usePresence } from "./usePresence";
import {
  useCodeContext,
  useCollaborationEnabled,
  useOwnKeyPin,
  useSavedDisplayName,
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
 * specification shows one trigger with the host, the link state when it is not Connected (Connecting…,
 * Reconnecting…, Paused, Left, Sharing ended) and the other people, which opens a popover with the
 * people and Reconnect and Leave ({@link GuestSharePopover}); Reconnect is also a button beside the
 * trigger while the link is paused. A specification that is not shared and not joined shows nothing,
 * so the single-user title bar is unchanged.
 *
 * Another person whose branch or commit is known has a code menu ({@link PersonCodeMenu}) in their
 * avatar's popover and their people row (on a guest, in the popover's rows, acting on the linked
 * checkout): Open ‹branch› in new worktree… and Switch to ‹branch› run here
 * ({@link PersonCheckoutFlow}), Copy branch name and Copy commit hash write the clipboard, and a
 * guest without a linked checkout links one. A worktree that opens is shown like one opened from
 * the Git dialog.
 *
 * It also reports the file the person has open to the core for the others' avatars. That signal
 * is advisory: a failure to send it is shown as the avatar row's tooltip and nothing else stops.
 */
export function CollaborationControls({
  specification,
  shownPath,
  onSelectSpecification,
  onShowProject,
}: {
  specification: { id: string; title: string } | null;
  /** The specification-relative path of the document the reader shows, or `null`. */
  shownPath: string | null;
  /** Shows a specification (the first chosen one of a worktree that opened from a code menu). */
  onSelectSpecification: (specificationId: string) => void;
  /** Shows a project's page (a worktree that opened from a code menu without a chosen specification). */
  onShowProject: (projectId: string) => void;
}): ReactElement | null {
  const enabled = useCollaborationEnabled();
  const selfName = useSavedDisplayName();
  const { sharing, reload } = useSharing(specification?.id ?? null);
  const presence = usePresence(specification?.id ?? null);
  const ownPin = useOwnKeyPin();
  const context = useCodeContext(specification?.id ?? null, presence);
  const joinRequests = useJoinRequests();
  const [open, setOpen] = useState<"dialog" | "people" | "review" | null>(null);
  const [menuOpen, setMenuOpen] = useState(false);
  const [joining, setJoining] = useState<string | null>(null);
  const [openFileFailure, setOpenFileFailure] = useState<string | null>(null);
  const [actionFailure, setActionFailure] = useState<string | null>(null);
  const [checkoutFlow, setCheckoutFlow] = useState<PersonCheckoutRequest | null>(null);
  const shareButton = useRef<HTMLButtonElement>(null);
  const { cache } = useWorkbenchData();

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

  // A code-menu choice: the Copy entries write the clipboard here; Open and Switch run the flow.
  const choosePersonCode = ({ action, person, checkout }: PersonCodeChoice) => {
    setActionFailure(null);
    if (action === "link") {
      if (specificationId === null) return;
      chooseAndLinkCheckout(specificationId).then(
        (linked) => {
          if (linked) reload();
        },
        (error: unknown) => {
          setActionFailure(`Could not link your checkout: ${describeFailure(error)}`);
        },
      );
      return;
    }
    if (action === "copyBranch" || action === "copyCommit") {
      const text = action === "copyBranch" ? person.branch : person.head;
      if (text === null) return;
      navigator.clipboard.writeText(text).catch((error: unknown) => {
        setActionFailure(`Could not copy: ${describeFailure(error)}`);
      });
      return;
    }
    if (checkout !== null) setCheckoutFlow({ action, person, checkout });
  };
  const personMenu: AvatarActions<AvatarEntry> = (entry, closePopover) => {
    const person = personFor(context, entry);
    if (specificationId === null || person === null || !hasPersonCode(person)) return null;
    return (
      <AvatarCodeMenu
        specificationId={specificationId}
        person={person}
        name={entry.name}
        onChoose={(choice) => {
          closePopover();
          choosePersonCode(choice);
        }}
      />
    );
  };
  // A worktree that opened is a new project, shown as when it opens from the Git dialog.
  const worktreeOpened = ({ result, paths }: OpenedWorktree) => {
    setCheckoutFlow(null);
    cache.refresh(entityKeys.catalog);
    const opened = result.catalog.projects.find((project) => project.id === result.project_id);
    const chosen = firstChosenSpecification(opened, paths);
    if (chosen === undefined) onShowProject(result.project_id);
    else onSelectSpecification(chosen.id);
  };
  const flow = checkoutFlow !== null && (
    <PersonCheckoutFlow
      request={checkoutFlow}
      onOpened={worktreeOpened}
      onSwitched={() => {
        cache.refresh(entityKeys.catalog);
      }}
      onClose={() => {
        setCheckoutFlow(null);
      }}
    />
  );

  if (specification === null || sharing === null) return null;

  if (replica !== null) {
    return (
      <div className="toolbar-group toolbar-group-sharing">
        <GuestControls
          replica={replica}
          presence={presence}
          context={context}
          selfName={selfName}
          ownPin={ownPin}
          avatarNote={openFileFailure}
          failure={actionFailure}
          onFailure={setActionFailure}
          onPersonCode={choosePersonCode}
        />
        {flow}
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
          <AvatarRow
            entries={withCode(hostAvatars(share, selfName, presence, ownPin), context)}
            actions={personMenu}
          />
        </span>
      )}
      {shown === "people" && share !== null && hosting && (
        <PeoplePopover
          specificationId={specification.id}
          share={share}
          context={context}
          anchor={shareButton}
          reload={reload}
          onClose={() => {
            setOpen(null);
          }}
          onSettings={() => {
            setOpen("dialog");
          }}
          onPersonCode={choosePersonCode}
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
      {flow}
      {actionFailure !== null && (
        <span className="toolbar-note" role="alert" title={actionFailure}>
          Could not complete
        </span>
      )}
    </div>
  );
}

/** A person's code menu in their avatar's popover, open from its button. */
function AvatarCodeMenu({
  specificationId,
  person,
  name,
  onChoose,
}: {
  specificationId: string;
  person: PersonContext;
  name: string;
  onChoose: (choice: PersonCodeChoice) => void;
}): ReactElement {
  const [open, setOpen] = useState(false);
  return (
    <PersonCodeMenu
      specificationId={specificationId}
      person={person}
      name={name}
      open={open}
      onOpenChange={setOpen}
      onChoose={onChoose}
    />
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
function withCode<Entry extends AvatarEntry>(entries: Entry[], context: CodeContextStatus | null): Entry[] {
  return entries.map((entry) => {
    const person = personFor(context, entry);
    return person === null ? entry : { ...entry, code: codeNote(person), codeSummary: codeSummary(person) };
  });
}

/** The joined specification's trigger and popover, and the Reconnect button while the link is paused. */
function GuestControls({
  replica,
  presence,
  context,
  selfName,
  ownPin,
  avatarNote,
  failure,
  onFailure,
  onPersonCode,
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
  onPersonCode: (choice: PersonCodeChoice) => void;
}): ReactElement {
  const [busy, setBusy] = useState(false);
  const [open, setOpen] = useState(false);
  const trigger = useRef<HTMLButtonElement>(null);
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
  const people = withCode(guestAvatars(replica, presence, selfName, ownPin), context);
  const host = people.find((person) => person.role === "Owner");
  const others = people.filter((person) => person !== host);
  const reconnectNow = () => {
    act(() => reconnectShare(replica.specification_id));
  };
  const leaveNow = () => {
    act(() => leaveShare(replica.specification_id));
  };
  const closePopover = useCallback(() => {
    setOpen(false);
  }, []);
  const label = `Shared by ${replica.host_label} · ${state} · You are a ${replica.role.toLowerCase()}`;
  const hoverTitle = avatarNote === null ? label : `${label} · Your open file is not shown: ${avatarNote}`;
  return (
    <>
      <Button
        ref={trigger}
        size="small"
        data-guest-trigger=""
        data-link={typeof replica.link === "object" ? "Reconnecting" : replica.link}
        aria-haspopup="dialog"
        aria-expanded={open}
        aria-label={label}
        title={open ? undefined : hoverTitle}
        onClick={() => {
          setOpen((shown) => !shown);
        }}
      >
        {host !== undefined && <Avatar entry={host} decorative />}
        <span className="guest-trigger-name">{replica.host_label}</span>
        {replica.link !== "Connected" && (
          <span className="guest-trigger-state">
            <span className="guest-trigger-dot" aria-hidden="true" />
            <span className="guest-trigger-state-label">{state}</span>
          </span>
        )}
        {others.length > 0 && <AvatarRow entries={others} decorative />}
        <Icon name="menu" size={9} />
      </Button>
      {canReconnect(replica.link) && (
        <Button
          size="small"
          data-state="reconnect"
          aria-label="Reconnect"
          disabled={busy}
          onClick={reconnectNow}
        >
          <Icon name="refresh" size={12} />
          <span className="guest-reconnect-label">Reconnect</span>
        </Button>
      )}
      {open && (
        <GuestSharePopover
          replica={replica}
          people={people}
          context={context}
          busy={busy}
          anchor={trigger}
          onReconnect={reconnectNow}
          onLeave={leaveNow}
          onPersonCode={onPersonCode}
          onClose={closePopover}
        />
      )}
      {failure !== null && (
        <span className="toolbar-note" role="alert" title={failure}>
          Could not complete
        </span>
      )}
    </>
  );
}
