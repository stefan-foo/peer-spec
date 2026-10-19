import { type ReactElement, useState } from "react";

import { Button, Icon, InlineNotice, ModalDialog } from "../../components";
import type { RecoveryAction, RecoveryBlocker } from "../../generated/bindings";
import { useActivityPresenter } from "../editing/ActivityPresenter";
import {
  type RecoveryPlacement,
  actionLabel,
  blockerGuidance,
  blockerTitle,
  confirmationText,
  confirmationTitle,
  identityOf,
  isDestructive,
  operationIdOf,
  pointsToActivity,
} from "./recoveryModel";
import type { RecoveryBlockers } from "./recoveryStore";
import { useRecoveryBlockers } from "./useRecoveryBlockers";

import "./recovery.css";

/**
 * The blockers of one specification, project or discussion, as persistent notices with the actions
 * the core offers (`RecoveryBlockerList`). Nothing is a modal alert: a blocker stays on its place
 * until the core settles it, and each action asks for its own confirmation first. Renders nothing
 * while the place has no blocker. `showsReadFailure` also shows why the blockers could not be read
 * (one place per window says it, the reader). `layout` is `bar` above a document, `summary` in the
 * centered project and specification summaries, `inline` in a composer or dialog.
 */
export function RecoveryBlockerList({
  placement,
  layout = "inline",
  showsReadFailure = false,
}: {
  placement: RecoveryPlacement | null;
  layout?: "bar" | "summary" | "inline";
  showsReadFailure?: boolean;
}): ReactElement | null {
  const { state, blockers } = useRecoveryBlockers(placement);
  const readFailure = showsReadFailure ? state.loadFailure : null;
  // A failed read keeps the blockers last read, which may no longer be what the core holds.
  const staleReason = !showsReadFailure && blockers.length > 0 ? state.loadFailure : null;
  if (blockers.length === 0 && readFailure === null) return null;
  return (
    <div className="recovery-list" data-placement={layout} role="group" aria-label="Needs recovery">
      {readFailure !== null && (
        <InlineNotice title="Couldn’t read what needs recovery">{readFailure}</InlineNotice>
      )}
      {staleReason !== null && (
        <InlineNotice severity="warning" title="This may be out of date">
          {staleReason}
        </InlineNotice>
      )}
      {blockers.map((blocker) => (
        <RecoveryBlockerNotice
          key={identityOf(blocker)}
          blocker={blocker}
          recovery={state.recovery}
          resolving={isResolving(blocker, state.resolving)}
          failure={actionFailure(blocker, state.actionFailures)}
        />
      ))}
    </div>
  );
}

function isResolving(blocker: RecoveryBlocker, resolving: ReadonlySet<string>): boolean {
  const operationId = operationIdOf(blocker);
  return operationId !== null && resolving.has(operationId);
}

function actionFailure(blocker: RecoveryBlocker, failures: ReadonlyMap<string, string>): string | null {
  const operationId = operationIdOf(blocker);
  return operationId === null ? null : (failures.get(operationId) ?? null);
}

/** One blocker: what the core found, what the person can do, and a button per offered action. */
function RecoveryBlockerNotice({
  blocker,
  recovery,
  resolving,
  failure,
}: {
  blocker: RecoveryBlocker;
  recovery: RecoveryBlockers;
  resolving: boolean;
  failure: string | null;
}): ReactElement {
  const presenter = useActivityPresenter();
  const [confirming, setConfirming] = useState<RecoveryAction | null>(null);
  const showsActivity = pointsToActivity(blocker) && presenter !== null;
  return (
    <div className="recovery-blocker" data-identity={identityOf(blocker)}>
      <InlineNotice severity="warning" title={blockerTitle(blocker)}>
        {blocker.diagnostic !== "" && <span className="recovery-diagnostic">{blocker.diagnostic}</span>}
        <span className="recovery-guidance">{blockerGuidance(blocker)}</span>
      </InlineNotice>
      {failure !== null && <InlineNotice title="The action did not finish">{failure}</InlineNotice>}
      {(blocker.actions.length > 0 || showsActivity) && (
        <div className="recovery-actions">
          {blocker.actions.map((action) => (
            <Button
              key={action}
              size="small"
              disabled={resolving}
              onClick={() => {
                setConfirming(action);
              }}
            >
              {`${actionLabel(action)}…`}
            </Button>
          ))}
          {showsActivity && (
            <Button
              size="small"
              onClick={() => {
                presenter.show();
              }}
            >
              Show edit history
            </Button>
          )}
          {resolving && (
            <span className="recovery-progress" role="status">
              Working…
            </span>
          )}
        </div>
      )}
      {confirming !== null && (
        <RecoveryConfirmation
          blocker={blocker}
          action={confirming}
          onConfirm={async () => {
            const sent = await recovery.resolve(blocker, confirming);
            if (sent) setConfirming(null);
            return sent;
          }}
          onClose={() => {
            setConfirming(null);
          }}
        />
      )}
    </div>
  );
}

/**
 * The confirmation of one action: what the core found (its diagnostic, which names the files
 * installed, moved aside or not installed) and what the action does on disk. It stays open, and
 * cannot be dismissed, until the core answered; the blocker then shows the outcome the core reports.
 * A destructive action is never the default button.
 */
function RecoveryConfirmation({
  blocker,
  action,
  onConfirm,
  onClose,
}: {
  blocker: RecoveryBlocker;
  action: RecoveryAction;
  /** Resolves to whether the action was sent. */
  onConfirm: () => Promise<boolean>;
  onClose: () => void;
}): ReactElement {
  const [working, setWorking] = useState(false);
  const [notSent, setNotSent] = useState(false);
  const destructive = isDestructive(action);
  return (
    <ModalDialog
      title={confirmationTitle(action)}
      onCancel={onClose}
      busy={working}
      dismissOnOutsidePress
      className="recovery-confirmation"
    >
      <div className="dialog-form">
        {blocker.diagnostic !== "" && (
          <section className="recovery-found" aria-label="What Peer Spec found">
            <h3 className="recovery-found-heading">What Peer Spec found</h3>
            <p className="recovery-found-text">{blocker.diagnostic}</p>
          </section>
        )}
        <p className="dialog-note">{confirmationText(blocker, action)}</p>
        {notSent && (
          <InlineNotice severity="warning">
            Peer Spec did not send this action: it is no longer offered, or another action is running. Close
            this and check the current options.
          </InlineNotice>
        )}
        <div className="dialog-actions">
          {working && (
            <span className="recovery-progress" role="status">
              Working…
            </span>
          )}
          <Button disabled={working} autoFocus={destructive} onClick={onClose}>
            Cancel
          </Button>
          <Button
            variant={destructive ? "destructive" : "prominent"}
            autoFocus={!destructive}
            disabled={working}
            onClick={() => {
              setWorking(true);
              setNotSent(false);
              void onConfirm().then((sent) => {
                if (!sent) {
                  setWorking(false);
                  setNotSent(true);
                }
              });
            }}
          >
            {actionLabel(action)}
          </Button>
        </div>
      </div>
    </ModalDialog>
  );
}

/** A caution glyph for a catalog row whose specification or project has a blocker. */
export function RecoveryBadge(): ReactElement {
  return (
    <span className="recovery-badge" title="Needs recovery. Select it for details.">
      <Icon name="warning" size={12} filled />
      <span className="ps-visually-hidden">Needs recovery</span>
    </span>
  );
}
