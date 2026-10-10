import { type ReactElement, useCallback, useState } from "react";

import { Button, InfoButton, InlineNotice, ModalDialog, PopUpButton, Switch } from "../../components";
import type {
  GeneralAccess,
  JoinMode,
  MemberRole,
  SharePerson,
  ShareRequest,
  ShareStatus,
} from "../../generated/bindings";
import {
  admitShareRequest,
  createShareInvitation,
  declineShareRequest,
  resumeSharing,
  setShareAccess,
  setShareOptions,
  shareSpecification,
  showShareCode,
  stopSharing,
} from "../../ipc/collaboration";
import { describeFailure } from "../../ipc/host";
import {
  generalAccessOptions,
  joinModeExplanation,
  joinModeOptions,
  shareStage,
  usableName,
} from "./collaborationModel";
import { PeopleWithAccess, PendingRequests } from "./ShareSections";
import { useDisplayName, useSharing } from "./useSharing";

import "./collaboration.css";

/** The specification a dialog is about. */
export interface SharedSpecification {
  id: string;
  title: string;
}

/**
 * The Share dialog of one specification (SPEC-009 revision 2026-10-10, "Names"): before the first
 * share the choices of a new share; while shared the people with access, requests to join, General
 * access, the invite link and Stop sharing; while paused, Resume sharing. Every rule (who may
 * join, which roles exist, when Admit is allowed) is the core's; the dialog calls it and shows
 * what the core reports.
 */
export function ShareDialog({
  specification,
  onClose,
}: {
  specification: SharedSpecification;
  onClose: () => void;
}): ReactElement {
  const { sharing, reload } = useSharing(specification.id);
  const displayName = useDisplayName();
  const share = sharing?.share ?? null;
  const stage = shareStage(share);
  const [busy, setBusy] = useState(false);
  const [failure, setFailure] = useState<string | null>(null);

  // One core action at a time; the share is read again after it, and a failure stays visible.
  const run = useCallback(
    async (action: () => Promise<unknown>): Promise<boolean> => {
      setBusy(true);
      setFailure(null);
      try {
        await action();
        reload();
        return true;
      } catch (error: unknown) {
        setFailure(describeFailure(error));
        return false;
      } finally {
        setBusy(false);
      }
    },
    [reload],
  );

  return (
    <ModalDialog
      title={`Share "${specification.title}"`}
      onCancel={onClose}
      busy={busy}
      className="share-dialog"
    >
      <div className="share-body">
        {sharing === null && <p className="dialog-note">Reading the sharing of this specification…</p>}
        {sharing?.failure != null && <InlineNotice>{sharing.failure}</InlineNotice>}
        {sharing !== null && stage === "new" && (
          <NewShare
            specificationId={specification.id}
            savedName={displayName.saved}
            suggestion={displayName.suggestion}
            saveName={displayName.save}
            busy={busy}
            run={run}
            onClose={onClose}
          />
        )}
        {share !== null && stage === "paused" && (
          <PausedShare specificationId={specification.id} busy={busy} run={run} onClose={onClose} />
        )}
        {share !== null && stage === "active" && (
          <ActiveShare
            specificationId={specification.id}
            share={share}
            hostName={displayName.saved ?? "You"}
            busy={busy}
            run={run}
            onClose={onClose}
          />
        )}
        {failure !== null && <InlineNotice>{failure}</InlineNotice>}
      </div>
    </ModalDialog>
  );
}

type Run = (action: () => Promise<unknown>) => Promise<boolean>;

/** A labelled row of the dialog: the label with an optional info icon, the control at the end. */
function ShareRow({
  label,
  info,
  children,
}: {
  label: string;
  info?: { title: string; details: string };
  children: ReactElement;
}): ReactElement {
  return (
    <div className="share-row">
      <span className="share-row-label">
        {label}
        {info !== undefined && <InfoButton title={info.title} details={info.details} />}
      </span>
      <div className="share-row-control">{children}</div>
    </div>
  );
}

