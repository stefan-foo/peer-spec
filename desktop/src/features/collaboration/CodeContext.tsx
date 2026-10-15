import { type ReactElement, useState } from "react";

import { runAppCommand } from "../../app/appCommands";
import { entityKeys } from "../../app/entityCache";
import { useWorkbenchData } from "../../app/workbenchData";
import {
  Button,
  Icon,
  InfoButton,
  InlineNotice,
  type MenuAction,
  MenuButton,
  type MenuItemAction,
} from "../../components";
import type { CodeContextStatus, PersonContext } from "../../generated/bindings";
import { linkReplicaCheckout } from "../../ipc/collaboration";
import { describeFailure } from "../../ipc/host";
import { setProjectTrust } from "../../ipc/projects";
import { checkoutLabel, codeContextExplanation, divergenceText } from "./codeContextModel";
import {
  type CheckoutFix,
  checkoutFixes,
  matchLabel,
  matchPlan,
  missingReason,
  offersMatch,
} from "./matchVersionModel";
import { type MatchConfirmation, matchVersion, useMatchVersion } from "./matchVersionStore";
import { type MatchJob, MatchVersionFlow } from "./MatchVersionFlow";
import { usePresence } from "./usePresence";
import { useCodeContext, useSharing } from "./useSharing";

import "./collaboration.css";

/**
 * Makes a checkout available for the joined or shared specification `specificationId` (D16): opens
 * the Add project sheet, trusts the one local project of the repository, or uses one of several
 * local checkouts as the joined specification's checkout.
 */
export async function runCheckoutFix(specificationId: string, fix: CheckoutFix): Promise<void> {
  switch (fix.kind) {
    case "addProject":
      runAppCommand("add_project");
      return;
    case "trust":
      await setProjectTrust(fix.projectId, "Trusted");
      return;
    case "link":
      await linkReplicaCheckout(specificationId, fix.root);
      return;
  }
}

/**
 * The "Different code" warning's action on a guest (SPEC-009 D16): Match ‹host›'s version runs the
 * default way onto the host's version, and the arrow lists every way with its reason when it is
 * unavailable. Without a checkout to act on, the button makes one available instead (Add your
 * checkout…, Trust ‹project›, or a choice between several checkouts). Everything shown comes from
 * the code context in memory; only a chosen way runs Git.
 */
function MatchAction({
  specificationId,
  host,
  context,
}: {
  specificationId: string;
  host: PersonContext;
  context: CodeContextStatus;
}): ReactElement {
  const [open, setOpen] = useState(false);
  const [busy, setBusy] = useState(false);
  const [failure, setFailure] = useState<string | null>(null);
  const plan = matchPlan(host, context.you, context.local);
  const start = (route: Parameters<typeof matchVersion.start>[0]["route"]) => {
    matchVersion.start({ specificationId, person: host, route, you: context.you, local: context.local });
  };
  const fix = (chosen: CheckoutFix) => {
    setBusy(true);
    setFailure(null);
    runCheckoutFix(specificationId, chosen)
      .catch((error: unknown) => {
        setFailure(describeFailure(error));
      })
      .finally(() => {
        setBusy(false);
      });
  };
  const actions: MenuAction[] =
    plan.options.length > 0
      ? plan.options.map((option) => ({
          id: option.route.kind,
          label: option.label,
          disabled: option.disabled,
          title: option.title ?? undefined,
          onSelect: () => {
            start(option.route);
          },
        }))
      : plan.fixes.map((chosen) => ({
          id: `${chosen.kind}:${chosen.label}`,
          label: chosen.label,
          onSelect: () => {
            fix(chosen);
          },
        }));
  const single = plan.options.length === 0 && plan.fixes.length === 1 ? plan.fixes[0] : undefined;
  const choose = plan.options.length === 0 && plan.fixes.length > 1;
  const label = single?.label ?? (choose ? "Choose your checkout" : matchLabel(host));
  const disabled = busy || (plan.primary === null && single === undefined && !choose);
  const title = failure ?? plan.primary?.label ?? plan.reason ?? undefined;
  return (
    <span className="share-split match-split">
      <Button
        size="small"
        disabled={disabled}
        title={title}
        onClick={() => {
          if (plan.primary !== null) start(plan.primary.route);
          else if (single !== undefined) fix(single);
          else setOpen(true);
        }}
      >
        {label}
      </Button>
      {actions.length > 1 && (
        <MenuButton
          label="Ways to match"
          icon={<Icon name="menu" size={9} />}
          actions={actions}
          open={open}
          onOpenChange={setOpen}
          disabled={busy}
        />
      )}
    </span>
  );
}

