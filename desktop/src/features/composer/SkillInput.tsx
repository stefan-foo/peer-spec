import {
  type ClipboardEvent,
  type KeyboardEvent,
  type ReactNode,
  useCallback,
  useEffect,
  useId,
  useLayoutEffect,
  useRef,
  useState,
} from "react";

import type { AgentSkill } from "../../generated/bindings";
import { describeFailure } from "../../ipc/host";
import {
  locateExtensionCommands,
  locatePeerTokens,
  locateReferences,
  locateSkillMentions,
} from "../../ipc/composer";
import type { TextSpan } from "./agentAddressing";
import { type CompletionItem, type LocalCompletionSource, itemPresentation } from "./completion";
import { composerHeight } from "./composerHeight";
import { ImeGuard } from "./imeGuard";
import {
  type Projection,
  editProjectionAt,
  insertionForReference,
  insertionForExtensionCommand,
  insertionForSkill,
  isChip,
  locateProjection,
  mayHoldReference,
  mayHoldExtensionCommand,
  mentionAt,
  replaceRange,
  sourceOfRange,
} from "./mentionProjection";
import { SkillPopup } from "./SkillPopup";
import { type PopupFrame, listHeight, placePopup } from "./skillPopupLayout";
import { mayHoldPeerToken } from "./peerTokens";
import { type CatalogCompletionSource, type SkillCatalogSource, useCompletion } from "./useSkillCompletion";

import "./composer.css";

/** Characters that a pasted selection carries a skill mention in (the core's marker). */
const mentionMarker = "#peer-skill=";

const noCommandWords = (): ReadonlyArray<TextSpan> => [];
const noSuggestions: ReadonlyArray<string> = [];

interface Segment {
  text: string;
  /** Where the segment starts in the displayed text. */
  start: number;
  /** `title` is the tooltip; a typed command word has none. */
  mention: { title: string | undefined; kind: "skill" | "token" | "reference" | "command" } | null;
}

/**
 * The displayed text cut into plain text, mentions and typed command words, for the highlight
 * layer. A command word is highlighted like a skill, as an extension command's mention is.
 */
function segmentsOf(projection: Projection, commands: ReadonlyArray<TextSpan>): Segment[] {
  const segments: Segment[] = [];
  let cursor = 0;
  const marked = [
    ...projection.mentions.map((mention) => ({
      start: mention.start,
      end: mention.end,
      mention: {
        title: mention.path,
        kind: mention.reference !== undefined ? ("reference" as const) : isChip(mention) ? ("token" as const) : ("skill" as const),
      },
    })),
    ...commands.map(({ start, end }) => ({ start, end, mention: { title: undefined, kind: "command" as const } })),
  ].sort((first, second) => first.start - second.start);
  for (const { start, end, mention } of marked) {
    if (start > cursor) {
      segments.push({ text: projection.text.slice(cursor, start), start: cursor, mention: null });
    }
    segments.push({ text: projection.text.slice(start, end), start, mention });
    cursor = end;
  }
  if (cursor < projection.text.length) {
    segments.push({ text: projection.text.slice(cursor), start: cursor, mention: null });
  }
  return segments;
}

/** The highlight layer's content: the text with a marker where the token starts and a mark on each mention. */
function layerParts(
  projection: Projection,
  commands: ReadonlyArray<TextSpan>,
  tokenStart: number,
  anchor: (node: HTMLSpanElement | null) => void,
): ReactNode[] {
  const parts = segmentsOf(projection, commands).flatMap((segment, index): ReactNode[] => {
    if (segment.mention !== null) {
      return [
        <mark
          key={`mention-${String(index)}`}
          className={
            segment.mention.kind === "token"
              ? "composer-token"
              : segment.mention.kind === "reference"
                ? "composer-reference"
                : undefined
          }
          title={segment.mention.title}
        >
          {segment.text}
        </mark>,
      ];
    }
    const within = tokenStart - segment.start;
    if (tokenStart >= 0 && within >= 0 && within < segment.text.length) {
      return [
        segment.text.slice(0, within),
        <span key={`anchor-${String(index)}`} ref={anchor} />,
        segment.text.slice(within),
      ];
    }
    return [segment.text];
  });
  // A token at the very end of the text has its marker after the last segment.
  if (tokenStart >= 0 && tokenStart === projection.text.length)
    parts.push(<span key="anchor-end" ref={anchor} />);
  return parts;
}

