import { Button } from "../../components";
import { type SelectionKind, starters } from "./designSelection";

/**
 * Three starters under the selection dialog's empty field (SPEC-024 REQ-179.7): a fixed set for the
 * kind of element selected. Choosing one puts its text in the field to finish; it sends nothing,
 * and the request carries the words, not the starter.
 */
export function Starters({ kind, onChoose }: { kind: SelectionKind; onChoose: (text: string) => void }) {
  return (
    <div className="design-starters" role="group" aria-label="Start with">
      {starters[kind].map((text) => (
        <Button
          key={text}
          size="small"
          onClick={() => {
            onChoose(text);
          }}
          // The field keeps the focus and the caret.
          onPointerDown={(event) => {
            event.preventDefault();
          }}
        >
          {text}
        </Button>
      ))}
    </div>
  );
}