/** The choices of a new share, before anything is started. */
function NewShare({
  specificationId,
  savedName,
  suggestion,
  saveName,
  busy,
  run,
  onClose,
}: {
  specificationId: string;
  savedName: string | null;
  suggestion: string;
  saveName: (name: string) => Promise<void>;
  busy: boolean;
  run: Run;
  onClose: () => void;
}): ReactElement {
  // The field shows the saved name or the suggestion until the person types their own.
  const [typedName, setTypedName] = useState<string | null>(null);
  const name = typedName ?? suggestion;
  const [generalAccess, setGeneralAccess] = useState<GeneralAccess>("PeopleWithAccess");
  const [joinMode, setJoinMode] = useState<JoinMode>("secured");
  const [autoApply, setAutoApply] = useState(true);
  const [includeExisting, setIncludeExisting] = useState(false);
  const usable = usableName(name);

  const start = () => {
    if (usable === null) return;
    void run(async () => {
      if (usable !== savedName) await saveName(usable);
      await shareSpecification(specificationId, {
        general_access: generalAccess,
        join_mode: joinMode,
        auto_apply: autoApply,
        host_label: usable,
        include_existing_discussions: includeExisting,
      });
    });
  };

  return (
    <form
      className="dialog-form"
      onSubmit={(event) => {
        event.preventDefault();
        start();
      }}
    >
      <label className="dialog-field">
        <span>Your name</span>
        <input
          type="text"
          autoComplete="off"
          value={name}
          disabled={busy}
          onChange={(event) => {
            setTypedName(event.target.value);
          }}
        />
      </label>
      <ShareRow label="General access">
        <PopUpButton<GeneralAccess>
          label="General access"
          options={generalAccessOptions}
          value={generalAccess}
          disabled={busy}
          onChange={setGeneralAccess}
        />
      </ShareRow>
      <ShareRow label="Join mode" info={{ title: "About join modes", details: joinModeExplanation }}>
        <PopUpButton<JoinMode>
          label="Join mode"
          options={joinModeOptions}
          value={joinMode}
          disabled={busy}
          onChange={setJoinMode}
        />
      </ShareRow>
      <ShareRow
        label="Apply agent edits automatically"
        info={{
          title: "About applying agent edits",
          details:
            "An Editor's agent edit is applied at once when the files it changed are unchanged since the edit began. Otherwise it is refused and the agent runs again on the latest version. Every applied change names the person and agent, and you can undo it. Off: edits wait for your acceptance.",
        }}
      >
        <Switch
          label="Apply agent edits automatically"
          checked={autoApply}
          disabled={busy}
          onChange={setAutoApply}
        />
      </ShareRow>
      <ShareRow
        label="Include existing discussions"
        info={{
          title: "About existing discussions",
          details:
            "Shows the discussions that already exist in this specification and its project to the people you share with. Discussions started later are always shared. Chats you keep private stay on this device.",
        }}
      >
        <Switch
          label="Include existing discussions"
          checked={includeExisting}
          disabled={busy}
          onChange={setIncludeExisting}
        />
      </ShareRow>
      <div className="dialog-actions">
        <Button disabled={busy} onClick={onClose}>
          Cancel
        </Button>
        <Button variant="prominent" submit disabled={busy || usable === null}>
          Start sharing
        </Button>
      </div>
    </form>
  );
}

/** A share that was active before the app (or Collaboration) stopped. */
function PausedShare({
  specificationId,
  busy,
  run,
  onClose,
}: {
  specificationId: string;
  busy: boolean;
  run: Run;
  onClose: () => void;
}): ReactElement {
  return (
    <div className="dialog-form">
      <p className="dialog-note">
        Sharing is paused. People cannot reach this specification until you resume, and nothing starts by
        itself.
      </p>
      <div className="dialog-actions share-footer">
        <Button
          variant="destructive"
          disabled={busy}
          onClick={() => {
            void run(() => stopSharing(specificationId)).then((stopped) => {
              if (stopped) onClose();
            });
          }}
        >
          Stop sharing
        </Button>
        <Button disabled={busy} onClick={onClose}>
          Close
        </Button>
        <Button
          variant="prominent"
          disabled={busy}
          onClick={() => {
            void run(() => resumeSharing(specificationId));
          }}
        >
          Resume sharing
        </Button>
      </div>
    </div>
  );
}