/**
 * The text an input edits: the composer's session, or a Settings draft. `getProjection` returns the
 * latest text, also within the event that just changed it.
 */
export interface ProjectionEditor {
  getProjection: () => Projection;
  /** Returns whether the text changed; an edit the editor refuses (a message being sent) returns false. */
  setProjection: (projection: Projection) => boolean;
}

/**
 * The skill-aware text input of the composers (`conversations-review.md` §6.1, §7) and of the
 * prompt refiner's instructions in Settings: a plain-text area that grows from three to fifteen lines
 * and then scrolls, `$` offers the skills of `catalog` (discovered again when `catalogKey` changes), and a selected skill is a compact name that
 * serializes to the core's canonical mention. With `submitsOnReturn`, Enter sends and Shift+Enter
 * adds a line (never while an input method is composing); without it Enter adds a line. Mentions
 * are highlighted by a layer behind the text, so the input stays one native text field (selection,
 * spelling, IME and accessibility are the browser's); copy and paste carry the canonical Markdown.
 * The suggestions open in the nearest modal dialog, so a dialog's top layer does not hide them.
 * A composer adds its own `sources` (`@`, `/`, SPEC-018 §4.2) and `catalogs` (`#` references,
 * §10) to the same list; agent and person tokens and references are not editable, so an edit that
 * touches one removes it whole. With `suggestions`, an empty field shows them as placeholder-style
 * text below its placeholder; a click, or Down then Enter, puts one in the field to finish.
 */
