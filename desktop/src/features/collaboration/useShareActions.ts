import { useCallback, useMemo, useState } from "react";

import type { MemberRole, SharePerson, ShareRequest } from "../../generated/bindings";
import { writeClipboardText } from "../../ipc/clipboard";
import {
  admitShareRequest,
  createShareInvitation,
  declineShareRequest,
  setShareAccess,
  showShareCode,
} from "../../ipc/collaboration";
import { describeFailure } from "../../ipc/host";

/** Whether Copy invite link put the link on the clipboard. */
export type InviteCopy = "copied" | "failed";

/** The host's actions on an active share, one core call at a time. */
export interface ShareActions {
  busy: boolean;
  /** The last action's failure, shown until the next action. */
  failure: string | null;
  /** Runs one core action; the share is read again after it. Resolves to whether it succeeded. */
  run: (action: () => Promise<unknown>) => Promise<boolean>;
  changeRole: (person: SharePerson, role: MemberRole) => void;
  remove: (person: SharePerson) => void;
  /** Takes a Secured request's comparison code for display; `null` when it could not be read. */
  showCode: (request: ShareRequest) => Promise<string | null>;
  admit: (request: ShareRequest, role: MemberRole) => void;
  decline: (request: ShareRequest) => void;
  /** Creates an invite link and copies it; `null` when the link could not be created. */
  copyInvite: () => Promise<InviteCopy | null>;
}

/**
 * The actions of the Share dialog and the people popover on `specificationId` (SPEC-018 §1): both
 * call the same core commands the same way, and `reload` reads the share again after each. Every
 * rule (roles, admission, codes) stays the core's; a failure stays visible as `failure`.
 */
export function useShareActions(specificationId: string, reload: () => void): ShareActions {
  const [busy, setBusy] = useState(false);
  const [failure, setFailure] = useState<string | null>(null);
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
  return useMemo(
    () => ({
      busy,
      failure,
      run,
      changeRole: (person, role) => {
        void run(() => setShareAccess(specificationId, person.pin, role));
      },
      remove: (person) => {
        void run(() => setShareAccess(specificationId, person.pin, null));
      },
      showCode: async (request) => {
        let code: string | null = null;
        await run(async () => {
          code = await showShareCode(specificationId, request.request);
        });
        return code;
      },
      admit: (request, role) => {
        void run(() => admitShareRequest(specificationId, request.request, role));
      },
      decline: (request) => {
        void run(() => declineShareRequest(specificationId, request.request));
      },
      copyInvite: async () => {
        let copied: InviteCopy | null = null;
        await run(async () => {
          const link = await createShareInvitation(specificationId);
          try {
            await writeClipboardText(link);
            copied = "copied";
          } catch {
            // The link stays selectable where the share shows it.
            copied = "failed";
          }
        });
        return copied;
      },
    }),
    [busy, failure, run, specificationId],
  );
}
