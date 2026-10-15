/**
 * Skill mentions in the composer's text (`conversations-review.md` §7, `SkillMentionProjection`).
 *
 * A selected skill is saved in the draft as the core's canonical Markdown link, which is long and
 * unreadable. The composer shows it as the compact name `$name` and remembers, for each such name,
 * the canonical text it stands for. Only a name that is still exactly as it was inserted serializes
 * back to its canonical link; an edit that touches it makes it ordinary text. The core's codec
 * decides which links are mentions (`locate_skill_mentions`); this file only moves between the two
 * texts and keeps the ranges right while the person types. Ranges are UTF-16 code units, which are
 * the textarea's and the core's `start_utf16` coordinates.
 */
import type { AgentSkill, LocatedSkillMention, PersonRef } from "../../generated/bindings";
import { type PeerToken, encodePeerToken, locatePeerTokens, peerTokenLabel } from "./peerTokens";

/**
 * One mention in the displayed text: where `$name` (or an agent or person token, SPEC-018 §4.1) is,
 * and the canonical link it stands for.
 */
export interface ProjectedMention {
  start: number;
  end: number;
  /** The canonical Markdown link. */
  source: string;
  /** The tooltip: the skill's `SKILL.md` path, or whom a token names. */
  path: string;
  /**
   * What an agent or person token names; absent for a skill. A token is not editable: an edit that
   * touches it removes all of it (see {@link editProjectionAt}).
   */
  peer?: PeerToken;
}

/** The text a person sees and edits, with the mentions in it. */
export interface Projection {
  text: string;
  mentions: readonly ProjectedMention[];
}

export const emptyProjection: Projection = { text: "", mentions: [] };

/** The displayed form of a mention. */
export function displayName(name: string): string {
  return `$${name}`;
}

/** The people a reader knows by identity, for the labels of tokens. */
export type PeopleByIdentity = ReadonlyMap<string, PersonRef>;

const noPeople: PeopleByIdentity = new Map();

/** A token as the reader sees it: its label and its tooltip. */
function shownToken(
  token: PeerToken,
  stored: string,
  people: PeopleByIdentity,
): { shown: string; title: string } {
  const shown = peerTokenLabel(token, people) ?? stored;
  return { shown, title: token.kind === "agent" && shown === "@agent" ? "Your agent" : shown.slice(1) };
}

/**
 * Shows `body` (canonical text) with every mention the core located as its compact name and every
 * agent or person token as its label for this reader. `located` is in source order, as the core
 * returns it.
 */
export function projectBody(
  body: string,
  located: readonly LocatedSkillMention[],
  people: PeopleByIdentity = noPeople,
): Projection {
  const found = [
    ...located.map((mention) => ({
      start: mention.start_utf16,
      end: mention.end_utf16,
      shown: displayName(mention.name),
      path: mention.path,
      peer: undefined as PeerToken | undefined,
    })),
    ...locatePeerTokens(body).map(({ start, end, token, stored }) => {
      const { shown, title } = shownToken(token, stored, people);
      return { start, end, shown, path: title, peer: token };
    }),
  ].sort((a, b) => a.start - b.start);
  let text = "";
  let cursor = 0;
  const mentions: ProjectedMention[] = [];
  for (const mention of found) {
    const { start, end, shown, peer } = mention;
    if (start < cursor || end > body.length) continue;
    text += body.slice(cursor, start);
    mentions.push({
      start: text.length,
      end: text.length + shown.length,
      source: body.slice(start, end),
      path: mention.path,
      ...(peer === undefined ? {} : { peer }),
    });
    text += shown;
    cursor = end;
  }
  return { text: text + body.slice(cursor), mentions };
}

/** `first`, then `separator`, then `second`, with every mention of both kept at its new place. */
export function joinProjections(first: Projection, separator: string, second: Projection): Projection {
  const offset = first.text.length + separator.length;
  return {
    text: first.text + separator + second.text,
    mentions: [
      ...first.mentions,
      ...second.mentions.map((mention) => ({
        ...mention,
        start: mention.start + offset,
        end: mention.end + offset,
      })),
    ],
  };
}

/** The canonical text to save and submit: each mention replaced by its link. */
export function sourceOf(projection: Projection): string {
  return sourceOfRange(projection, 0, projection.text.length);
}

/**
 * The canonical text of `start..end` of the displayed text, for copying: a mention wholly inside
 * the range is its link; one the range cuts through is the plain text it shows.
 */
export function sourceOfRange(projection: Projection, start: number, end: number): string {
  let out = "";
  let cursor = start;
  for (const mention of projection.mentions) {
    if (mention.end <= start || mention.start >= end) continue;
    if (mention.start < start || mention.end > end) continue;
    out += projection.text.slice(cursor, mention.start) + mention.source;
    cursor = mention.end;
  }
  return out + projection.text.slice(cursor, end);
}

/**
 * The projection after the person edited the displayed text to `next`. The edit is the one
 * contiguous change between the two texts: mentions before it stay, mentions after it move by its
 * length, and a skill mention it touches (inside it, or cut by it) becomes ordinary text.
 *
 * Comparing the two texts alone cannot tell where a repeated character was typed (an `o` typed
 * inside `$foo` looks like one typed after it). `caret` is the caret after the edit: typing,
 * deleting, pasting and cutting leave the text after the caret as it was, so the change ends there.
 * When the text after the caret does not match (a spelling correction, an input method), the
 * texts are compared alone.
 */
