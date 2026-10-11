import { createContext, useContext } from "react";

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
  /** The section's own title matches, so all of its rows show whatever their labels say. */
  titleMatches: boolean;
}

/** Tells the rows of a section how the search filters them; the default shows everything. */
export const SettingsSearchContext = createContext<SettingsSearch>({ query: "", titleMatches: true });

/** Whether a row labelled `label` shows under the current search. */
export function useRowShown(label: string): boolean {
  const { query, titleMatches } = useContext(SettingsSearchContext);
  return titleMatches || matchesQuery(query, label);
}
