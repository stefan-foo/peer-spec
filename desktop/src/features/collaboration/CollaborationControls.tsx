import { type ReactElement, useEffect, useState } from "react";

import { Button, Icon, MenuButton } from "../../components";
import type { CodeContextStatus, ReplicaStatus } from "../../generated/bindings";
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
import { ShareDialog } from "./ShareDialog";
import { useCodeContext, useCollaborationEnabled, useDisplayName, useSharing } from "./useSharing";

import "./collaboration.css";

/**
 * The specification's sharing immediately after search in the title bar (SPEC-009 revision
 * 2026-10-10, "Names"). A local specification with Collaboration on has a Share button that opens
 * the Share dialog, followed by the avatar row of the people in it while it is shared. A joined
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
  const { sharing } = useSharing(specification?.id ?? null);
  const context = useCodeContext(specification?.id ?? null);
  const [open, setOpen] = useState(false);
  const [openFileFailure, setOpenFileFailure] = useState<string | null>(null);
  const [actionFailure, setActionFailure] = useState<string | null>(null);

  const share = sharing?.share ?? null;
  const replica = sharing?.replica ?? null;
  const specificationId = specification?.id ?? null;
  const hosting = replica === null && isSharedNow(share);
  const presenceTarget = replica !== null ? "guest" : hosting ? "host" : null;
  const connected = replica?.link === "Connected";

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

  if (specification === null || sharing === null) return null;

  if (replica !== null) {
    return (
      <div className="toolbar-group toolbar-group-sharing">
        <GuestControls
          replica={replica}
          context={context}
          avatarNote={openFileFailure}
          failure={actionFailure}
          onFailure={setActionFailure}
        />
      </div>
    );
  }

  const stage = shareStage(share);
  if (enabled !== true && stage === "new") return null;
  return (
    <div className="toolbar-group toolbar-group-sharing">
      <Button
        size="small"
        data-state={stage === "active" ? "shared" : stage === "paused" ? "paused" : undefined}
        aria-label={stage === "paused" ? "Share (paused)" : "Share"}
        title={stage === "paused" ? "Sharing is paused" : "Share this specification"}
        onClick={() => {
          setOpen(true);
        }}
      >
        <Icon name="person" size={12} />
        <span className="share-button-label">{stage === "paused" ? "Share (paused)" : "Share"}</span>
      </Button>
      {share !== null && hosting && (
        <span
          title={openFileFailure === null ? undefined : `Your open file is not shown: ${openFileFailure}`}
        >
          <AvatarRow entries={withCode(hostAvatars(share, displayName.saved), context)} />
        </span>
      )}
      {open && (
        <ShareDialog
          specification={specification}
          onClose={() => {
            setOpen(false);
          }}
        />
      )}
    </div>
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
  context,
  avatarNote,
  failure,
  onFailure,
}: {
  replica: ReplicaStatus;
  context: CodeContextStatus | null;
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
        <AvatarRow entries={withCode(guestAvatars(replica), context)} />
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
