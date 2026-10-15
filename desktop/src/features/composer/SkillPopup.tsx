import { useEffect, useRef } from "react";
import { createPortal } from "react-dom";

import { type CompletionItem, emptyListText, itemKey, itemPresentation } from "./completion";
import type { PopupFrame } from "./skillPopupLayout";
import type { CompletionTrigger } from "./skillToken";

const listLabels: Readonly<Record<CompletionTrigger, string>> = {
  $: "Skills",
  "@": "People and agents",
  "/": "Commands",
  "#": "References",
};

/**
 * The message box's completion list (`conversations-review.md` §7; SPEC-018 design §4.2), for
 * skills (`$`), who to address (`@`), commands (`/`) and references (`#`): a list in a layer over the window, so the
 * card or pane around the composer neither clips it nor moves. Two lines per row (its name and a
 * note, then its description), the selected one tinted; a click chooses without taking focus from
 * the text. The list is a listbox the text input points to (`aria-activedescendant`).
 */
export function SkillPopup({
  id,
  container,
  frame,
  trigger,
  items,
  selectedIndex,
  loading,
  diagnostic,
  onChoose,
  onHover,
}: {
  id: string;
  /** Where the layer is attached: the window, or the modal dialog the input is in (its top layer hides the window's). */
  container: HTMLElement;
  frame: PopupFrame;
  /** The character that opened the list. */
  trigger: CompletionTrigger;
  items: ReadonlyArray<CompletionItem>;
  selectedIndex: number;
  loading: boolean;
  diagnostic: string | null;
  onChoose: (index: number) => void;
  onHover: (index: number) => void;
}) {
  const list = useRef<HTMLDivElement>(null);

  // The selected row stays in view while the arrow keys move through a long list.
  useEffect(() => {
    list.current?.querySelector('[aria-selected="true"]')?.scrollIntoView({ block: "nearest" });
  }, [selectedIndex, items]);

  return createPortal(
    <div
      className="skill-popup"
      data-placement={frame.placement}
      style={{ left: frame.left, top: frame.top, width: frame.width, height: frame.height }}
      // A press anywhere in the popup leaves the focus in the text.
      onMouseDown={(event) => {
        event.preventDefault();
      }}
    >
      <div ref={list} className="skill-popup-list" role="listbox" aria-label={listLabels[trigger]} id={id}>
        {items.length === 0 ? (
          <p className="skill-popup-empty">{emptyListText(trigger, loading)}</p>
        ) : (
          items.map((item, index) => {
            const shown = itemPresentation(item);
            return (
              <div
                key={itemKey(item)}
                id={`${id}-${String(index)}`}
                role="option"
                aria-selected={index === selectedIndex}
                aria-disabled={shown.unavailable === null ? undefined : true}
                className="skill-popup-row"
                title={shown.title}
                onClick={() => {
                  onChoose(index);
                }}
                onMouseMove={() => {
                  if (index !== selectedIndex) onHover(index);
                }}
              >
                <span className="skill-popup-heading">
                  <span className="skill-popup-name">{shown.name}</span>
                  {shown.note !== "" && <span className="skill-popup-origin">{shown.note}</span>}
                </span>
                <span className="skill-popup-description">{shown.description}</span>
              </div>
            );
          })
        )}
      </div>
      {diagnostic !== null && (
        <p className="skill-popup-diagnostic" title={diagnostic}>
          {diagnostic}
        </p>
      )}
    </div>,
    container,
  );
}
