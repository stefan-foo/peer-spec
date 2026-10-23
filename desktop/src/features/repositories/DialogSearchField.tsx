import type { Ref } from "react";

import { Icon } from "../../components";

import "./repositories.css";

/**
 * The search field of the Git and specification-selection sheets: a magnifier and a native search
 * input that filters as the person types. The owner holds the query and applies it to its list.
 */
export function DialogSearchField({
  label,
  query,
  onQueryChange,
  inputRef,
}: {
  /** The field's placeholder and accessible name, for example "Find branch". */
  label: string;
  query: string;
  onQueryChange: (query: string) => void;
  /** Lets the owner focus the field once its sheet is open (the sheet's own focus step comes after the first render). */
  inputRef?: Ref<HTMLInputElement>;
}) {
  return (
    <div className="repository-search-field">
      <span className="repository-search-icon" aria-hidden="true">
        <Icon name="search" size={12} />
      </span>
      <input
        ref={inputRef}
        type="search"
        className="repository-search"
        placeholder={label}
        aria-label={label}
        autoComplete="off"
        spellCheck={false}
        value={query}
        onChange={(event) => {
          onQueryChange(event.target.value);
        }}
      />
    </div>
  );
}
