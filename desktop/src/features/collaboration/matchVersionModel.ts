import type { MenuItemAction } from "../../components";
import type {
  CheckoutMissing,
  CommitSource,
  LocalCode,
  LocalWorktree,
  PersonContext,
  RepositorySnapshot,
  SwitchCarry,
} from "../../generated/bindings";

/**
 * Matching another person's version of the code in a shared specification (SPEC-009 D16, "Match
 * another person's version", 2026-10-15): which ways this device can get onto their branch and
 * commit, which one is the default, why a way is unavailable, and what the flow says when it stops
 * or ends. Everything here is read from the code context the core already holds in memory
 * (`collaboration_context`: everyone's branch and commit, whether this repository has their commit,
 * and this device's own checkout and worktrees), so building a menu or a notice starts no Git
 * process. The Git rules themselves are the core's: the flow asks it what a switch would carry
 * (`repository_switch_carry`) and where a commit can be checked out from (`repository_commit_source`).
 */

/** One way onto another person's version. */
export type MatchRoute =
  /**
   * A worktree of yours already on their commit, or on their branch (then moved forward to their
   * commit): opened as a project when it is not one yet, and on a guest made the checkout the
   * joined specification's agents read.
   */
  | { kind: "use"; worktree: LocalWorktree; moveForward: boolean }
  /** Switch your current checkout to their branch. */
  | { kind: "switch" }
  /** Move your current branch, which has their branch's name, forward to their commit. */
  | { kind: "update" }
  /** A new worktree on their branch, or on their commit when they have no branch here. */
  | { kind: "worktree" };

/** One way onto their version as a menu shows it. */
export interface MatchOption {
  route: MatchRoute;
  label: string;
  disabled: boolean;
  /** Why the way is unavailable, or a caution about it; `null` for none. */
  title: string | null;
}

/** What makes a checkout available when this device has none to act on. */
export type CheckoutFix =
  /** Open your checkout of the shared repository as a project (the app's Add project command). */
  | { kind: "addProject"; label: string }
  /** Trust the one local project of the repository. */
  | { kind: "trust"; projectId: string; label: string }
  /** Use one of several local checkouts of the repository as the joined specification's checkout. */
  | { kind: "link"; root: string; label: string };

/** Everything a notice or a menu offers for matching one person's version. */
export interface MatchPlan {
  /** The ways onto their version, in menu order; empty while this device has no checkout. */
  options: MatchOption[];
  /** The default way: the first available one by preference; `null` when none is available. */
  primary: MatchOption | null;
  /** What makes a checkout available, when this device has none. */
  fixes: CheckoutFix[];
  /** Why nothing can be done now (the disabled primary action's tooltip); `null` when something can. */
  reason: string | null;
}

/** What the person is on: their branch, else the first seven characters of their commit. */
export function versionName(person: PersonContext): string {
  return person.branch ?? person.head_short ?? "their commit";
}

/** "Ana's version" for a named person; "their version" for someone without a name. */
function whose(person: PersonContext): string {
  return person.person === "" ? "their version" : `${person.person}'s version`;
}

/** The label of the primary action that matches `person`'s version. */
export function matchLabel(person: PersonContext): string {
  return `Match ${whose(person)}`;
}

/** Why this device has no checkout to act on, for a person to read. */
export function missingReason(reason: CheckoutMissing): string {
  if (typeof reason === "object") return `Trust ${reason.Untrusted.project_label} to use Git with it`;
  switch (reason) {
    case "NotRead":
      return "Checking your checkout…";
    case "NotInProject":
      return "This specification isn't in a project";
    case "NotGit":
      return "Your project isn't in a Git repository";
    case "NoRepositoryShared":
      return "The host shares no repository";
    case "NoMatchingProject":
      return "Open your checkout of the shared repository as a project";
    case "SeveralCheckouts":
      return "Choose which of your checkouts to use";
    case "CheckoutClosed":
      return "Your checkout is no longer open. Add it as a project again";
  }
}

