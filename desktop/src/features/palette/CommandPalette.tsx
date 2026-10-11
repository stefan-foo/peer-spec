import { type KeyboardEvent, useCallback, useEffect, useId, useMemo, useRef, useState } from "react";

import {
  appCommandLabels,
  commandShortcutLabel,
  isAppCommandAvailable,
  runAppCommand,
  useAppCommand,
} from "../../app/appCommands";
import {
  Icon,
  type IconName,
  nextIndexForKey,
  useModalDialog,
  useReturnFocusOnClose,
} from "../../components";
import { attachmentOf } from "../discussions/discussionModel";
import {
  useDiscussionActions,
  useDiscussionAnchors,
  useDiscussionScope,
} from "../discussions/DiscussionsContext";
import { useDiscussionList } from "../discussions/useDiscussionList";
import { useCatalog } from "../projects/useCatalog";
import {
  type PaletteEntry,
  type PaletteGroup,
  commandEntries,
  discussionEntries,
  flattenSections,
  rankPalette,
  specificationEntries,
} from "./paletteModel";

import "./palette.css";

const groupIcons: Readonly<Record<PaletteGroup, IconName>> = {
  // A prompt-like chevron, as command palettes draw commands.
  commands: "disclosure",
  specifications: "specification",
  discussions: "discussion",
};

/**
 * The command palette (Ctrl+K, Cmd+K on macOS): one field that finds a command, a specification or a
 * discussion of the shown specification and runs or opens it. It registers `open_palette` in the
 * keymap, so the keyboard (and a host menu entry, once one exists) open it. Nothing runs until
 * it is open; the palette then reads the catalog and the discussion list the interface already
 * keeps and never scans or starts an agent.
 */
export function CommandPalette({
  onOpenSpecification,
}: {
  /** Shows a specification, as a click on its sidebar row does. */
  onOpenSpecification: (specificationId: string) => void;
}) {
  const [open, setOpen] = useState(false);
  const show = useCallback(() => {
    setOpen(true);
  }, []);
  useAppCommand("open_palette", show);
  if (!open) {
    return null;
  }
  return (
    <PaletteDialog
      onOpenSpecification={onOpenSpecification}
      onClose={() => {
        setOpen(false);
      }}
    />
  );
}

