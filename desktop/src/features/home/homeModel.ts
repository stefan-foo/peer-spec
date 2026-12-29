import { specificationLabel } from "../projects/specificationLabel";
import type { IconName } from "../../components";
import type {
  CatalogPresentation,
  DiscussionAttention,
  DiscussionGroup,
  DiscussionInboxRow,
  DiscussionSummary,
  DocumentReading,
  SpecificationRow,
} from "../../generated/bindings";
import {
  type AttentionBadge,
  activityTime,
  attentionBadge,
  displayTitle,
  rowIcon,
  waitsForPerson,
} from "../discussions/discussionModel";

/**
 * Presentation of Home and a project's page (SPEC-014 D6, SPEC-015 REQ-096): Needs you, Working,
 * Continue, the project's specification list and the sidebar's count. Which discussions wait,
 * their groups, the count and the order are the core's (`discussion_inbox`); this file only words
 * and cuts them for the page.
 */

/** The sidebar badge's text: the count, or "99+" beyond what a badge has room for. */
export function countLabel(count: number): string {
  return count > 99 ? "99+" : String(count);
}

/** The inbox groups the sidebar's Home count and Agent status list: what waits for the person, then unread ones. */
const stripGroups: ReadonlySet<DiscussionGroup> = new Set(["NeedsInput", "ReadyForReview", "Unread"]);

/** The rows of an inbox page in {@link stripGroups}, in the core's order (group, then activity). */
export function stripRows(items: ReadonlyArray<DiscussionInboxRow>): DiscussionInboxRow[] {
  return items.filter(({ discussion }) => discussion.group !== null && stripGroups.has(discussion.group));
}

/** One row of the strip as it is drawn and spoken. */
export interface WaitingRow {
  id: string;
  /** `null` for a project discussion, which belongs to no specification. */
  specificationId: string | null;
  scope: DiscussionSummary["scope"];
  icon: IconName;
  title: string;
  /** What the discussion needs, when the core says so; unread alone shows only the dot. */
  badge: AttentionBadge | null;
  unread: boolean;
  /** The specification's title, else its project's; `null` when the core names neither. */
  specificationTitle: string | null;
  /** Relative time of the last activity; `null` when the core reported none. */
  time: { text: string; full: string } | null;
  /** The row's spoken name. */
  spoken: string;
}

/** Words one waiting discussion for its row. */
export function waitingRow(item: DiscussionInboxRow, now: Date): WaitingRow {
  const { discussion } = item;
  const title = displayTitle(discussion.title);
  const badge = discussion.attention === null ? null : attentionBadge(discussion.attention);
  const time = discussion.group === "Working" ? null : activityTime(discussion.last_activity_at, now);
  const specificationTitle = item.specification_title ?? item.project_title;
  const status =
    badge?.description ??
    (discussion.group === "Working" ? "Working" : discussion.is_unread ? "Unread messages" : null);
  return {
    id: discussion.id,
    specificationId: discussion.specification_id,
    scope: discussion.scope,
    icon: rowIcon(discussion.scope, undefined),
    title,
    badge,
    unread: discussion.is_unread,
    specificationTitle,
    time,
    spoken: [title, specificationTitle, status, time?.full ?? null]
      .filter((part) => part !== null)
      .join(", "),
  };
}

/** The action that resolves a waiting item, as its row names it. */
export type ResolvingAction = "Answer" | "Review" | "Open";

/**
 * What Home offers for one item that needs the person (REQ-096.1): a question is answered in the
 * row itself, a suggestion or proposal is reviewed where it lives, and a failed run or a paused
 * queue is opened on its thread, where Continue conversation and the queue's Resume are. The core
 * decides that the item waits and why (`attention`); this only names the one action.
 */
export function resolvingAction(attention: DiscussionAttention | null): ResolvingAction {
  switch (attention) {
    case "Question":
      return "Answer";
    case "Review":
      return "Review";
    case "AgentRequest":
    case "RunFailed":
    case "QueuePaused":
    case null:
      return "Open";
  }
}

/** The rows of an inbox page that wait for the person, in the core's order. */
export function needsYouRows(items: ReadonlyArray<DiscussionInboxRow>): DiscussionInboxRow[] {
  return items.filter(({ discussion }) => waitsForPerson(discussion.group));
}

/** The rows of an inbox page whose agent is working now, in the core's order. */
export function workingRows(items: ReadonlyArray<DiscussionInboxRow>): DiscussionInboxRow[] {
  return items.filter(({ discussion }) => discussion.group === "Working");
}

/** A project discussion that carries a creation proposal waiting for review (SPEC-014). */
export function isProposalRow({ discussion, specification_id }: DiscussionInboxRow): boolean {
  return specification_id === null && discussion.attention === "Review";
}

/** The rows of a project’s inbox that are its own discussions, not those of its specifications. */
export function projectDiscussionRows(items: ReadonlyArray<DiscussionInboxRow>): DiscussionInboxRow[] {
  return items.filter(({ specification_id }) => specification_id === null);
}

