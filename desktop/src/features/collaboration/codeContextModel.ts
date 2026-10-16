import { pluralize } from "../../components/pluralize";
import type { CodeContextStatus, CommitDistance, LocalCode, PersonContext } from "../../generated/bindings";

/**
 * Wording of everyone's code context in a shared specification (SPEC-009 D16). Whether people's
 * code matches is the core's rule (`collaboration_context`); this file only words what it found.
 */

/** Why a different checkout matters, behind the warning's info icon. */
export const codeContextExplanation =
  "Each person's agents read their own workspace. When the commits differ, or someone has uncommitted workspace changes, the agents answer from different workspaces. Nothing is blocked: check out the same commit to align. Changes to the specification files never count.";

/** Where a person's checkout is: "feature/x @abc1234", or "a detached HEAD @abc1234". */
export function codeLocation(person: PersonContext): string | null {
  if (person.head_short === null) return null;
  return `${person.branch ?? "a detached HEAD"} @${person.head_short}`;
}

/** Whether this person's code differs from the host's. */
function diverges(person: PersonContext): boolean {
  return person.state === "DifferentCommit" || person.state === "UncommittedCode";
}

/** "Ana is on feature/x @abc1234", "you are on main @def5678 with uncommitted workspace changes". */
function describe(person: PersonContext): string {
  const subject = person.is_self ? "you" : person.person;
  const location = codeLocation(person);
  const changes = person.outside_spec_changes ? " with uncommitted workspace changes" : "";
  if (location === null) {
    return person.outside_spec_changes
      ? `${subject} ${person.is_self ? "have" : "has"} uncommitted workspace changes`
      : `${subject} ${person.is_self ? "have" : "has"} no workspace context`;
  }
  return `${subject} ${person.is_self ? "are" : "is"} on ${location}${changes}`;
}

/**
 * The warning shown when people's code differs, for example
 * "Different workspaces: Ana is on feature/x @abc1234 · you are on main @def5678"; `null` when aligned.
 * It names everyone who differs, then the host they differ from, and the person themselves last.
 */
export function divergenceText(context: CodeContextStatus): string | null {
  if (context.aligned) return null;
  const others = context.people.filter((person) => !person.is_self);
  const named = others.filter(diverges);
  const host = others.find((person) => person.is_host);
  if (diverges(context.you) && host !== undefined && !named.includes(host)) named.push(host);
  const parts = [...named.map(describe), describe(context.you)];
  return `Different workspaces: ${parts.join(" · ")}`;
}

/** The code part of a person's avatar tooltip: "feature/x @abc1234 · uncommitted workspace changes". */
export function codeNote(person: PersonContext): string | null {
  const parts = [codeLocation(person), person.outside_spec_changes ? "uncommitted workspace changes" : null];
  const shown = parts.filter((part): part is string => part !== null);
  return shown.length === 0 ? null : shown.join(" · ");
}

/**
 * How a different commit compares with the host's, as the core counted it: "2 commits ahead",
 * "1 commit behind", "2 ahead, 1 behind"; "different commit" when the core could not count it.
 */
function differentCommit(distance: CommitDistance | null): string {
  if (distance === null) return "different commit";
  if (distance.behind === 0) return `${pluralize(distance.ahead, "commit")} ahead`;
  if (distance.ahead === 0) return `${pluralize(distance.behind, "commit")} behind`;
  return `${String(distance.ahead)} ahead, ${String(distance.behind)} behind`;
}

/**
 * The code part of a person's row, without the commit hash (the tooltip has it): the branch, how the
 * commit compares with the host's, and uncommitted workspace changes. "feature/x · 2 commits ahead",
 * "feature/x · different commit" (not counted), "main · same as host", "main · uncommitted workspace
 * changes"; the host's own row has no comparison.
 */
export function codeSummary(person: PersonContext): string | null {
  if (person.head_short === null && !person.outside_spec_changes) return null;
  const comparison = person.is_host
    ? null
    : person.state === "DifferentCommit"
      ? differentCommit(person.distance)
      : person.state === "Matches"
        ? "same as host"
        : null;
  const parts = [
    person.head_short === null ? null : (person.branch ?? "a detached HEAD"),
    comparison,
    person.outside_spec_changes ? "uncommitted workspace changes" : null,
  ];
  return parts.filter((part): part is string => part !== null).join(" · ");
}

/**
 * The code context of an avatar's person: this device's person, else the person with the same
 * device key pin. Names are display only, so two people with the same name never share a context.
 */
export function personFor(
  context: CodeContextStatus | null,
  avatar: { isSelf: boolean; pin: string | null },
): PersonContext | null {
  if (context === null) return null;
  return (
    context.people.find((person) =>
      avatar.isSelf ? person.is_self : !person.is_self && person.pin !== null && person.pin === avatar.pin,
    ) ?? null
  );
}

/**
 * The sidebar footer's label for the checkout a joined specification's agents read: its branch,
 * or in short why there is none.
 */
export function checkoutLabel(local: LocalCode | null, you: PersonContext | null): string {
  if (local === null) return "Checking checkout…";
  if ("Missing" in local.checkout) {
    const { reason } = local.checkout.Missing;
    if (typeof reason === "object") return "Checkout not trusted";
    switch (reason) {
      case "NotRead":
        return "Checking checkout…";
      case "SeveralCheckouts":
        return "Choose checkout";
      case "CheckoutClosed":
      case "NotInProject":
      case "NotGit":
      case "NoRepositoryShared":
      case "NoMatchingProject":
        return "No checkout";
    }
  }
  if (you === null || you.head_short === null) return local.checkout.Ready.project_label;
  return you.branch ?? `Detached · ${you.head_short}`;
}
