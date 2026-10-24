import type { Ref } from "react";

import { Icon } from "./icons/Icon";

import "./SearchField.css";

/**
 * A search field: a magnifier and a native search input that filters as the person types. The
 * owner holds the query and applies it to its list.
 */
export function SearchField({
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
    <div className="ps-search-field">
      <span className="ps-search-icon" aria-hidden="true">
        <Icon name="search" size={12} />
      </span>
      <input
        ref={inputRef}
        type="search"
        className="ps-search-input"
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
