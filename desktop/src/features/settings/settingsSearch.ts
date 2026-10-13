import { createContext } from "react";

/** The words of a search, lower-cased and trimmed; empty when nothing is searched. */
export function normalizedQuery(text: string): string {
  return text.trim().toLowerCase();
}

/** Whether `text` contains the normalized `query`; every text matches an empty query. */
export function matchesQuery(query: string, text: string): boolean {
  return query === "" || text.toLowerCase().includes(query);
}

/** Whether a section is listed for `query`: its title or one of its setting names matches. */
export function sectionMatches(query: string, title: string, names: readonly string[]): boolean {
  return matchesQuery(query, title) || names.some((name) => matchesQuery(query, name));
}

/** What the search field asks of the settings shown in one section. */
export interface SettingsSearch {
  /** The normalized query; empty shows every row. */
  query: string;
  /** The section's own title matches, so all of its content shows whatever its terms say. */
  titleMatches: boolean;
}

/** Tells the `Searchable` rows and cards of a section how the search filters them; the default shows everything. */
export const SettingsSearchContext = createContext<SettingsSearch>({ query: "", titleMatches: true });