/** The confirmation once this device is on another person's version, with the way back. */
function MatchConfirmationNotice({
  confirmation,
  onShowProject,
}: {
  confirmation: MatchConfirmation;
  onShowProject: (projectId: string) => void;
}): ReactElement {
  const [failure, setFailure] = useState<string | null>(null);
  const { back, worktreeProjectId, specificationId } = confirmation;
  const goBack = () => {
    if (back === null) return;
    if (back.kind === "switch") {
      matchVersion.switchBack(specificationId, back);
      return;
    }
    setFailure(null);
    linkReplicaCheckout(specificationId, back.root).then(
      () => {
        matchVersion.finish({
          specificationId,
          text: "Your agents read your previous checkout again.",
          back: null,
          worktreeProjectId: null,
        });
      },
      (error: unknown) => {
        setFailure(describeFailure(error));
      },
    );
  };
  return (
    <div className="code-context-notice">
      <InlineNotice
        severity="information"
        onDismiss={matchVersion.dismiss}
        action={
          <span className="match-actions">
            {worktreeProjectId !== null && (
              <Button
                size="small"
                onClick={() => {
                  onShowProject(worktreeProjectId);
                }}
              >
                Show worktree
              </Button>
            )}
            {back !== null && (
              <Button size="small" title={failure ?? undefined} onClick={goBack}>
                Switch back
              </Button>
            )}
          </span>
        }
      >
        <span className="code-context-text">
          {failure === null ? confirmation.text : `Could not switch back: ${failure}`}
        </span>
      </InlineNotice>
    </div>
  );
}

/**
 * The non-blocking warning under the title bar of a shared or joined specification whose people
 * work from different code (SPEC-009 D16): who is on which commit, with an info icon saying why
 * it matters, and on a guest whose commit differs from the host's the Match ‹host›'s version split
 * button. Nothing is drawn while everyone's code matches or nothing is shared. Dismissing it hides
 * that one wording; a new divergence shows again. It follows presence, which carries everyone's
 * checkout, so a checkout change re-renders this notice and not the reader.
 *
 * It also runs the window's match flow ({@link MatchVersionFlow}), which this warning and every
 * person's code menu start, and shows its confirmation in the warning's place: "You're on
 * feature/x, same as Ana." with Switch back, and Show worktree when it is in another worktree.
 */
export function CodeContextNotice({
  specificationId,
  onShowProject,
}: {
  specificationId: string | null;
  /** Shows a project's page (the worktree a match ended in). */
  onShowProject: (projectId: string) => void;
}): ReactElement | null {
  const context = useCodeContext(specificationId, usePresence(specificationId));
  const flow = useMatchVersion();
  const { cache } = useWorkbenchData();
  const [dismissed, setDismissed] = useState<string | null>(null);

  const job: MatchJob | null =
    flow.request !== null
      ? { kind: "match", request: flow.request }
      : flow.back !== null
        ? { kind: "back", ...flow.back }
        : null;
  const running = job !== null && (
    <MatchVersionFlow
      key={flow.serial}
      job={job}
      onCatalogChanged={() => {
        cache.refresh(entityKeys.catalog);
      }}
      onAlternative={() => {
        if (flow.request !== null) matchVersion.start({ ...flow.request, route: { kind: "worktree" } });
      }}
      onDone={matchVersion.finish}
    />
  );

  const confirmation = flow.confirmation?.specificationId === specificationId ? flow.confirmation : null;
  if (confirmation !== null) {
    return (
      <>
        <MatchConfirmationNotice confirmation={confirmation} onShowProject={onShowProject} />
        {running}
      </>
    );
  }
  const text = context === null ? null : divergenceText(context);
  if (specificationId === null || context === null || text === null || text === dismissed)
    return running || null;
  const host = context.people.find((person) => person.is_host && !person.is_self);
  const offer = host !== undefined && !context.you.is_host && offersMatch(host, context.you);
  return (
    <>
      <div className="code-context-notice">
        <InlineNotice
          severity="warning"
          onDismiss={() => {
            setDismissed(text);
          }}
          action={
            offer ? (
              <MatchAction specificationId={specificationId} host={host} context={context} />
            ) : undefined
          }
        >
          <span className="code-context-text">{text}</span>
          <InfoButton title="About different code" details={codeContextExplanation} />
        </InlineNotice>
      </div>
      {running}
    </>
  );
}

