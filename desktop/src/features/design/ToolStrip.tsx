import { type KeyboardEvent, type ReactNode, useRef } from "react";

import { Button, Icon, nextIndexForKey } from "../../components";

/** One action of the strip: whether it can act now and, if not, why. */
export interface StripAction {
  disabled: boolean;
  /** Why the action is unavailable, shown as its tooltip while it is disabled. */
  unavailable: string | null;
  onClick: () => void;
}

/** The actions of the strip. */
export interface ToolStripActions {
  /** Sends the request. */
  request: StripAction;
  anotherPlace: StripAction;
  /** Opens the properties panel (REQ-180.2); an element's action, absent for an area. */
  style?: StripAction;
  /** Edits the element's text in place (REQ-180.1); an element's action, absent for an area. */
  text?: StripAction;
}

/**
 * The tool strip at the side of the selection dialog (SPEC-024 REQ-179.8, design §24): a vertical
 * toolbar of the actions the selection has. Today those are the request itself (Describe; the core
 * sends an empty request as Polish, D32), Another place and, for an element, Style and Text; the
 * other actions appear with their increments. Arrow keys move between the actions.
 */
export function ToolStrip({ request, anotherPlace, style, text }: ToolStripActions) {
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
  const action = (item: StripAction, icon: ReactNode, label: string) => (
    <Button
      variant="borderless"
      size="small"
      disabled={item.disabled}
      title={item.disabled ? (item.unavailable ?? undefined) : undefined}
      onClick={item.onClick}
    >
      {icon}
      {label}
    </Button>
  );
  return (
    <div
      ref={strip}
      className="design-tool-strip"
      role="toolbar"
      aria-orientation="vertical"
      aria-label="Design tools"
      onKeyDown={onKeyDown}
    >
      {action(request, <Icon name="agent" size={14} />, "Describe")}
      {action(anotherPlace, <Icon name="add" size={14} />, "Another place")}
      {style !== undefined && action(style, <Icon name="tweaks" size={14} />, "Style")}
      {text !== undefined && action(text, <Icon name="rename" size={14} />, "Text")}
    </div>
  );
}