/** The share while it is active: people, requests, General access, the invite link, Stop sharing. */
function ActiveShare({
  specificationId,
  share,
  hostName,
  busy,
  run,
  onClose,
}: {
  specificationId: string;
  share: ShareStatus;
  hostName: string;
  busy: boolean;
  run: Run;
  onClose: () => void;
}): ReactElement {
  const [confirmingStop, setConfirmingStop] = useState(false);
  const [copied, setCopied] = useState<"copied" | "failed" | null>(null);

  const changeRole = (person: SharePerson, role: MemberRole) => {
    void run(() => setShareAccess(specificationId, person.pin, role));
  };
  const remove = (person: SharePerson) => {
    void run(() => setShareAccess(specificationId, person.pin, null));
  };
  const showCode = async (request: ShareRequest): Promise<string | null> => {
    let code: string | null = null;
    await run(async () => {
      code = await showShareCode(specificationId, request.request);
    });
    return code;
  };
  const admit = (request: ShareRequest, role: MemberRole) => {
    void run(() => admitShareRequest(specificationId, request.request, role));
  };
  const decline = (request: ShareRequest) => {
    void run(() => declineShareRequest(specificationId, request.request));
  };
  const copyInvite = () => {
    setCopied(null);
    void run(async () => {
      const link = await createShareInvitation(specificationId);
      try {
        await navigator.clipboard.writeText(link);
        setCopied("copied");
      } catch {
        // The link stays selectable in its field below.
        setCopied("failed");
      }
    });
  };

  return (
    <div className="share-active">
      <PeopleWithAccess
        hostName={hostName}
        hostConnected
        hostOpenFile={share.host_open_file}
        people={share.people}
        busy={busy}
        onRole={changeRole}
        onRemove={remove}
      />
      <PendingRequests
        requests={share.pending}
        busy={busy}
        onShowCode={showCode}
        onAdmit={admit}
        onDecline={decline}
      />
      <section className="share-section" aria-labelledby="share-access-title">
        <h3 id="share-access-title" className="share-section-title">
          General access
        </h3>
        <ShareRow label="Who can ask to join">
          <PopUpButton<GeneralAccess>
            label="General access"
            options={generalAccessOptions}
            value={share.general_access}
            disabled={busy}
            onChange={(generalAccess) => {
              void run(() => setShareOptions(specificationId, generalAccess, null));
            }}
          />
        </ShareRow>
        <ShareRow label="Join mode" info={{ title: "About join modes", details: joinModeExplanation }}>
          <span className="share-fixed">{share.join_mode === "secured" ? "Secured" : "Open"}</span>
        </ShareRow>
        <ShareRow label="Apply agent edits automatically">
          <Switch
            label="Apply agent edits automatically"
            checked={share.auto_apply}
            disabled={busy}
            onChange={(autoApply) => {
              void run(() => setShareOptions(specificationId, null, autoApply));
            }}
          />
        </ShareRow>
      </section>
      <section className="share-section" aria-labelledby="share-invite-title">
        <h3 id="share-invite-title" className="share-section-title">
          Invite link
        </h3>
        <div className="share-invite">
          <Button disabled={busy} onClick={copyInvite}>
            Copy invite link
          </Button>
          <span className="share-invite-status" role="status">
            {copied === "copied" && "Copied. Valid for 10 minutes and one device."}
            {copied === "failed" && "Could not copy. Select the link below."}
          </span>
        </div>
        {share.invite_link !== null && (
          <input
            className="share-invite-link"
            type="text"
            readOnly
            aria-label="Invite link"
            value={share.invite_link}
            onFocus={(event) => {
              event.currentTarget.select();
            }}
          />
        )}
      </section>
      <div className="dialog-actions share-footer">
        {confirmingStop ? (
          <>
            <span className="dialog-status">Stop sharing for everyone?</span>
            <Button
              disabled={busy}
              onClick={() => {
                setConfirmingStop(false);
              }}
            >
              Keep sharing
            </Button>
            <Button
              variant="destructive"
              disabled={busy}
              onClick={() => {
                void run(() => stopSharing(specificationId)).then((stopped) => {
                  if (stopped) onClose();
                });
              }}
            >
              Stop sharing
            </Button>
          </>
        ) : (
          <>
            <Button
              variant="destructive"
              disabled={busy}
              onClick={() => {
                setConfirmingStop(true);
              }}
            >
              Stop sharing
            </Button>
            <Button variant="prominent" disabled={busy} onClick={onClose}>
              Done
            </Button>
          </>
        )}
      </div>
    </div>
  );
}
