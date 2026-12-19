import { specificationLabel } from "../projects/specificationLabel";
import type { AppCommand } from "../../app/appCommands";
import type { CatalogPresentation, DiscussionSummary, SpecificationRow } from "../../generated/bindings";
import { displayTitle } from "../discussions/discussionModel";

/**
 * The command palette's pure model: the things it can open or run as entries, and the matching and
 * ranking of those entries for what the person typed. It reads nothing and starts nothing; the
 * view hands it data the interface already holds (the keymap, the catalog, the shown
 * specification's discussions).
 */

/** The kinds of result, in the order they are listed when nothing was typed. */
export type PaletteGroup = "commands" | "specifications" | "discussions";

const groupOrder: readonly PaletteGroup[] = ["commands", "specifications", "discussions"];

const groupHeadings: Readonly<Record<PaletteGroup, string>> = {
  commands: "Commands",
  specifications: "Specifications",
  discussions: "Discussions",
};

/** What choosing an entry does. */
export type PaletteAction =
  | { kind: "command"; command: AppCommand }
  | { kind: "specification"; specificationId: string }
  | { kind: "discussion"; discussion: DiscussionSummary };

/** One thing the palette can open or run. */
export interface PaletteEntry {
  /** Unique across groups; it is the option id. */
  id: string;
  group: PaletteGroup;
  label: string;
  /** A secondary line (the project of a specification), matched with less weight than the label. */
  detail?: string;
  /** The shortcut as the platform spells it, shown right-aligned. */
  shortcut?: string;
  action: PaletteAction;
}

/** A group of results with its heading. */
export interface PaletteSection {
  group: PaletteGroup;
  heading: string;
  entries: PaletteEntry[];
}

/**
 * The commands the palette offers, most useful first. Quit is left out so a stray Return cannot
 * start closing the app, and the palette's own command is pointless in it.
 */
export const paletteCommands: readonly AppCommand[] = [
  "add_specification",
  "join_specification",
  "search_projects",
  "toggle_discussions_panel",
  "switch_specification",
  "show_activity",
  "show_notifications",
  "find_in_document",
  "read_mode",
  "source_mode",
  "next_file",
  "previous_file",
  "toggle_sidebar",
  "add_project",
  "refresh_project",
  "show_repositories",
  "rename_project",
  "close_project",
  "zoom_in",
  "zoom_out",
  "zoom_actual",
  "open_settings",
];

/** How many results of each group are shown while nothing is typed. */
const idleLimits: Readonly<Record<PaletteGroup, number>> = {
  commands: 5,
  specifications: 6,
  discussions: 4,
};

/** How many results of each group are shown for a query. */
const queryLimits: Readonly<Record<PaletteGroup, number>> = {
  commands: 8,
  specifications: 8,
  discussions: 6,
};

/** The command entries for the commands that are `available` now, in the palette's order. */
export function commandEntries(
  available: (command: AppCommand) => boolean,
  label: (command: AppCommand) => string,
  shortcut: (command: AppCommand) => string,
): PaletteEntry[] {
  return paletteCommands
    .filter((command) => available(command))
    .map((command) => ({
      id: `command:${command}`,
      group: "commands",
      label: label(command),
      shortcut: shortcut(command),
      action: { kind: "command", command },
    }));
}

function specificationEntry(specification: SpecificationRow, projectLabel: string | null): PaletteEntry {
  const place = projectLabel ?? "Opened specification";
  return {
    id: `specification:${specification.id}`,
    group: "specifications",
    label: specificationLabel(specification),
    detail: specification.available ? place : `${place} · Unavailable`,
    action: { kind: "specification", specificationId: specification.id },
  };
}

/** The specification entries of the catalog as the core ordered it: projects first, then opened ones. */
export function specificationEntries(presentation: CatalogPresentation | null): PaletteEntry[] {
  if (presentation === null) {
    return [];
  }
  return [
    ...presentation.projects.flatMap((project) =>
      project.specifications.map((specification) => specificationEntry(specification, project.label)),
    ),
    ...presentation.standalone_specs.map((specification) => specificationEntry(specification, null)),
  ];
}

/** The discussion entries of the shown specification, in the order the core listed them. */
export function discussionEntries(discussions: ReadonlyArray<DiscussionSummary>): PaletteEntry[] {
  return discussions.map((discussion) => ({
    id: `discussion:${discussion.id}`,
    group: "discussions",
    label: displayTitle(discussion.title),
    ...(discussion.resolved ? { detail: "Resolved" } : {}),
    action: { kind: "discussion", discussion },
  }));
}

