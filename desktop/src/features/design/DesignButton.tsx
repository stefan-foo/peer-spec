import { useState } from "react";

import { commandShortcutLabel } from "../../app/appCommands";
import { Button, Icon, MenuButton } from "../../components";
import { useReaderControls } from "../reader/ReaderControls";
import { useDesignMode } from "./DesignMode";

import "./design.css";

/**
 * The split button in the pointer control's slot of the document bar while a design is open
 * (SPEC-024 REQ-174.1): its main action is Design, which enters design mode, and Done while in it,
 * which leaves it. Its menu holds Open in browser and Save as standalone HTML…, both disabled until
 * their features exist, and Show source, which switches to the source view.
 */
export function DesignButton() {
  const { designMode, enter, done } = useDesignMode();
  const { setMode } = useReaderControls();
  const [menuOpen, setMenuOpen] = useState(false);
  const variant = designMode ? "prominent" : "borderless";
  return (
    <span className="design-button" data-active={designMode || undefined}>
      <Button size="small" variant={variant} onClick={designMode ? done : enter}>
        {designMode ? "Done" : "Design"}
      </Button>
      <MenuButton
        label="More design actions"
        icon={<Icon name="menu" size={12} />}
        variant={designMode ? "prominent" : "borderless"}
        size="small"
        open={menuOpen}
        onOpenChange={setMenuOpen}
        actions={[
          {
            label: "Open in browser",
            disabled: true,
            title: "Opening a design in the browser isn’t available yet",
            onSelect: () => undefined,
          },
          {
            label: "Save as standalone HTML…",
            disabled: true,
            title: "Saving a design as one file isn’t available yet",
            onSelect: () => undefined,
          },
          {
            label: "Show source",
            separated: true,
            shortcut: commandShortcutLabel("source_mode"),
            onSelect: () => {
              setMode("source");
            },
          },
        ]}
      />
    </span>
  );
}
