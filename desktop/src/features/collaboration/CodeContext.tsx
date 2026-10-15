import { type ReactElement, useState } from "react";

import { Icon, InfoButton, InlineNotice, MenuButton, type MenuItemAction } from "../../components";
import type { SuggestedCheckout } from "../../generated/bindings";
import {
  linkReplicaCheckout,
  suggestedReplicaCheckouts,
  unlinkReplicaCheckout,
} from "../../ipc/collaboration";
import { describeFailure } from "../../ipc/host";
import { chooseProjectFolder } from "../../ipc/projects";
import { checkoutLabel, codeContextExplanation, divergenceText } from "./codeContextModel";
import { usePresence } from "./usePresence";
import { useCodeContext, useSharing } from "./useSharing";

import "./collaboration.css";

/**
 * The non-blocking warning under the title bar of a shared or joined specification whose people
 * work from different code (SPEC-009 D16): who is on which commit, with an info icon saying why
 * it matters. Nothing is drawn while everyone's code matches or nothing is shared. Dismissing it
 * hides that one wording; a new divergence shows again. It follows presence, which carries
 * everyone's checkout, so a checkout change re-renders this notice and not the reader.
 */
export function CodeContextNotice({
  specificationId,
}: {
  specificationId: string | null;
}): ReactElement | null {
  const context = useCodeContext(specificationId, usePresence(specificationId));
  const [dismissed, setDismissed] = useState<string | null>(null);
  const text = context === null ? null : divergenceText(context);
  if (text === null || text === dismissed) return null;
  return (
    <div className="code-context-notice">
      <InlineNotice
        severity="warning"
        onDismiss={() => {
          setDismissed(text);
        }}
      >
        <span className="code-context-text">{text}</span>
        <InfoButton title="About different code" details={codeContextExplanation} />
      </InlineNotice>
    </div>
  );
}

/**
 * Asks for the folder of the person's own checkout of the host's repository and links it to the
 * joined specification `specificationId` (D16); the core refuses another repository or an untrusted
 * project. Resolves `false` when no folder was chosen.
 */
export async function chooseAndLinkCheckout(specificationId: string): Promise<boolean> {
  const folder = await chooseProjectFolder("Choose your checkout of the shared repository");
  if (folder === null) return false;
  await linkReplicaCheckout(specificationId, folder.path);
  return true;
}

/**
 * The sidebar footer's code control for a joined specification (D16), in place of the Git
 * control its app-owned folder cannot have: the linked checkout's branch, or "Link your
 * checkout…". Its menu offers the local projects of the host's repository first, then a folder,
 * and shows the linked path with Unlink. Nothing for a local specification or when the host
 * shares no repository.
 */
export function LinkedCheckoutFooter({
  specificationId,
}: {
  specificationId: string | null;
}): ReactElement | null {
  const { sharing, reload } = useSharing(specificationId);
  const context = useCodeContext(specificationId, usePresence(specificationId));
  const [open, setOpen] = useState(false);
  const [suggested, setSuggested] = useState<SuggestedCheckout[] | null>(null);
  const [busy, setBusy] = useState(false);
  const [failure, setFailure] = useState<string | null>(null);
  const replica = sharing?.replica ?? null;
  if (specificationId === null || replica === null || !replica.host_shares_repository) return null;
  const linked = replica.linked_checkout;

  const act = (action: () => Promise<unknown>) => {
    setBusy(true);
    setFailure(null);
    action()
      .then(reload)
      .catch((error: unknown) => {
        setFailure(describeFailure(error));
      })
      .finally(() => {
        setBusy(false);
      });
  };
  const link = (path: string) => {
    act(() => linkReplicaCheckout(specificationId, path));
  };
  const openMenu = (next: boolean) => {
    setOpen(next);
    if (next && suggested === null) {
      suggestedReplicaCheckouts(specificationId).then(setSuggested, () => {
        setSuggested([]);
      });
    }
  };
  const actions: MenuItemAction[] = [
    ...(linked === null
      ? []
      : [
          { id: "linked", label: linked, disabled: true, onSelect: () => undefined },
          {
            label: "Unlink",
            onSelect: () => {
              act(() => unlinkReplicaCheckout(specificationId));
            },
          },
        ]),
    ...(suggested ?? [])
      .filter((checkout) => checkout.path !== linked)
      .map((checkout, index) => ({
        id: `suggested:${checkout.path}`,
        label: `Link ${checkout.project_label}`,
        detail: checkout.path,
        separated: index === 0 && linked !== null,
        onSelect: () => {
          link(checkout.path);
        },
      })),
    {
      label: "Choose folder…",
      separated: linked !== null || (suggested ?? []).length > 0,
      onSelect: () => {
        act(() => chooseAndLinkCheckout(specificationId));
      },
    },
  ];
  const label = checkoutLabel(linked, context?.you ?? null);
  return (
    <span
      className="linked-checkout"
      title={failure ?? (linked === null ? "Your agents read no code for this specification" : linked)}
    >
      <span className="sidebar-footer-icon">
        <Icon name="branch" size={14} />
      </span>
      <span className="sidebar-footer-label" data-failed={failure === null ? undefined : true}>
        {failure === null ? label : "Could not link"}
      </span>
      {context?.you.outside_spec_changes === true && (
        <span className="repository-changes-dot" role="img" aria-label="Uncommitted code changes" />
      )}
      <MenuButton
        label={linked === null ? "Link your checkout…" : "Linked checkout"}
        icon={<Icon name="disclosure" size={9} />}
        actions={actions}
        open={open}
        onOpenChange={openMenu}
        disabled={busy}
        align="start"
      />
    </span>
  );
}