/** What makes a checkout available for `reason`, with `local`'s candidates for a choice. */
export function fixesFor(reason: CheckoutMissing, local: LocalCode): CheckoutFix[] {
  if (typeof reason === "object") {
    return [
      {
        kind: "trust",
        projectId: reason.Untrusted.project_id,
        label: `Trust ${reason.Untrusted.project_label}`,
      },
    ];
  }
  switch (reason) {
    case "NoMatchingProject":
    case "CheckoutClosed":
      return [{ kind: "addProject", label: "Add your checkout…" }];
    case "SeveralCheckouts":
      return local.candidates
        .filter((candidate) => candidate.trusted)
        .map((candidate) => ({
          kind: "link",
          root: candidate.root,
          label: `Use ${candidate.project_label}`,
        }));
    default:
      return [];
  }
}

/** Why a way onto their commit, or copying it, is unavailable while their commit is not known. */
export const commitUnknown = "Their commit isn't known yet";
const commitUnchecked = "Checking their commit…";
const detachedMissing = "Their commit isn't on a branch in your repository. Ask them to push it to a branch";
const noRemote = "Their commit isn't in your repository, which has no remote";
const notPushed = "Their branch may not be pushed yet";
const workspaceChanges =
  "You have uncommitted workspace changes. Commit or stash them, or open their version in a new worktree";
const agentWorking = "An agent is working in your checkout";
const hostSwitch = "Everyone in the shared specification will see it on the new branch";

/**
 * Why no way can reach `person`'s commit without trying, or `null`: a detached HEAD is reachable
 * only when this repository holds the commit (no fetch can name it), and without a remote nothing
 * can bring a commit this repository lacks.
 */
function unreachable(person: PersonContext, local: LocalCode): string | null {
  if (person.head === null) return commitUnknown;
  if (person.branch === null) {
    if (person.commit === "Present") return null;
    return person.commit === "Missing" ? detachedMissing : commitUnchecked;
  }
  return !local.has_remote && person.commit === "Missing" ? noRemote : null;
}

/** The worktree's name for a label: its project's, else its folder's. */
function worktreeName(worktree: LocalWorktree): string {
  if (worktree.project_label !== null) return worktree.project_label;
  const parts = worktree.path.split(/[\\/]/).filter((part) => part !== "");
  return parts.at(-1) ?? worktree.path;
}

/**
 * A worktree of yours (not the current checkout) to use for `person`'s version: one already on
 * their commit, else one that has their branch checked out (Git lets no other checkout take it).
 */
function worktreeFor(
  person: PersonContext,
  local: LocalCode,
): { worktree: LocalWorktree; moveForward: boolean } | null {
  const others = local.worktrees.filter((worktree) => !worktree.current);
  const exact = others.find((worktree) => person.head !== null && worktree.head === person.head);
  if (exact !== undefined) return { worktree: exact, moveForward: false };
  const onBranch = others.find((worktree) => person.branch !== null && worktree.branch === person.branch);
  return onBranch === undefined ? null : { worktree: onBranch, moveForward: true };
}

/**
 * The ways onto `person`'s version with this device's own code as `you` and `local` describe it,
 * and the default one. A worktree already on their version comes first. On a guest, a checkout with
 * no uncommitted workspace changes and no agent at work switches (or moves its branch forward) by
 * default; uncommitted changes inside the specification folders never prevent it, since the flow
 * checks what they would do first. Otherwise, and always on the host (whose branch is everyone's
 * shared specification), a new worktree is the default, which never touches the current checkout.
 * Every unavailable way stays in the list, disabled, with its reason.
 */
