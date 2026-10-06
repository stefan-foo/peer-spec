import { useEffect, useRef } from "react";
import { createPortal } from "react-dom";

import type { AgentSkill } from "../../generated/bindings";
import type { PopupFrame } from "./skillPopupLayout";

/**
 * The skill suggestions (`conversations-review.md` §7): a list in a layer over the window, so the
 * card or pane around the composer neither clips it nor moves. Two lines per skill (its name and
 * origin, then its description), the selected one tinted; a click chooses without taking focus from
 * the text. The list is a listbox the text input points to (`aria-activedescendant`).
 */
export function SkillPopup({
  id,
  container,
  frame,
  skills,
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
  skills: ReadonlyArray<AgentSkill>;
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
  }, [selectedIndex, skills]);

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
      <div ref={list} className="skill-popup-list" role="listbox" aria-label="Skills" id={id}>
        {skills.length === 0 ? (
          <p className="skill-popup-empty">{loading ? "Loading skills…" : "No matching skills"}</p>
        ) : (
          skills.map((skill, index) => (
            <div
              key={skill.path}
              id={`${id}-${String(index)}`}
              role="option"
              aria-selected={index === selectedIndex}
              className="skill-popup-row"
              title={skill.path}
              onClick={() => {
                onChoose(index);
              }}
              onMouseMove={() => {
                if (index !== selectedIndex) onHover(index);
              }}
            >
              <span className="skill-popup-heading">
                <span className="skill-popup-name">{skill.name}</span>
                <span className="skill-popup-origin">{skill.origin}</span>
              </span>
              <span className="skill-popup-description">{skill.description}</span>
            </div>
          ))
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