/** Lowercase without accents, so "resume" finds "Résumé". */
function normalised(text: string): string {
  return text.normalize("NFD").replace(/\p{M}/gu, "").toLowerCase();
}

function startsWord(text: string, index: number): boolean {
  return index === 0 || !/[\p{L}\p{N}]/u.test(text.charAt(index - 1));
}

/**
 * How well one typed word matches `text` (both normalised), or `undefined` when it does not. An
 * exact match beats a prefix, a prefix beats the start of a later word, that beats any substring,
 * and a substring beats scattered letters in order (a fuzzy match, which needs two or more
 * letters and may not spread over more than three times its length).
 */
function wordScore(word: string, text: string): number | undefined {
  if (text === word) {
    return 1000;
  }
  const at = text.indexOf(word);
  if (at === 0) {
    return 900;
  }
  if (at > 0) {
    return startsWord(text, at) ? 700 - Math.min(at, 100) : 500 - Math.min(at, 100);
  }
  if (word.length < 2) {
    return undefined;
  }
  let position = -1;
  let first = -1;
  for (const letter of word) {
    position = text.indexOf(letter, position + 1);
    if (position < 0) {
      return undefined;
    }
    if (first < 0) {
      first = position;
    }
  }
  const span = position - first + 1;
  return span <= word.length * 3 + 2 ? Math.max(20, 300 - (span - word.length) * 10) : undefined;
}

/** The weight of a match in the secondary line relative to one in the label. */
const DETAIL_WEIGHT = 0.4;

/** The typed words of `query`, normalised as {@link matchScore} compares them; none for a blank query. */
export function queryWords(query: string): string[] {
  return normalised(query)
    .split(/\s+/u)
    .filter((word) => word !== "");
}

/**
 * The score of a `label` with an optional secondary `detail` for the typed `words` (from
 * {@link queryWords}; all must match), or `undefined` when one does not. A match in the detail
 * counts less than one in the label. The document switcher ranks files by the same rule.
 */
export function matchScore(words: readonly string[], label: string, detail?: string): number | undefined {
  const normalisedLabel = normalised(label);
  const normalisedDetail = detail === undefined ? undefined : normalised(detail);
  let total = 0;
  for (const word of words) {
    const inLabel = wordScore(word, normalisedLabel);
    const inDetail = normalisedDetail === undefined ? undefined : wordScore(word, normalisedDetail);
    const best = Math.max(inLabel ?? 0, (inDetail ?? 0) * DETAIL_WEIGHT);
    if (best === 0) {
      return undefined;
    }
    total += best;
  }
  return total / words.length;
}

/**
 * The sections to show for `query`. A blank query lists the entries as given, a few per group, in
 * the fixed group order. Otherwise every typed word (separated by spaces) must match an entry's
 * label or detail; entries are ranked best first (ties: shorter label, then the given order), and
 * the group holding the best match comes first.
 */
export function rankPalette(entries: readonly PaletteEntry[], query: string): PaletteSection[] {
  const words = queryWords(query);
  const limits = words.length === 0 ? idleLimits : queryLimits;
  const ranked = entries.flatMap((entry, order) => {
    if (words.length === 0) {
      return [{ entry, order, score: 0 }];
    }
    const score = matchScore(words, entry.label, entry.detail);
    return score === undefined ? [] : [{ entry, order, score }];
  });
  const sections = groupOrder.flatMap((group) => {
    const inGroup = ranked.filter((item) => item.entry.group === group);
    if (words.length > 0) {
      inGroup.sort(
        (a, b) => b.score - a.score || a.entry.label.length - b.entry.label.length || a.order - b.order,
      );
    }
    if (inGroup.length === 0) {
      return [];
    }
    return [
      {
        section: {
          group,
          heading: groupHeadings[group],
          entries: inGroup.slice(0, limits[group]).map((item) => item.entry),
        },
        best: inGroup[0]?.score ?? 0,
      },
    ];
  });
  if (words.length > 0) {
    // Array.prototype.sort is stable, so groups with equal scores keep their fixed order.
    sections.sort((a, b) => b.best - a.best);
  }
  return sections.map((item) => item.section);
}

/** The results of `sections` in the order they are listed and navigated. */
export function flattenSections(sections: readonly PaletteSection[]): PaletteEntry[] {
  return sections.flatMap((section) => section.entries);
}
