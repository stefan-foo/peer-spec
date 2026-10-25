import { type KeyboardEvent, useRef } from "react";

import { Button, Icon, nextIndexForKey } from "../../components";

/** One action of the strip: what it is called, whether it can act now and, if not, why. */
interface StripAction {
  disabled: boolean;
  /** Why the action is unavailable, shown as its tooltip while it is disabled. */
  unavailable: string | null;
  onClick: () => void;
}

/**
 * The tool strip at the side of the selection dialog (SPEC-024 REQ-179.8): a vertical toolbar of
 * the actions the selection has. Today those are the request itself, which is Polish while the
 * field is empty and Describe once it holds words, and Another place; the other actions appear
 * with their increments. Arrow keys move between the actions.
 */
export function ToolStrip({
  request,
  anotherPlace,
}: {
  /** Sends the request as Polish (empty field) or Describe (words). */
  request: StripAction & { action: "Polish" | "Describe" };
  anotherPlace: StripAction;
}) {
  const strip = useRef<HTMLDivElement>(null);
  const onKeyDown = (event: KeyboardEvent<HTMLDivElement>) => {
    const buttons = [...(strip.current?.querySelectorAll<HTMLButtonElement>("button:not(:disabled)") ?? [])];
    const next = nextIndexForKey(event.key, buttons.indexOf(event.target as HTMLButtonElement), buttons.length, {
      axes: "vertical",
      wrap: true,
    });
    if (next === undefined) return;
    event.preventDefault();
    buttons[next]?.focus();
  };
  return (
    <div
      ref={strip}
      className="design-tool-strip"
      role="toolbar"
      aria-orientation="vertical"
      aria-label="Design tools"
      onKeyDown={onKeyDown}
    >
      <Button
        variant="borderless"
        size="small"
        disabled={request.disabled}
        title={request.unavailable ?? undefined}
        onClick={request.onClick}
      >
        <Icon name="agent" size={14} />
        {request.action}
      </Button>
      <Button
        variant="borderless"
        size="small"
        disabled={anotherPlace.disabled}
        title={anotherPlace.unavailable ?? undefined}
        onClick={anotherPlace.onClick}
      >
        <Icon name="add" size={14} />
        Another place
      </Button>
    </div>
  );
}
