import { useState } from "react";

import { commandShortcutLabel } from "../../app/appCommands";
import { Button, Icon, MenuButton } from "../../components";
import { useDiscussionScope } from "../discussions/DiscussionsContext";
import { useDesignMode } from "./DesignMode";

import "./design.css";

/**
 * The split button in the pointer control's slot of the document bar while a design is open
 * (SPEC-024 REQ-174.1, D64): its main action is Design, which enters it, and Done while in it,
 * which leaves it. Its menu lists only what the document "…" menu and the Read | Source control do not:
 * Open in browser and Version history… (not for a guest, D60). It shows for designs only (D67).
 */
export function DesignButton() {
  const { designMode, enter, done, openInBrowser, historyAvailable, toggleHistory } = useDesignMode();
  const [menuOpen, setMenuOpen] = useState(false);
  // Design mode is for who may start discussions on the specification (REQ-178.5); a Viewer
  // sees it disabled with the reason (SCN-580).
  const { canComment } = useDiscussionScope();
  const variant = designMode ? "prominent" : "borderless";
  const unavailable = !canComment && !designMode;
  return (
    <span className="design-button" data-active={designMode || undefined}>
      <Button
        size="small"
        variant={variant}
        disabled={unavailable}
        title={unavailable ? "Viewers read discussions" : undefined}
        onClick={designMode ? done : enter}
      >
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
          { label: "Open in browser", onSelect: openInBrowser },
          ...(historyAvailable
            ? [
                {
                  label: "Version history…",
                  shortcut: commandShortcutLabel("version_history"),
                  onSelect: toggleHistory,
                },
              ]
            : []),
        ]}
      />
    </span>
  );
}