export function editProjection(projection: Projection, next: string, caret?: number): Projection {
  return editProjectionAt(projection, next, caret).projection;
}

/**
 * {@link editProjection}, with tokens kept whole: an edit that touches an agent or person token
 * removes what is left of it, as Backspace removes a chip. Returns the caret in the resulting text
 * (`caret` moved by what was removed before it; the end of the change when no caret was given).
 */
export function editProjectionAt(
  projection: Projection,
  next: string,
  caret?: number,
): { projection: Projection; caret: number } {
  const previous = projection.text;
  if (previous === next) return { projection, caret: caret ?? next.length };
  const limit = Math.min(previous.length, next.length);
  let prefix = 0;
  while (prefix < limit && previous.charCodeAt(prefix) === next.charCodeAt(prefix)) prefix += 1;
  let suffix = 0;
  const tail = caret === undefined || caret < 0 || caret > next.length ? undefined : next.length - caret;
  if (tail !== undefined && tail <= previous.length && previous.endsWith(next.slice(next.length - tail))) {
    suffix = tail;
    prefix = Math.min(prefix, previous.length - suffix, next.length - suffix);
  } else {
    while (
      suffix < limit - prefix &&
      previous.charCodeAt(previous.length - 1 - suffix) === next.charCodeAt(next.length - 1 - suffix)
    ) {
      suffix += 1;
    }
  }
  const removedEnd = previous.length - suffix;
  const delta = next.length - previous.length;
  const kept: ProjectedMention[] = [];
  // What is left of the tokens the edit touched, in the coordinates of `next`.
  const remnants: { start: number; end: number }[] = [];
  for (const mention of projection.mentions) {
    if (mention.end <= prefix) {
      kept.push(mention);
    } else if (mention.start >= removedEnd) {
      kept.push({ ...mention, start: mention.start + delta, end: mention.end + delta });
    } else if (mention.peer !== undefined) {
      if (mention.start < prefix) remnants.push({ start: mention.start, end: prefix });
      if (mention.end > removedEnd) remnants.push({ start: removedEnd + delta, end: mention.end + delta });
    }
  }
  let text = next;
  let at = caret ?? next.length - suffix;
  let mentions = kept;
  for (const remnant of remnants.sort((a, b) => b.start - a.start)) {
    const length = remnant.end - remnant.start;
    text = text.slice(0, remnant.start) + text.slice(remnant.end);
    if (at >= remnant.end) at -= length;
    else if (at > remnant.start) at = remnant.start;
    mentions = mentions.map((mention) =>
      mention.start >= remnant.end
        ? { ...mention, start: mention.start - length, end: mention.end - length }
        : mention,
    );
  }
  return { projection: { text, mentions }, caret: at };
}

/** What replaces a range of the displayed text: its text and the mentions in it (offsets within it). */
export interface Insertion {
  text: string;
  mentions: readonly ProjectedMention[];
}

/** Replaces `start..end` of the displayed text with `insertion`, keeping the mentions around it. */
export function replaceRange(
  projection: Projection,
  start: number,
  end: number,
  insertion: Insertion,
): Projection {
  const delta = insertion.text.length - (end - start);
  const mentions: ProjectedMention[] = [];
  for (const mention of projection.mentions) {
    if (mention.end <= start) mentions.push(mention);
    else if (mention.start >= end) {
      mentions.push({ ...mention, start: mention.start + delta, end: mention.end + delta });
    }
  }
  for (const inserted of insertion.mentions) {
    mentions.push({ ...inserted, start: inserted.start + start, end: inserted.end + start });
  }
  mentions.sort((a, b) => a.start - b.start);
  return {
    text: projection.text.slice(0, start) + insertion.text + projection.text.slice(end),
    mentions,
  };
}

/** Shows canonical text (a pasted selection, a skill's `mention`, tokens) as an {@link Insertion}. */
export function insertionOf(
  source: string,
  located: readonly LocatedSkillMention[],
  people: PeopleByIdentity = noPeople,
): Insertion {
  const projected = projectBody(source, located, people);
  return { text: projected.text, mentions: projected.mentions };
}

/** A selected skill as it is inserted: its compact name and a space, standing for the core's canonical mention. */
export function insertionForSkill(skill: Pick<AgentSkill, "name" | "path" | "mention">): Insertion {
  const shown = displayName(skill.name);
  return {
    text: `${shown} `,
    mentions: [{ start: 0, end: shown.length, source: skill.mention, path: skill.path }],
  };
}

/**
 * A token as it is inserted: its label for this reader and a space, standing for its canonical
 * link. `name` is the person's name for a person token.
 */
export function insertionForPeer(
  token: PeerToken,
  name: string,
  people: PeopleByIdentity = noPeople,
): Insertion {
  const { shown, title } = shownToken(token, token.kind === "agent" ? "@agent" : `@${name}`, people);
  return {
    text: `${shown} `,
    mentions: [
      { start: 0, end: shown.length, source: encodePeerToken(token, name), path: title, peer: token },
    ],
  };
}

/** The mention that covers the character at `offset`, if any. */
export function mentionAt(projection: Projection, offset: number): ProjectedMention | undefined {
  return projection.mentions.find((mention) => mention.start <= offset && offset < mention.end);
}
