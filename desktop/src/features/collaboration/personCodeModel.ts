import type {
  CheckoutUnavailable,
  CommitSource,
  PersonContext,
  RepositorySnapshot,
  SharedCheckout,
  SwitchBlocker,
} from "../../generated/bindings";

/**
 * A person's code menu in a shared specification (SPEC-009 D16): what the menu offers for
 * another person's branch and commit, and why an entry is unavailable. Which project holds this
 * device's code and why a switch would be refused are the core's (`shared_checkout`), and so are
 * whether this repository holds their commit and had their branch on a remote at the last fetch
 * (the code watch's `commit` and `remote_branch`) and where a commit can be checked out from
 * (`repository_commit_source`); this file only words them and picks the step that follows, so it
 * holds no Git rule of its own.
 */

/**
 * What the menu knows about this device's checkout, read when the menu opens; `noRepository` on a
 * guest whose host shares no repository, so no checkout can be linked.
 */
export type CheckoutRead =
  | { kind: "reading" }
  | { kind: "read"; checkout: SharedCheckout }
  | { kind: "failed"; message: string }
  | { kind: "noRepository" };

/** What an entry of the menu does; `link` links the guest's checkout (the sidebar footer's Choose folder…). */
export type PersonCodeAction = "open" | "switch" | "copyBranch" | "copyCommit" | "link";

/** One entry of a person's code menu. */
export interface PersonCodeItem {
  action: PersonCodeAction;
  label: string;
  disabled: boolean;
  /** The tooltip: why the entry is unavailable, or a caution about it; `null` for none. */
  title: string | null;
  /** Draws a separator above the entry. */
  separated: boolean;
}

/** Whether a person's row offers the code menu: someone else whose branch or commit is known. */
export function hasPersonCode(person: PersonContext): boolean {
  return !person.is_self && (person.branch !== null || person.head !== null);
}

/** Why no Git command can act on this device's code. */
export function unavailableReason(reason: CheckoutUnavailable): string {
  switch (reason) {
    case "NotInProject":
      return "This specification isn't in a project";
    case "NotGit":
      return "Your project isn't in a Git repository";
    case "Untrusted":
      return "Trust your project to use Git with it";
    case "NoLinkedCheckout":
      return "Link your checkout first";
    case "RelinkCheckout":
      return "Link your checkout again";
  }
}

/** Why switching to `branch` would be refused now. */
export function switchBlockerReason(blocker: SwitchBlocker, branch: string): string {
  if (typeof blocker === "object") return `${branch} is checked out in ${blocker.CheckedOutElsewhere.path}`;
  switch (blocker) {
    case "NoBranch":
      return "They aren't on a branch";
    case "AlreadyOnBranch":
      return `You're already on ${branch}`;
    case "UncommittedChanges":
      return "You have uncommitted changes";
    case "AgentRunning":
      return "An agent is working in your checkout";
  }
}

/** The project the commands act on and whether a fetch can bring commits, once the core said it can. */
export interface ReadyCheckout {
  projectId: string;
  hasRemote: boolean;
  switchBlocker: SwitchBlocker | null;
}

/** The checkout the commands act on, or why there is none (a sentence for a tooltip). */
function readyCheckout(read: CheckoutRead): ReadyCheckout | string {
  if (read.kind === "reading") return "Checking your checkout…";
  if (read.kind === "failed") return read.message;
  if (read.kind === "noRepository") return "The host shares no repository";
  const { checkout } = read;
  if ("Unavailable" in checkout) return unavailableReason(checkout.Unavailable.reason);
  return {
    projectId: checkout.Ready.project_id,
    hasRemote: checkout.Ready.has_remote,
    switchBlocker: checkout.Ready.switch_blocker,
  };
}

/** The ready checkout of a read, or `null` while there is none. */
export function checkoutOf(read: CheckoutRead): ReadyCheckout | null {
  const ready = readyCheckout(read);
  return typeof ready === "string" ? null : ready;
}

const notOnBranch = "They aren't on a branch";
const commitUnknown = "Their commit isn't known yet";
const commitMissing = "Their commit isn't in your repository";
const commitUnchecked = "Checking their commit…";
const noRemote = "Their commit isn't in your repository, which has no remote";

/** The caution on Open and Switch when their branch was not on the remote at the last fetch. */
export const branchNotPushed = "Their branch is not on the remote";

/**
 * Why Open and Switch cannot reach `person`'s commit without trying, or `null`: a detached HEAD
 * is reachable only when this repository holds the commit (no fetch can name it), and without a
 * remote nothing can bring a commit this repository lacks.
 */
function unreachable(person: PersonContext, ready: ReadyCheckout): string | null {
  if (person.head === null) return commitUnknown;
  if (person.branch === null) {
    if (person.commit === "Present") return null;
    return person.commit === "Missing" ? commitMissing : commitUnchecked;
  }
  return !ready.hasRemote && person.commit === "Missing" ? noRemote : null;
}

/** Why a guest's checkout must be linked before Open and Switch can work, or `null`. */
function linkNeeded(read: CheckoutRead): CheckoutUnavailable | null {
  if (read.kind !== "read" || !("Unavailable" in read.checkout)) return null;
  const { reason } = read.checkout.Unavailable;
  return reason === "NoLinkedCheckout" || reason === "RelinkCheckout" ? reason : null;
}

/**
 * The entries of `person`'s code menu with this device's checkout as `read` found it: Open in new
 * worktree (the safe default: it never touches the current checkout), Switch, and the two Copy
 * entries, which need nothing but the person's own branch and commit. Every unavailable entry
 * stays in place, disabled, with its reason as the tooltip. A guest whose checkout is not linked
 * (or must be linked again) gets Link your checkout… in place of Open and Switch.
 */