/** One line of Needs you, Working or a project’s discussions. */
export interface DiscussionLine {
  id: string;
  title: string;
  /** What it needs, in a word: Question, Review, Failed, Paused or (a creation proposal) Proposal. */
  kind: AttentionBadge | null;
  /** It is a fork, which can have the title of its source. */
  isFork: boolean;
  /** The specification and project it is in, and when it last moved. */
  caption: string;
  /** The core's attention state; colours the kind. */
  attention: DiscussionAttention | null;
  /** The action that resolves it. */
  action: ResolvingAction;
  /** The row’s spoken name. */
  spoken: string;
}

/** Words one inbox row for Home. */
export function discussionLine(item: DiscussionInboxRow, now: Date): DiscussionLine {
  const { discussion } = item;
  const title = displayTitle(discussion.title);
  const base = discussion.attention === null ? null : attentionBadge(discussion.attention);
  const kind =
    base !== null && isProposalRow(item)
      ? { ...base, label: "Proposal", description: "The agent proposes a new specification" }
      : base;
  const time = discussion.group === "Working" ? null : activityTime(discussion.last_activity_at, now);
  const caption = [item.specification_title, item.project_title, time?.text]
    .filter((part): part is string => part !== null && part !== undefined)
    .join(" · ");
  return {
    id: discussion.id,
    title,
    kind,
    attention: discussion.attention,
    isFork: discussion.is_fork,
    caption,
    action: resolvingAction(discussion.attention),
    spoken: [title, discussion.is_fork ? "Fork" : undefined, kind?.description, caption]
      .filter((part) => part !== undefined && part !== "")
      .join(", "),
  };
}

/** Recent specifications Home lists (Q2). */
export const continueCount = 6;

/** One entry of Continue: a recently read specification and the document it was left at. */
export interface ContinueLine {
  specificationId: string;
  title: string;
  /** The document it was left at, as the core’s inventory path. */
  path: string;
  /** The document’s file name and its project. */
  caption: string;
}

/**
 * Continue: the newest readings (one per specification, as the core lists them) of specifications
 * the catalog shows and can open, at most {@link continueCount}. A reading of a specification that
 * is archived, closed or unavailable is not offered: it could not be opened.
 */
export function continueLines(
  recent: ReadonlyArray<DocumentReading>,
  presentation: CatalogPresentation | null,
): ContinueLine[] {
  if (presentation === null) return [];
  const lines: ContinueLine[] = [];
  for (const reading of recent) {
    const project = presentation.projects.find((candidate) =>
      candidate.specifications.some((specification) => specification.id === reading.specification_id),
    );
    const specification = (project?.specifications ?? presentation.standalone_specs).find(
      (candidate) => candidate.id === reading.specification_id,
    );
    if (specification === undefined || !specification.available) continue;
    const file = reading.relative_path.endsWith("/spec.md")
      ? reading.relative_path
      : (reading.relative_path.split("/").at(-1) ?? reading.relative_path);
    lines.push({
      specificationId: specification.id,
      title: specificationLabel(specification),
      path: reading.relative_path,
      caption: project === undefined ? file : `${file} · ${project.label}`,
    });
    if (lines.length === continueCount) break;
  }
  return lines;
}

/** One row of a project page’s specification table. */
export interface SpecificationLine {
  id: string;
  title: string;
  /** Relative time of the last activity; `null` when the core reported none. */
  activity: { text: string; full: string } | null;
  available: boolean;
}

/** Words a project’s specifications, in the catalog’s order. */
export function specificationLines(
  specifications: ReadonlyArray<SpecificationRow>,
  now: Date,
): SpecificationLine[] {
  return specifications.map((specification) => ({
    id: specification.id,
    title: specificationLabel(specification),
    activity: activityTime(specification.last_activity_at, now),
    available: specification.available,
  }));
}

/** One join request under Needs you (SPEC-018 REQ-111.5): "Mina is asking to join", where, and its key. */
export interface JoinRequestLine {
  key: string;
  specificationId: string;
  title: string;
  /** The specification's title, when the catalog lists it. */
  caption: string | null;
  spoken: string;
}

/** Words the window's join requests for Needs you, in the core's order, titled from the catalog. */
export function joinRequestLines(
  requests: ReadonlyArray<{ key: string; specificationId: string; request: { label: string } }>,
  presentation: CatalogPresentation | null,
): JoinRequestLine[] {
  const titles = new Map(
    [
      ...(presentation?.projects.flatMap((project) => project.specifications) ?? []),
      ...(presentation?.standalone_specs ?? []),
    ].map((specification) => [specification.id, specification.title]),
  );
  return requests.map(({ key, specificationId, request }) => {
    const caption = titles.get(specificationId) ?? null;
    const title = `${request.label} is asking to join`;
    return {
      key,
      specificationId,
      title,
      caption,
      spoken: caption === null ? title : `${title} ${caption}`,
    };
  });
}