/**
 * The sidebar footer's code control for a joined specification (D16), in place of the Git
 * control its app-owned folder cannot have: the branch of the checkout its agents read, which the
 * code watch links by itself when one trusted local project has the host's repository. Its menu
 * names that checkout, offers the other local checkouts of the repository and Add your checkout…,
 * and says why there is none (with what fixes it). Nothing for a local specification or when the
 * host shares no repository.
 */
export function LinkedCheckoutFooter({
  specificationId,
}: {
  specificationId: string | null;
}): ReactElement | null {
  const { sharing, reload } = useSharing(specificationId);
  const context = useCodeContext(specificationId, usePresence(specificationId));
  const [open, setOpen] = useState(false);
  const [busy, setBusy] = useState(false);
  const [failure, setFailure] = useState<string | null>(null);
  const replica = sharing?.replica ?? null;
  if (specificationId === null || replica === null || !replica.host_shares_repository) return null;
  const local = context?.local ?? null;

  const act = (fix: CheckoutFix) => {
    setBusy(true);
    setFailure(null);
    runCheckoutFix(specificationId, fix)
      .then(reload)
      .catch((error: unknown) => {
        setFailure(describeFailure(error));
      })
      .finally(() => {
        setBusy(false);
      });
  };
  const fixAction = (fix: CheckoutFix, separated = false): MenuItemAction => ({
    id: `${fix.kind}:${fix.label}`,
    label: fix.label,
    separated,
    onSelect: () => {
      act(fix);
    },
  });
  const add: CheckoutFix = { kind: "addProject", label: "Add your checkout…" };
  const actions: MenuItemAction[] = [];
  let title: string;
  if (local !== null && "Ready" in local.checkout) {
    const { root } = local.checkout.Ready;
    title = root;
    actions.push({ id: "current", label: root, disabled: true, onSelect: () => undefined });
    local.candidates
      .filter((candidate) => candidate.root !== root)
      .forEach((candidate, index) => {
        actions.push({
          id: `candidate:${candidate.root}`,
          label: `Use ${candidate.project_label}`,
          description: candidate.root,
          disabled: !candidate.trusted,
          title: candidate.trusted ? undefined : `Trust ${candidate.project_label} to use it`,
          separated: index === 0,
          onSelect: () => {
            act({ kind: "link", root: candidate.root, label: candidate.project_label });
          },
        });
      });
    actions.push(fixAction(add, true));
  } else {
    const reason = local?.checkout.Missing?.reason ?? "NotRead";
    title = missingReason(reason);
    const fixes = local === null ? [] : checkoutFixes(local);
    actions.push(...fixes.map((fix) => fixAction(fix)));
    if (!fixes.some((fix) => fix.kind === "addProject")) actions.push(fixAction(add, fixes.length > 0));
  }
  const label = checkoutLabel(local, context?.you ?? null);
  return (
    <span className="linked-checkout" title={failure ?? title}>
      <span className="sidebar-footer-icon">
        <Icon name="branch" size={14} />
      </span>
      <span className="sidebar-footer-label" data-failed={failure === null ? undefined : true}>
        {failure === null ? label : "Could not use checkout"}
      </span>
      {context?.you.outside_spec_changes === true && (
        <span className="repository-changes-dot" role="img" aria-label="Uncommitted code changes" />
      )}
      <MenuButton
        label="Your checkout"
        icon={<Icon name="disclosure" size={9} />}
        actions={actions}
        open={open}
        onOpenChange={setOpen}
        disabled={busy}
        align="start"
      />
    </span>
  );
}