export function SkillInput({
  editor,
  projection,
  disabled,
  readOnly = false,
  label,
  placeholder,
  suggestedPrompt = null,
  suggestions = noSuggestions,
  catalog,
  catalogKey = "",
  focusRequest,
  submitsOnReturn = true,
  onSend,
  onSendAlternate,
  onRecall,
  onEscape,
  onFailure,
  onFiles,
  sources,
  catalogs,
  onChooseItem,
  commandWords = noCommandWords,
}: {
  editor: ProjectionEditor;
  projection: Projection;
  /** The input cannot be used (nothing loaded yet): it leaves the tab order. */
  disabled: boolean;
  /** The text cannot change right now (the message is being sent) but the input keeps focus, as the native text view does. */
  readOnly?: boolean;
  label: string;
  /** What the empty input suggests. */
  placeholder: string;
  /** Suggested reply shown only in an empty field; plain Tab copies it into the editable draft. */
  suggestedPrompt?: string | null;
  /**
   * Ready-made starts of the message, shown in the empty field in the placeholder's style, one per
   * line, each clickable. Choosing one (a click, or Down to move and Enter) puts its text and a
   * space in the field with the caret at the end; it sends nothing. Any text hides them, as it
   * hides a placeholder; a suggested reply takes their place.
   */
  suggestions?: ReadonlyArray<string> | undefined;
  /** Discovers the skills the text may mention; called when the first `$` token is typed. */
  catalog: SkillCatalogSource;
  /** Names whose skills `catalog` lists (the composer's provider); a change discards the skills discovered before. */
  catalogKey?: string;
  /** Increases to ask for the focus. */
  focusRequest: number;
  /** Whether Enter sends (the composers) or adds a line (the refiner's instructions). */
  submitsOnReturn?: boolean;
  /** Enter was pressed outside a composition and the suggestions. */
  onSend: () => void;
  /** Ctrl+Enter (Command+Return on macOS) was pressed outside a composition and the suggestions. */
  onSendAlternate?: () => void;
  /** Up was pressed in the empty input; returns whether it was used (the key then does nothing else). */
  onRecall?: () => boolean;
  /** Escape was pressed outside a composition and the suggestions; returns whether it was used. */
  onEscape?: () => boolean;
  onFailure: (message: string) => void;
  /**
   * Files were pasted (a screenshot, a copied file) instead of text; absent where the input takes no
   * files. Pasted text is never taken for files.
   */
  onFiles?: (files: File[]) => void;
  /** The composer's own suggestions beside the skills (`@`, `/`). */
  sources?: ReadonlyArray<LocalCompletionSource>;
  /** Catalogs beside skills: `#` references and `/` extension commands. */
  catalogs?: ReadonlyArray<CatalogCompletionSource>;
  /**
   * A suggestion of `sources` was chosen for the typed `start..end`; returns where the caret goes,
   * or `null` when the text did not change.
   */
  onChooseItem?: (item: CompletionItem, start: number, end: number) => number | null;
  /** The typed words of the text that act as commands, highlighted like a skill; none by default. */
  commandWords?: (projection: Projection) => ReadonlyArray<TextSpan>;
}) {
  const field = useRef<HTMLTextAreaElement>(null);
  const layer = useRef<HTMLDivElement>(null);
  const [anchor, setAnchor] = useState<HTMLSpanElement | null>(null);
  const [ime] = useState(() => new ImeGuard());
  const completion = useCompletion(catalog, sources, catalogs, catalogKey);
  const popupId = useId();
  const suggestionsId = useId();
  const suggestionsList = useRef<HTMLDivElement>(null);
  // The suggestion the arrow keys moved to; Enter chooses it. -1 is none (Enter sends).
  const [activeSuggestion, setActiveSuggestion] = useState(-1);
  const [suggestionsHeight, setSuggestionsHeight] = useState(0);
  const [frame, setFrame] = useState<PopupFrame | null>(null);
  // Where the suggestions are attached: the modal dialog around the input, if any, else the window.
  const [popupHost, setPopupHost] = useState<HTMLElement | null>(null);
  // Where the caret goes after the text was changed by something other than typing.
  const pendingCaret = useRef<number | null>(focusRequest > 0 ? projection.text.length : null);
  const open = completion.token !== null;
  const suggesting =
    suggestions.length > 0 && suggestedPrompt === null && projection.text === "" && !disabled && !readOnly;
  const activeId = suggesting && activeSuggestion >= 0 ? `${suggestionsId}-${String(activeSuggestion)}` : undefined;

  const follow = useCallback(
    (text: string) => {
      const element = field.current;
      if (element === null) return;
      const caret = element.selectionStart;
      const covered =
        element.selectionStart !== element.selectionEnd ||
        mentionAt(editor.getProjection(), caret - 1) !== undefined;
      completion.track(text, caret, ime.isComposing || covered);
    },
    [completion, ime, editor],
  );

  // Grows the field with its text; the highlight layer follows its scrolling.
  useLayoutEffect(() => {
    const element = field.current;
    if (element === null) return;
    const resize = () => {
      const style = getComputedStyle(element);
      const lineHeight = Number.parseFloat(style.lineHeight);
      const padding = Number.parseFloat(style.paddingTop) + Number.parseFloat(style.paddingBottom);
      element.style.height = "auto";
      // The suggestions are drawn over the field, so the field is as tall as they are.
      const content = Math.max(element.scrollHeight, suggestionsHeight) - padding;
      const { height, scrolls } = composerHeight(
        content,
        Number.isFinite(lineHeight) ? lineHeight : 17,
        padding,
      );
      element.style.height = `${String(height)}px`;
      element.style.overflowY = scrolls ? "auto" : "hidden";
      // The text area's scroll bar narrows its text, so the highlight layer is narrowed alike.
      element.parentElement?.style.setProperty(
        "--composer-scrollbar",
        `${String(element.offsetWidth - element.clientWidth)}px`,
      );
    };
    resize();
    const observer = new ResizeObserver(resize);
    observer.observe(element);
    return () => {
      observer.disconnect();
    };
  }, [projection.text, suggestionsHeight]);

  // The suggestions' height follows their wrapping; the one the arrows moved to is forgotten when they go.
  useLayoutEffect(() => {
    const list = suggestionsList.current;
    if (!suggesting || list === null) {
      setSuggestionsHeight(0);
      setActiveSuggestion(-1);
      return;
    }
    const measureList = () => {
      setSuggestionsHeight(list.offsetHeight);
    };
    measureList();
    const observer = new ResizeObserver(measureList);
    observer.observe(list);
    return () => {
      observer.disconnect();
    };
  }, [suggesting]);

  useLayoutEffect(() => {
    const element = field.current;
    if (element !== null && pendingCaret.current !== null) {
      element.setSelectionRange(pendingCaret.current, pendingCaret.current);
      pendingCaret.current = null;
    }
  });

  useEffect(() => {
    if (focusRequest > 0) field.current?.focus();
  }, [focusRequest]);

  // The suggestions follow the caret, the field and the window.
  const rowsShown = completion.matches.length;
  const hasDiagnostic = completion.diagnostic !== null;
  const token = completion.token;
  const measure = useCallback(() => {
    const element = field.current;
    if (element === null || token === null) {
      setFrame(null);
      return;
    }
    setPopupHost(element.closest("dialog") ?? document.body);
    const box = element.getBoundingClientRect();
    const caretX = anchor?.getBoundingClientRect().left ?? box.left;
    setFrame(
      placePopup(
        { left: box.left, top: box.top, width: box.width, height: box.height },
        caretX,
        { width: window.innerWidth, height: window.innerHeight },
        listHeight(rowsShown, hasDiagnostic),
      ),
    );
  }, [token, rowsShown, hasDiagnostic, anchor]);
  useLayoutEffect(() => {
    measure();
    if (token === null) return;
    window.addEventListener("resize", measure);
    window.addEventListener("scroll", measure, true);
    return () => {
      window.removeEventListener("resize", measure);
      window.removeEventListener("scroll", measure, true);
    };
  }, [measure, token]);

  const apply = (next: Projection, caret: number) => {
    // An edit the editor ignores (the message is being posted) must not move the caret later.
    if (editor.setProjection(next)) pendingCaret.current = caret;
  };

  const chooseSkill = (skill: AgentSkill, start: number, end: number) => {
    const insertion = insertionForSkill(skill);
    apply(replaceRange(editor.getProjection(), start, end, insertion), start + insertion.text.length);
  };

  const choose = (item: CompletionItem | undefined) => {
    if (item === undefined || completion.token === null) return;
    // A row greyed out (an agent whose owner is offline) can't be chosen; the list stays open.
    if (itemPresentation(item).unavailable !== null) return;
    const { start, end } = completion.token;
    if (item.kind === "skill") chooseSkill(item.skill, start, end);
    else if (item.kind === "reference" || item.kind === "extensionCommand") {
      const insertion =
        item.kind === "reference"
          ? insertionForReference(item.reference)
          : insertionForExtensionCommand(item.command);
      apply(replaceRange(editor.getProjection(), start, end, insertion), start + insertion.text.length);
    } else {
      const caret = onChooseItem?.(item, start, end) ?? null;
      if (caret !== null) pendingCaret.current = caret;
    }
    completion.track("", 0, true);
  };

  const chooseSuggestion = (text: string) => {
    apply({ text: `${text} `, mentions: [] }, text.length + 1);
    field.current?.focus();
  };

  const handleKeyDown = (event: KeyboardEvent<HTMLTextAreaElement>) => {
    const owned = ime.owns(event.nativeEvent);
    if (open && !owned) {
      switch (event.key) {
        case "Escape":
          event.preventDefault();
          completion.dismiss();
          return;
        case "ArrowDown":
          event.preventDefault();
          completion.move(1);
          return;
        case "ArrowUp":
          event.preventDefault();
          completion.move(-1);
          return;
        case "Enter":
        case "Tab":
          // Shift passes through. While the catalog is pending the key is still consumed, so a slow
          // discovery cannot send the draft.
          if (event.shiftKey) break;
          event.preventDefault();
          choose(completion.matches[completion.selectedIndex]);
          return;
      }
    }
    if (suggesting && !owned && !event.shiftKey && !event.altKey && !event.ctrlKey && !event.metaKey) {
      if (event.key === "ArrowDown") {
        event.preventDefault();
        setActiveSuggestion(Math.min(activeSuggestion + 1, suggestions.length - 1));
        return;
      }
      if (event.key === "ArrowUp" && activeSuggestion >= 0) {
        event.preventDefault();
        setActiveSuggestion(activeSuggestion - 1);
        return;
      }
      const chosen = suggestions[activeSuggestion];
      if (event.key === "Enter" && chosen !== undefined) {
        event.preventDefault();
        chooseSuggestion(chosen);
        return;
      }
    }
    if (
      event.key === "Tab" &&
      !owned &&
      !disabled &&
      !readOnly &&
      !event.shiftKey &&
      !event.altKey &&
      !event.ctrlKey &&
      !event.metaKey &&
      event.currentTarget.value === "" &&
      editor.getProjection().text === "" &&
      suggestedPrompt !== null
    ) {
      event.preventDefault();
      apply({ text: suggestedPrompt, mentions: [] }, suggestedPrompt.length);
      return;
    }
    if (event.key === "Escape" && owned) {
      // Cancelling a composition must not close the pane or card around the composer.
      event.preventDefault();
      return;
    }
    if (event.key === "Escape" && onEscape?.() === true) {
      // Used here (Stop), so it must not also close the pane or card around the composer.
      event.preventDefault();
      event.stopPropagation();
      return;
    }
    if (
      event.key === "ArrowUp" &&
      !owned &&
      !event.shiftKey &&
      !event.altKey &&
      !event.ctrlKey &&
      !event.metaKey &&
      event.currentTarget.value === "" &&
      onRecall?.() === true
    ) {
      event.preventDefault();
      return;
    }
    if (
      submitsOnReturn &&
      onSendAlternate !== undefined &&
      event.key === "Enter" &&
      (event.ctrlKey || event.metaKey) &&
      !event.shiftKey &&
      !event.altKey
    ) {
      event.preventDefault();
      if (!owned) onSendAlternate();
      return;
    }
    if (
      submitsOnReturn &&
      event.key === "Enter" &&
      !event.shiftKey &&
      !event.ctrlKey &&
      !event.metaKey &&
      !event.altKey
    ) {
      event.preventDefault();
      if (!owned) onSend();
    }
  };

  const handleCopy = (event: ClipboardEvent<HTMLTextAreaElement>, cut: boolean) => {
    const element = field.current;
    if (element === null || element.selectionStart === element.selectionEnd) return;
    const start = element.selectionStart;
    const end = element.selectionEnd;
    const current = editor.getProjection();
    event.preventDefault();
    event.clipboardData.setData("text/plain", sourceOfRange(current, start, end));
    if (cut && !disabled && !readOnly) {
      apply(replaceRange(current, start, end, { text: "", mentions: [] }), start);
    }
  };

  const handlePaste = (event: ClipboardEvent<HTMLTextAreaElement>) => {
    const text = event.clipboardData.getData("text/plain");
    const element = field.current;
    if (element === null || disabled || readOnly) return;
    // A paste of files without text (a screenshot, a copied file) is attachments; anything with text is text.
    if (text === "" && onFiles !== undefined && event.clipboardData.files.length > 0) {
      event.preventDefault();
      onFiles(Array.from(event.clipboardData.files));
      return;
    }
    if (
      !text.includes(mentionMarker) &&
      !mayHoldPeerToken(text) &&
      !mayHoldReference(text) &&
      !mayHoldExtensionCommand(text)
    ) {
      // Plain text pastes as the browser does; the edit is picked up by the change event.
      return;
    }
    event.preventDefault();
    const start = element.selectionStart;
    const end = element.selectionEnd;
    // The offsets belong to this text; the core answers later, and an edit meanwhile would make
    // them point somewhere else.
    const pastedInto = editor.getProjection();
    locateProjection(text, {
      skills: locateSkillMentions,
      peers: locatePeerTokens,
      references: locateReferences,
      commands: locateExtensionCommands,
    }).then(
      (insertion) => {
        const current = editor.getProjection();
        if (current !== pastedInto) {
          onFailure("The text changed while the pasted selection was being read. Paste it again.");
          return;
        }
        apply(replaceRange(current, start, end, insertion), start + insertion.text.length);
      },
      (error: unknown) => {
        onFailure(`The pasted selection could not be read: ${describeFailure(error)}`);
      },
    );
  };

  const parts = layerParts(projection, commandWords(projection), token === null ? -1 : token.start, setAnchor);

  return (
    <div className="composer-field">
      <div ref={layer} className="composer-highlight" aria-hidden="true">
        <div className="composer-highlight-text">{parts}</div>
      </div>
      <textarea
        ref={field}
        className="composer-input"
        aria-label={label}
        // With suggestions the placeholder is drawn as the first line of their text.
        placeholder={suggesting ? "" : (suggestedPrompt ?? placeholder)}
        aria-description={
          suggestedPrompt !== null && projection.text === ""
            ? "Press Tab to use this suggested reply"
            : suggesting
              ? `${placeholder} Press Down to choose a suggestion.`
              : undefined
        }
        aria-autocomplete="list"
        aria-controls={frame === null ? (suggesting ? suggestionsId : undefined) : popupId}
        aria-activedescendant={frame === null ? activeId : `${popupId}-${String(completion.selectedIndex)}`}
        spellCheck
        disabled={disabled}
        readOnly={readOnly}
        value={projection.text}
        onChange={(event) => {
          const text = event.target.value;
          const edited = editProjectionAt(editor.getProjection(), text, event.target.selectionStart);
          // A token the edit touched went whole, so the caret is placed where its remnant was.
          if (editor.setProjection(edited.projection) && edited.projection.text !== text) {
            pendingCaret.current = edited.caret;
          }
          follow(editor.getProjection().text);
        }}
        onSelect={() => {
          follow(editor.getProjection().text);
        }}
        onScroll={(event) => {
          layer.current?.style.setProperty(
            "--composer-scroll",
            `${String(-event.currentTarget.scrollTop)}px`,
          );
        }}
        onKeyDown={handleKeyDown}
        onCompositionStart={() => {
          ime.start();
        }}
        onCompositionEnd={(event) => {
          ime.end(event.timeStamp);
          follow(event.currentTarget.value);
        }}
        onCopy={(event) => {
          handleCopy(event, false);
        }}
        onCut={(event) => {
          handleCopy(event, true);
        }}
        onPaste={handlePaste}
        onBlur={() => {
          // The suggestions belong to the text with the focus; leaving closes them, as the native popup does.
          completion.track("", 0, true);
          setActiveSuggestion(-1);
        }}
      />
      {suggesting && (
        <div ref={suggestionsList} className="composer-suggestions">
          <div className="composer-suggestions-placeholder" aria-hidden="true">
            {placeholder}
          </div>
          <div id={suggestionsId} role="listbox" aria-label="Suggestions">
            {suggestions.map((text, index) => (
              <div
                key={text}
                id={`${suggestionsId}-${String(index)}`}
                role="option"
                aria-selected={index === activeSuggestion}
                className="composer-suggestion"
                // The field keeps the focus and the caret.
                onPointerDown={(event) => {
                  event.preventDefault();
                }}
                onClick={() => {
                  chooseSuggestion(text);
                }}
              >
                {text}
              </div>
            ))}
          </div>
        </div>
      )}
      {frame !== null && popupHost !== null && (
        <SkillPopup
          id={popupId}
          container={popupHost}
          frame={frame}
          trigger={token?.trigger ?? "$"}
          items={completion.matches}
          selectedIndex={completion.selectedIndex}
          loading={completion.loading}
          diagnostic={completion.diagnostic}
          onChoose={(index) => {
            choose(completion.matches[index]);
          }}
          onHover={completion.select}
        />
      )}
    </div>
  );
}
