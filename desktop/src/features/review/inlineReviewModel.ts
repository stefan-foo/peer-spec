import protocol from "../../../../renderer/protocol.json";
import type { DocumentEntry, InlinePassage, ProposalDetail } from "../../generated/bindings";
import type { Decision } from "./reviewModel";
import type { OutstandingSuggestion } from "./specificationReview";

/** A core-placed passage; its identity stays stable as its evidence is refreshed. */
export interface ReviewPassage extends OutstandingSuggestion {
  id: string;
  path: string;
  documentRevision: string;
  passage: InlinePassage;
}

/** One part of a passage id in the renderer's identifier alphabet; `_` escapes every other byte. */
function identifierPart(text: string): string {
  return Array.from(new TextEncoder().encode(text), (byte) => {
    const character = String.fromCharCode(byte);
    return /[A-Za-z0-9.-]/.test(character)
      ? character
      : `_${byte.toString(16).toUpperCase().padStart(2, "0")}`;
  }).join("");
}

/**
 * The passage's stable identity, also its inline slot id: the renderer accepts only
 * `[A-Za-z0-9._~-]` there, so each part is escaped and the parts are joined with `~`.
 */
export function passageId(proposalId: string, path: string, blockId: string): string {
  return [proposalId, path, blockId].map(identifierPart).join("~");
}

/** Document inventory order, then core span order; equal spans keep core proposal/block order. */
export function orderedPassages(
  suggestions: readonly OutstandingSuggestion[],
  documents: readonly DocumentEntry[],
): ReviewPassage[] {
  return documents.flatMap((document) =>
    suggestions
      .flatMap((suggestion) =>
        suggestion.presentation.files.flatMap((file) => {
          if (!("Placed" in file.placement) || file.relative_path !== document.relative_path) return [];
          const { document_revision, passages } = file.placement.Placed;
          return passages.map((passage) => ({
            ...suggestion,
            id: passageId(
              suggestion.presentation.detail.summary.proposal_id,
              file.relative_path,
              passage.block_id,
            ),
            path: file.relative_path,
            documentRevision: document_revision,
            passage,
          }));
        }),
      )
      .sort((a, b) => a.passage.span_index - b.passage.span_index),
  );
}

/** Span indexes from another revision are never sent to the document renderer. */
export function documentPassages(
  passages: readonly ReviewPassage[],
  path: string,
  revision: string | null,
): { placed: ReviewPassage[]; overflow: Set<string> } {
  const groups = new Map<string, ReviewPassage[]>();
  for (const passage of passages) {
    if (passage.path !== path || passage.documentRevision !== revision) continue;
    const id = passage.presentation.detail.summary.proposal_id;
    const group = groups.get(id) ?? [];
    group.push(passage);
    groups.set(id, group);
  }
  const placed: ReviewPassage[] = [];
  const overflow = new Set<string>();
  for (const [id, group] of groups) {
    // Like Swift, keep a proposal's passages together within the existing protocol's bound.
    if ((placed.length + group.length) * 2 > protocol.limits.maximumInlineSlots) overflow.add(id);
    else placed.push(...group);
  }
  return { placed: placed.sort((a, b) => a.passage.span_index - b.passage.span_index), overflow };
}

export function unplacedSuggestions(
  suggestions: readonly OutstandingSuggestion[],
  path: string,
  revision: string | null,
  overflow: ReadonlySet<string>,
): OutstandingSuggestion[] {
  return suggestions.filter(
    ({ presentation }) =>
      overflow.has(presentation.detail.summary.proposal_id) ||
      presentation.files.some((file) => {
        if ("Unplaced" in file.placement) return file.placement.Unplaced.reason !== "NotOutstanding";
        return file.relative_path === path && file.placement.Placed.document_revision !== revision;
      }),
  );
}

/** Counts are sums of the exact core preview blocks, never inferred from diff rows or HTML. */
export function changeCounts(
  suggestions: readonly OutstandingSuggestion[],
  documents: readonly DocumentEntry[],
): { path: string; count: number }[] {
  const counts = new Map<string, number>();
  for (const { presentation } of suggestions)
    for (const file of presentation.detail.files) {
      if (file.blocks.length > 0)
        counts.set(file.relative_path, (counts.get(file.relative_path) ?? 0) + file.blocks.length);
    }
  const paths = [...documents.map((document) => document.relative_path), ...counts.keys()];
  return [...new Set(paths)].flatMap((path) => {
    const count = counts.get(path);
    return count === undefined ? [] : [{ path, count }];
  });
}

export function suggestionRecord(detail: ProposalDetail): string {
  const files = detail.files.filter((file) => file.blocks.length > 0);
  const changes = files.reduce((count, file) => count + file.blocks.length, 0);
  return `Suggested ${String(changes)} ${changes === 1 ? "change" : "changes"} in ${String(files.length)} ${files.length === 1 ? "file" : "files"}`;
}

/** Steps across documents without wrapping; a fresh selection starts in the shown document. */
export function adjacentPassage(
  passages: readonly ReviewPassage[],
  selectedId: string | null,
  path: string,
  direction: -1 | 1,
): ReviewPassage | null {
  const index = passages.findIndex((passage) => passage.id === selectedId);
  if (index >= 0) return passages[index + direction] ?? null;
  const inDocument = passages.filter((passage) => passage.path === path);
  return (direction === 1 ? (inDocument[0] ?? passages[0]) : (inDocument.at(-1) ?? passages.at(-1))) ?? null;
}

/** Stops at the first refusal; later proposals retain the exact evidence the bar displayed. */
export async function decideSuggestions(
  suggestions: readonly OutstandingSuggestion[],
  kind: "acceptAll" | "reject",
): Promise<boolean> {
  for (const { review, presentation } of suggestions)
    if (!(await review.decide(presentation, { kind }))) return false;
  return true;
}

/**
 * The decision a passage's own Accept or Reject control would send, or `null` while the core, a
 * decision in flight or missing acceptance evidence forbids it. Accept takes only this changed
 * block when the core allows that, otherwise the entire suggestion. The pointer controls and the
 * review keys both use it, so they can never offer different decisions.
 */
export function inlineDecision(entry: ReviewPassage, kind: "accept" | "reject"): Decision | null {
  const { decisions, detail } = entry.presentation;
  const view = entry.review.getSnapshot();
  if (view.deciding !== null) return null;
  if (kind === "reject") return decisions.reject === "Available" ? { kind: "reject" } : null;
  const block = decisions.accept_block === "Available";
  const availability = block ? decisions.accept_block : decisions.accept_all;
  if (
    availability !== "Available" ||
    view.acceptUnavailable.has(detail.summary.proposal_id) ||
    detail.acceptance_digest === null
  )
    return null;
  return block
    ? { kind: "acceptBlock", relativePath: entry.path, blockId: entry.passage.block_id }
    : { kind: "acceptAll" };
}