/** The open palette. Mounted only while open, so its hooks read nothing otherwise. */
function PaletteDialog({
  onOpenSpecification,
  onClose,
}: {
  onOpenSpecification: (specificationId: string) => void;
  onClose: () => void;
}) {
  const { specificationId } = useDiscussionScope();
  const anchors = useDiscussionAnchors();
  const discussions = useDiscussionActions();
  const { presentation } = useCatalog("");
  const discussionList = useDiscussionList(specificationId, "All");
  const returnFocus = useReturnFocusOnClose();

  const dialogRef = useRef<HTMLDialogElement>(null);
  const [query, setQuery] = useState("");
  const [activeId, setActiveId] = useState<string | null>(null);
  const baseId = useId();

  const close = useCallback(() => {
    returnFocus();
    onClose();
  }, [returnFocus, onClose]);
  const handlers = useModalDialog(dialogRef, { onCancel: close });

  const entries = useMemo(
    () => [
      ...commandEntries(isAppCommandAvailable, (command) => appCommandLabels[command], commandShortcutLabel),
      ...specificationEntries(presentation),
      ...(specificationId === null ? [] : discussionEntries(discussionList.items)),
    ],
    [presentation, discussionList.items, specificationId],
  );
  const sections = useMemo(() => rankPalette(entries, query), [entries, query]);
  const results = useMemo(() => flattenSections(sections), [sections]);
  const active = results.find((entry) => entry.id === activeId) ?? results[0];
  const optionId = (entry: PaletteEntry): string => `${baseId}-${entry.id}`;
  const activeOptionId = active === undefined ? undefined : optionId(active);

  useEffect(() => {
    if (activeOptionId !== undefined) {
      document.getElementById(activeOptionId)?.scrollIntoView({ block: "nearest" });
    }
  }, [activeOptionId]);

  const choose = (entry: PaletteEntry) => {
    close();
    const { action } = entry;
    switch (action.kind) {
      case "command":
        // After the palette has closed and given focus back, so the command acts on that focus.
        window.setTimeout(() => {
          runAppCommand(action.command);
        }, 0);
        break;
      case "specification":
        onOpenSpecification(action.specificationId);
        break;
      case "discussion": {
        const anchor = anchors.anchors.get(action.discussion.id);
        if (anchor !== undefined && attachmentOf(anchor).kind === "attached") {
          discussions.selectAtPassage(action.discussion.id);
        } else {
          discussions.openDiscussion(action.discussion.id);
        }
        break;
      }
    }
  };

  const onKeyDown = (event: KeyboardEvent<HTMLInputElement>) => {
    if (event.nativeEvent.isComposing) {
      return;
    }
    if (event.key === "Enter" && active !== undefined) {
      event.preventDefault();
      choose(active);
      return;
    }
    // Home and End keep moving the caret in the field.
    if (event.key === "ArrowDown" || event.key === "ArrowUp") {
      const index = active === undefined ? -1 : results.indexOf(active);
      const next = nextIndexForKey(event.key, index, results.length, { axes: "vertical", wrap: true });
      const target = next === undefined ? undefined : results[next];
      if (target !== undefined) {
        event.preventDefault();
        setActiveId(target.id);
      }
    }
  };

  const listId = `${baseId}-results`;
  return (
    <dialog
      ref={dialogRef}
      className="modal-sheet command-palette"
      aria-label="Command palette"
      {...handlers}
      onClick={(event) => {
        // A click on the backdrop is addressed to the dialog itself.
        if (event.target === event.currentTarget) {
          close();
        }
      }}
    >
      <div className="command-palette-field">
        <span className="command-palette-field-icon" aria-hidden="true">
          <Icon name="search" size={14} />
        </span>
        <input
          type="text"
          className="command-palette-input"
          role="combobox"
          aria-label="Search commands and specifications"
          aria-expanded="true"
          aria-controls={listId}
          aria-autocomplete="list"
          aria-activedescendant={activeOptionId}
          placeholder="Search commands and specifications"
          autoComplete="off"
          autoCorrect="off"
          spellCheck={false}
          autoFocus
          value={query}
          onChange={(event) => {
            setQuery(event.target.value);
            setActiveId(null);
          }}
          onKeyDown={onKeyDown}
        />
      </div>
      <div id={listId} className="command-palette-results" role="listbox" aria-label="Results">
        {sections.map((section) => (
          <div
            key={section.group}
            role="group"
            aria-labelledby={`${baseId}-heading-${section.group}`}
            className="command-palette-group"
          >
            <div
              id={`${baseId}-heading-${section.group}`}
              role="presentation"
              className="command-palette-heading"
            >
              {section.heading}
            </div>
            {section.entries.map((entry) => (
              <div
                key={entry.id}
                id={optionId(entry)}
                role="option"
                aria-selected={entry.id === active?.id}
                className="command-palette-row"
                data-selected={entry.id === active?.id}
                onMouseMove={() => {
                  if (entry.id !== active?.id) {
                    setActiveId(entry.id);
                  }
                }}
                onMouseDown={(event) => {
                  // Keep focus in the field while choosing.
                  event.preventDefault();
                }}
                onClick={() => {
                  choose(entry);
                }}
              >
                <span className="command-palette-row-icon" aria-hidden="true">
                  <Icon name={groupIcons[entry.group]} size={entry.group === "commands" ? 12 : 14} />
                </span>
                <span className="command-palette-row-label">{entry.label}</span>
                {entry.detail !== undefined && (
                  <span className="command-palette-row-detail">{entry.detail}</span>
                )}
                {entry.shortcut !== undefined && (
                  <span className="command-palette-row-shortcut">{entry.shortcut}</span>
                )}
              </div>
            ))}
          </div>
        ))}
        {results.length === 0 && <div className="command-palette-empty">No results</div>}
      </div>
      <span className="ps-visually-hidden" role="status">
        {results.length === 0
          ? "No results"
          : `${String(results.length)} ${results.length === 1 ? "result" : "results"}`}
      </span>
    </dialog>
  );
}
