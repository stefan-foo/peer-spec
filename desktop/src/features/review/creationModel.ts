import { switcherSections } from "../../app/fileStripModel";
import type {
  CreationProposalFile,
  CreationProposalStatus,
  CreationProposalSummary,
  DocumentEntry,
} from "../../generated/bindings";
import { agentName } from "../discussions/discussionModel";

/**
 * Presentation of creation proposals (SPEC-014 T8): what a proposal's state is called, which
 * revision of the discussion's proposal it is, how its files are grouped and which document opens
 * after Create specification. Every rule (status, destination, conflicts, file kinds) is the core's;
 * this only names and orders what the core returned.
 */

/** The record's state, as the card and the review name it. */
export const creationStatusLabels: Readonly<Record<CreationProposalStatus, string>> = {
  Pending: "Waiting for review",
  Superseded: "Replaced by a newer revision",
  Rejected: "Rejected",
  Created: "Created",
};

/**
 * Who proposed it, as proposals name another person's agent (SPEC-009 REQ-085.3): "‹Agent› ·
 * ‹Name›'s agent" for a creation proposal published by someone else's agent, `null` for this
 * person's own agent run.
 */
export function creationProposer(row: CreationProposalSummary): string | null {
  if (row.publication === undefined) return null;
  return `${agentName(row.publication.agent_provider)} · ${row.publication.person_label}'s agent`;
}

/** Only a Pending proposal can be created or rejected; the others are read-only history. */
export function isDecidable(status: CreationProposalStatus): boolean {
  return status === "Pending";
}

/**
 * The revision number of each proposal: 1 for a proposal without a predecessor in the
 * discussion, else one more than its predecessor's. `rows` is the core's list in creation order,
 * so a predecessor always comes before its revision.
 */
export function revisionNumbers(rows: readonly CreationProposalSummary[]): ReadonlyMap<string, number> {
  const numbers = new Map<string, number>();
  for (const row of rows) {
    const previous = row.predecessor_id === null ? undefined : numbers.get(row.predecessor_id);
    numbers.set(row.proposal_id, (previous ?? 0) + 1);
  }
  return numbers;
}

/** One file of the review's file list, in a folder section like the document switcher's. */
export interface CreationFileItem {
  path: string;
  /** The file name inside a folder section, the relative path elsewhere. */
  label: string;
  /** The section heading this item starts ("adrs/", "Other files"), or `null`. */
  heading: string | null;
}

/**
 * The proposed files grouped as the document switcher groups a specification's documents:
 * top-level Markdown first (`requirements.md`, `design.md`, `tasks.md` leading), then one section
 * per folder, then files that are not Markdown. A file is Markdown when the core rendered it.
 */
export function creationFileItems(files: readonly CreationProposalFile[]): CreationFileItem[] {
  const entries: DocumentEntry[] = files.map((file) => ({
    relative_path: file.relative_path,
    title: file.relative_path,
    kind: file.html === null ? "SourceText" : "Markdown",
    size: file.source.length,
  }));
  return switcherSections(entries).flatMap((section) =>
    section.documents.map((document, index) => ({
      path: document.path,
      label: document.label,
      heading: index === 0 ? section.heading : null,
    })),
  );
}

/**
 * The document the new specification opens at (REQ-081.3): `requirements.md` when the inventory
 * lists it as Markdown, else its first Markdown file in inventory order; `null` without one.
 */
export function createdSpecificationDocument(entries: readonly DocumentEntry[]): string | null {
  const markdown = entries.filter((entry) => entry.kind === "Markdown");
  return (
    markdown.find((entry) => entry.relative_path === "requirements.md")?.relative_path ??
    markdown[0]?.relative_path ??
    null
  );
}