export function matchPlan(person: PersonContext, you: PersonContext, local: LocalCode): MatchPlan {
  const { checkout } = local;
  if ("Missing" in checkout) {
    const fixes = fixesFor(checkout.Missing.reason, local);
    return { options: [], primary: null, fixes, reason: missingReason(checkout.Missing.reason) };
  }
  const ready = checkout.Ready;
  const reach = unreachable(person, local);
  const caution = person.branch !== null && person.remote_branch === "NotPushed" ? notPushed : null;
  const options: MatchOption[] = [];

  const existing = worktreeFor(person, local);
  if (existing !== null) {
    const name = worktreeName(existing.worktree);
    options.push({
      route: { kind: "use", ...existing },
      label: `Use your worktree ${name}`,
      disabled: existing.moveForward && reach !== null,
      title: existing.moveForward ? (reach ?? caution) : null,
    });
  }
  const inPlace = you.outside_spec_changes ? workspaceChanges : ready.agent_running ? agentWorking : null;
  const inPlaceCaution = you.is_host ? hostSwitch : caution;
  if (person.branch !== null && you.branch === person.branch) {
    if (you.head !== person.head) {
      options.push({
        route: { kind: "update" },
        label: `Update your ${person.branch}`,
        disabled: reach !== null || inPlace !== null,
        title: reach ?? inPlace ?? inPlaceCaution,
      });
    }
  } else if (person.branch !== null && (existing === null || !existing.moveForward)) {
    options.push({
      route: { kind: "switch" },
      label: `Switch to ${person.branch}`,
      disabled: reach !== null || inPlace !== null,
      title: reach ?? inPlace ?? inPlaceCaution,
    });
  }
  options.push({
    route: { kind: "worktree" },
    label: `Open ${versionName(person)} in new worktree`,
    disabled: reach !== null,
    title: reach ?? caution,
  });

  const available = options.filter((option) => !option.disabled);
  const preferred = (kind: MatchRoute["kind"]) => available.find((option) => option.route.kind === kind);
  const primary =
    preferred("use") ??
    (you.is_host ? undefined : (preferred("switch") ?? preferred("update"))) ??
    preferred("worktree") ??
    available[0] ??
    null;
  return {
    options,
    primary,
    fixes: [],
    reason: primary === null ? (options[0]?.title ?? null) : null,
  };
}

/** The ways in `plan` as menu entries, each choosing its route. */
export function optionActions(plan: MatchPlan, choose: (route: MatchRoute) => void): MenuItemAction[] {
  return plan.options.map((option) => ({
    id: option.route.kind,
    label: option.label,
    disabled: option.disabled,
    title: option.title ?? undefined,
    onSelect: () => {
      choose(option.route);
    },
  }));
}

/** `fix` as a menu entry that chooses it. */
export function fixAction(fix: CheckoutFix, choose: (fix: CheckoutFix) => void): MenuItemAction {
  return {
    id: `${fix.kind}:${fix.label}`,
    label: fix.label,
    onSelect: () => {
      choose(fix);
    },
  };
}

/** Whether a notice offers to match `person`: someone else whose commit differs from yours. */
export function offersMatch(person: PersonContext, you: PersonContext): boolean {
  return !person.is_self && person.head !== null && person.head !== you.head;
}

/** The message that stops the flow when their branch and commit are on no remote this device fetched. */
export const notOnRemote = "Their branch isn't on the remote. Ask them to push it.";

/** The message that stops the flow when the remote has their branch without their latest commit. */
export const latestNotOnRemote = "Their latest commit isn't on the remote. Ask them to push it.";

/** The local branch name a remote-tracking branch is checked out as (`origin/feature/x` gives `feature/x`). */
function localName(remoteBranch: string): string {
  const slash = remoteBranch.indexOf("/");
  return slash < 0 ? remoteBranch : remoteBranch.slice(slash + 1);
}

/**
 * Whether a worktree of `reference` must be a detached copy: a local branch another worktree has
 * checked out cannot be checked out again, and a remote-tracking branch whose local name is taken
 * cannot become a new tracking branch.
 */
function needsDetachedCopy(snapshot: RepositorySnapshot, reference: string): boolean {
  const branch = snapshot.branches.find((candidate) => candidate.reference === reference);
  if (branch === undefined) return false;
  if (!branch.remote) return branch.worktree_path !== null;
  const name = localName(branch.name);
  return snapshot.branches.some((candidate) => !candidate.remote && candidate.name === name);
}

