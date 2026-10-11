import { type ReactElement, type ReactNode, useContext } from "react";

import { SettingsSearchContext, matchesQuery } from "./settingsSearch";

/** Props of {@link Searchable}. */
export interface SearchableProps {
  /** The words the Settings search matches this content by: its label and any other names it answers to. */
  terms: readonly string[];
  children: ReactNode;
}

/**
 * Content the Settings search can hide: a row or a card. It shows while no query is entered, while
 * the section's title matches, or while one of its `terms` matches; otherwise it renders nothing,
 * though its owner stays mounted and keeps its state.
 */
export function Searchable({ terms, children }: SearchableProps): ReactElement | null {
  const { query, titleMatches } = useContext(SettingsSearchContext);
  return titleMatches || terms.some((term) => matchesQuery(query, term)) ? <>{children}</> : null;
}