export function personCodeItems(person: PersonContext, read: CheckoutRead): PersonCodeItem[] {
  const link = linkNeeded(read);
  return link === null
    ? [...checkoutItems(person, read), ...copyItems(person)]
    : [
        {
          action: "link",
          label: "Link your checkout…",
          disabled: false,
          title: link === "RelinkCheckout" ? "Your linked checkout must be linked again" : null,
          separated: false,
        },
        ...copyItems(person),
      ];
}

/** Open and Switch, with this device's checkout as `read` found it. */
function checkoutItems(person: PersonContext, read: CheckoutRead): PersonCodeItem[] {
  const { branch } = person;
  const ready = readyCheckout(read);
  const openReason = typeof ready === "string" ? ready : unreachable(person, ready);
  const switchReason =
    typeof ready === "string"
      ? ready
      : ready.switchBlocker !== null
        ? switchBlockerReason(ready.switchBlocker, branch ?? "")
        : unreachable(person, ready);
  // Their branch may still arrive with a fetch, which Open and Switch run first.
  const caution = branch !== null && person.remote_branch === "NotPushed" ? branchNotPushed : null;
  return [
    {
      action: "open",
      label: branch === null ? "Open commit in detached worktree…" : `Open ${branch} in new worktree…`,
      disabled: openReason !== null,
      title: openReason ?? caution,
      separated: false,
    },
    {
      action: "switch",
      label: branch === null ? "Switch to their branch" : `Switch to ${branch}`,
      disabled: switchReason !== null,
      title: switchReason ?? caution,
      separated: false,
    },
  ];
}

/** Copy branch name and Copy commit hash, which need nothing but the person's own branch and commit. */
function copyItems({ branch, head }: PersonContext): PersonCodeItem[] {
  return [
    {
      action: "copyBranch",
      label: "Copy branch name",
      disabled: branch === null,
      title: branch === null ? notOnBranch : null,
      separated: true,
    },
    {
      action: "copyCommit",
      label: "Copy commit hash",
      disabled: head === null,
      title: head === null ? commitUnknown : null,
      separated: false,
    },
  ];
}

/** The message that stops the flow when their branch and commit are on no remote this device fetched. */
export const notOnRemote = "Their branch isn't on the remote. Ask them to push it.";

/** The message that stops the flow when the remote has their branch without their latest commit. */
export const latestNotOnRemote = "Their latest commit isn't on the remote. Ask them to push it.";

/** What follows Open ‹branch› in new worktree… once the repository was read (and fetched). */
export type OpenStep =
  /** The worktree sheet, on `reference`; `detached` when the branch cannot be checked out again. */
  | { kind: "checkout"; reference: string; detached: boolean }
  /** The worktree sheet on their commit, which this repository holds without a branch of that name at it. */
  | { kind: "commit"; commit: string }
  /** Nothing to open: the flow stops with `message` before any dialog. */
  | { kind: "stop"; message: string };

/** What follows Switch to ‹branch› once the repository was read (and fetched). */
export type SwitchStep = { kind: "switch"; reference: string } | { kind: "stop"; message: string };

/** The local branch name a remote-tracking branch is checked out as (`origin/feature/x` gives `feature/x`). */
function localName(remoteBranch: string): string {
  const slash = remoteBranch.indexOf("/");
  return slash < 0 ? remoteBranch : remoteBranch.slice(slash + 1);
}

/**
 * Whether the worktree sheet must start on a detached copy of `reference`: a local branch another
 * worktree has checked out cannot be checked out again, and a remote-tracking branch whose local
 * name is taken cannot become a new tracking branch.
 */
export function needsDetachedCopy(snapshot: RepositorySnapshot, reference: string): boolean {
  const branch = snapshot.branches.find((candidate) => candidate.reference === reference);
  if (branch === undefined) return false;
  if (!branch.remote) return branch.worktree_path !== null;
  const name = localName(branch.name);
  return snapshot.branches.some((candidate) => !candidate.remote && candidate.name === name);
}

/** Why the flow stops when `source` has no ref at their commit, or `null` when it has one. */
function missingCode(source: CommitSource): string | null {
  if (source.reference !== null && source.reference_at_commit) return null;
  if (source.reference !== null && !source.commit_present) return latestNotOnRemote;
  // Their commit is here without a branch of that name at it: only a new worktree reaches it.
  if (source.commit_present) return "Their commit isn't on a branch here. Open it in a new worktree instead.";
  return notOnRemote;
}

/**
 * The step after the reads for Open in new worktree of their `commit`: the sheet on the ref at
 * it, the sheet on the commit itself when this repository holds it without such a ref, or a stop.
 */
export function openStep(source: CommitSource, snapshot: RepositorySnapshot, commit: string): OpenStep {
  if (source.commit_present && !source.reference_at_commit) return { kind: "commit", commit };
  const missing = missingCode(source);
  if (missing !== null || source.reference === null) return { kind: "stop", message: missing ?? notOnRemote };
  return {
    kind: "checkout",
    reference: source.reference,
    detached: needsDetachedCopy(snapshot, source.reference),
  };
}

/**
 * The step after the reads for Switch: the ref at their commit, unless switching to it would need
 * a branch name this checkout already uses for something else, or another worktree has it.
 */
export function switchStep(source: CommitSource, snapshot: RepositorySnapshot, branch: string): SwitchStep {
  const missing = missingCode(source);
  if (missing !== null || source.reference === null) return { kind: "stop", message: missing ?? notOnRemote };
  if (needsDetachedCopy(snapshot, source.reference)) {
    return {
      kind: "stop",
      message: `You already have a different ${branch}, or another worktree has it. Open their branch in a new worktree instead.`,
    };
  }
  return { kind: "switch", reference: source.reference };
}
