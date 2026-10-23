import { useCallback, useEffect, useRef, useState } from "react";

import { Icon, IconButton, useReturnFocusOnClose } from "../../components";
import type { FindStepRequest } from "./ReaderControls";

/** Which match a find selects. */
export type FindStep = "first" | "next" | "previous";

/** How many matches a query has and which one is selected (counted from 1; 0 when none). */
export interface FindResult {
  count: number;
  current: number;
}

/**
 * The view find acts on: the rendered document or the source view. It highlights every match,
 * selects one and reports the count.
 */
export interface FindTarget {
  find: (query: string, step: FindStep) => Promise<FindResult>;
  clear: () => void;
}

/** Waits this long after typing before searching, as the native find bar does. */
const typingDelayMilliseconds = 100;

/** The longest query: the protocol bounds a query at 1,024 bytes, at most 4 per character. */
const maximumQueryCharacters = 256;

function statusText(query: string, result: FindResult | null): string {
  if (query === "" || result === null) return "";
  return result.count === 0 ? "No matches" : `${String(result.current)} of ${String(result.count)}`;
}

/**
 * The find bar of the reader (`reader.md` §4): a strip at the top of the reader that pushes the
 * document down, with the search field, the match status and the previous, next and close
 * buttons. Return selects the next match, Shift+Return the previous one, Escape closes it. It
 * searches `target`, which changes with the presentation; `focusRequest` focuses the field again
 * when find is requested while the bar is open, and `stepRequest` selects the next or previous
 * match (Find next and Find previous).
 */
export function FindBar({
  target,
  focusRequest,
  stepRequest,
  onClose,
  label = "Find in document",
}: {
  target: FindTarget | null;
  focusRequest: number;
  stepRequest: FindStepRequest | null;
  onClose: () => void;
  /** The field's name and placeholder: "Find in document", or "Find in discussion". */
  label?: string;
}) {
  const inputRef = useRef<HTMLInputElement>(null);
  const [query, setQuery] = useState("");
  const [result, setResult] = useState<{ query: string; result: FindResult } | null>(null);
  const returnFocus = useReturnFocusOnClose();

  useEffect(() => {
    inputRef.current?.focus();
    inputRef.current?.select();
  }, [focusRequest]);

  // Search again, from the first match, when the query or the searched view changes.
  useEffect(() => {
    if (target === null) return;
    target.clear();
    if (query === "") return;
    let current = true;
    const timer = window.setTimeout(() => {
      target.find(query, "first").then(
        (found) => {
          if (current) setResult({ query, result: found });
        },
        () => {
          if (current) setResult({ query, result: { count: 0, current: 0 } });
        },
      );
    }, typingDelayMilliseconds);
    return () => {
      current = false;
      window.clearTimeout(timer);
      target.clear();
    };
  }, [target, query]);

  const step = useCallback(
    (direction: "next" | "previous") => {
      if (target === null || query === "") return;
      target.find(query, direction).then(
        (found) => {
          setResult({ query, result: found });
        },
        () => undefined,
      );
    },
    [target, query],
  );

  // A request made before the bar opened is not replayed.
  const handledStep = useRef(stepRequest?.serial ?? 0);
  useEffect(() => {
    if (stepRequest !== null && stepRequest.serial !== handledStep.current) {
      handledStep.current = stepRequest.serial;
      step(stepRequest.direction);
    }
  }, [stepRequest, step]);

  const close = () => {
    returnFocus();
    target?.clear();
    onClose();
  };

  const shown = result?.query === query ? result.result : null;
  return (
    <div
      className="find-bar"
      role="search"
      aria-label={label}
      onKeyDown={(event) => {
        // Escape closes the bar from the field and from its buttons alike.
        if (event.key === "Escape" && !event.defaultPrevented) {
          event.preventDefault();
          close();
        }
      }}
    >
      <input
        ref={inputRef}
        type="text"
        className="find-bar-input"
        placeholder={label}
        aria-label={label}
        maxLength={maximumQueryCharacters}
        autoComplete="off"
        spellCheck={false}
        value={query}
        onChange={(event) => {
          setQuery(event.target.value);
        }}
        onKeyDown={(event) => {
          if (event.key === "Enter") {
            event.preventDefault();
            step(event.shiftKey ? "previous" : "next");
          }
        }}
      />
      <span className="find-bar-status" role="status">
        {statusText(query, shown)}
      </span>
      <IconButton
        variant="borderless"
        size="small"
        label="Previous match"
        icon={
          <span className="find-bar-flipped">
            <Icon name="disclosureExpanded" size={12} />
          </span>
        }
        disabled={shown === null || shown.count === 0}
        onClick={() => {
          step("previous");
        }}
      />
      <IconButton
        variant="borderless"
        size="small"
        label="Next match"
        icon={<Icon name="disclosureExpanded" size={12} />}
        disabled={shown === null || shown.count === 0}
        onClick={() => {
          step("next");
        }}
      />
      <IconButton
        variant="borderless"
        size="small"
        label="Close find"
        icon={<Icon name="close" size={12} />}
        onClick={close}
      />
    </div>
  );
}
