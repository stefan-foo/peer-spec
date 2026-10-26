import { type ReactElement, useCallback, useEffect, useRef, useState } from "react";

import { Icon } from "../../components";
import { useAnchoredOverlay, useDismissOnOutsidePress } from "../../components/anchoredOverlay";
import type { ModelChangesView } from "./reviewModel";

const popoverGap = 6;

/** Every changed invariant and rule under its group: "Added · Order/EntryHandler · id: sentence". */
function ModelChangesList({ view }: { view: ModelChangesView }): ReactElement {
  return (
    <div className="model-changes-list">
      {view.groups.map(({ group, entries }) => (
        <section key={group} aria-label={group}>
          <h4 className="model-changes-group">{group}</h4>
          <ul>
            {entries.map((entry) => (
              <li key={entry.key}>
                <span className="proposal-secondary">{entry.label}:</span>{" "}
                {entry.before !== null && (
                  <>
                    <span className="proposal-secondary">{entry.before}</span> →{" "}
                  </>
                )}
                {entry.text}
              </li>
            ))}
          </ul>
        </section>
      ))}
    </div>
  );
}

/**
 * The change card's one line for a suggestion that changes invariants or rules (SPEC-031 D45), a
 * small button whose native popover lists them. Escape, a press outside or the window losing focus
 * closes it. The popover enters the top layer, so it also works inside a modal dialog.
 */
export function ModelChangesButton({ view }: { view: ModelChangesView }): ReactElement {
  const [open, setOpen] = useState(false);
  const button = useRef<HTMLButtonElement>(null);
  const popover = useRef<HTMLDivElement>(null);
  const close = useCallback((): void => {
    setOpen(false);
  }, []);
  useDismissOnOutsidePress(open, popover, button, close);
  useAnchoredOverlay(open, popover, button, "start", popoverGap);
  useEffect(() => {
    if (!open) return;
    // Capture, so Escape closes the popover and not the surrounding dialog.
    const onKeyDown = (event: KeyboardEvent): void => {
      if (event.key !== "Escape") return;
      event.preventDefault();
      event.stopPropagation();
      close();
      button.current?.focus();
    };
    window.addEventListener("keydown", onKeyDown, true);
    return () => {
      window.removeEventListener("keydown", onKeyDown, true);
    };
  }, [open, close]);
  return (
    <>
      <button
        ref={button}
        type="button"
        className="model-changes-line"
        aria-haspopup="dialog"
        aria-expanded={open}
        title={view.summary}
        onClick={() => {
          setOpen((shown) => !shown);
        }}
      >
        {view.summary}
      </button>
      {open && (
        <div
          ref={popover}
          className="model-changes-popover"
          popover="manual"
          role="dialog"
          aria-label={view.summary}
        >
          <ModelChangesList view={view} />
        </div>
      )}
    </>
  );
}

/** The same line in the review dialog, a collapsed disclosure above the diff (SPEC-031 D45). */
export function ModelChangesDisclosure({ view }: { view: ModelChangesView }): ReactElement {
  return (
    <details className="model-changes-disclosure">
      <summary>
        <span className="model-changes-chevron" aria-hidden="true">
          <Icon name="disclosure" size={12} />
        </span>
        <span className="model-changes-summary">{view.summary}</span>
      </summary>
      <ModelChangesList view={view} />
    </details>
  );
}