/** Whether `source` lacks something a fetch could bring for `person` (their commit, or a ref at it). */
export function wantsFetch(source: CommitSource, person: PersonContext, local: LocalCode): boolean {
  return local.has_remote && person.branch !== null && !(source.commit_present && source.reference_at_commit);
}

/** Why the flow stops when `source` cannot give their commit, or `null` when the repository holds it. */
function missingCommit(source: CommitSource): string | null {
  if (source.commit_present) return null;
  return source.reference !== null ? latestNotOnRemote : notOnRemote;
}

/** How a new worktree reaches their commit, or why it cannot. */
export type WorktreeStep =
  | { kind: "reference"; reference: string; detached: boolean }
  | { kind: "commit" }
  | { kind: "stop"; message: string };

/** The step for a new worktree after the reads (and a fetch): the ref at their commit, else the commit itself. */
export function worktreeStep(source: CommitSource, snapshot: RepositorySnapshot): WorktreeStep {
  const missing = missingCommit(source);
  if (missing !== null) return { kind: "stop", message: missing };
  if (source.reference !== null && source.reference_at_commit) {
    return {
      kind: "reference",
      reference: source.reference,
      detached: needsDetachedCopy(snapshot, source.reference),
    };
  }
  return { kind: "commit" };
}

/** How switching the current checkout reaches their commit, or why it cannot. */
export type SwitchStep =
  /** Switch to `reference`, which is at their commit. */
  | { kind: "switch"; reference: string }
  /** Switch to your own branch of their branch's name, then move it forward to their commit. */
  | { kind: "switchThenUpdate"; reference: string }
  | { kind: "stop"; message: string; worktree: boolean };

/**
 * The step for Switch after the reads (and a fetch). A local branch of their branch's name that is
 * not at their commit is switched to and then moved forward (Git refuses when it has commits of its
 * own); one that another worktree has stops with that worktree as the way.
 */
export function switchStep(source: CommitSource, snapshot: RepositorySnapshot, branch: string): SwitchStep {
  const missing = missingCommit(source);
  if (missing !== null) return { kind: "stop", message: missing, worktree: false };
  const local = snapshot.branches.find((candidate) => !candidate.remote && candidate.name === branch);
  if (local?.worktree_path != null) {
    return {
      kind: "stop",
      message: `${branch} is checked out in ${local.worktree_path}. Use that worktree, or open their version in a new worktree.`,
      worktree: true,
    };
  }
  if (
    source.reference !== null &&
    source.reference_at_commit &&
    !needsDetachedCopy(snapshot, source.reference)
  ) {
    return { kind: "switch", reference: source.reference };
  }
  if (local !== undefined) return { kind: "switchThenUpdate", reference: local.reference };
  return {
    kind: "stop",
    message: "Their commit isn't on a branch here. Open their version in a new worktree instead.",
    worktree: true,
  };
}

/**
 * Why uncommitted work stops a switch or an update to their commit before Git runs, or `null`.
 * Changes inside the specification folders that their version leaves alone come along.
 */
export function carryStop(carry: SwitchCarry): string | null {
  if (carry.outside_changes) {
    return "You have uncommitted workspace changes. Commit or stash them first, or open their version in a new worktree.";
  }
  const [first, ...rest] = carry.conflicting;
  if (first === undefined) return null;
  const files = rest.length === 0 ? first : `${first} and ${String(rest.length)} more`;
  return `Your uncommitted changes to ${files} differ in their version. Commit them first, or open their version in a new worktree.`;
}

/** The confirmation once this device is on `person`'s version. */
export function matchedText(person: PersonContext, inWorktree: boolean, carried: number): string {
  const same = person.person === "" ? "" : `, same as ${person.person}`;
  const where = inWorktree ? " in a worktree" : "";
  const kept =
    carried === 0
      ? ""
      : carried === 1
        ? " Your specification change came along."
        : " Your specification changes came along.";
  return `You're on ${versionName(person)}${where}${same}.${kept}`;
}
