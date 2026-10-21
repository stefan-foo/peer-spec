import { markdown } from "@codemirror/lang-markdown";
import { HighlightStyle, syntaxHighlighting } from "@codemirror/language";
import { EditorState, StateEffect, StateField } from "@codemirror/state";
import { Decoration, type DecorationSet, EditorView, lineNumbers } from "@codemirror/view";
import { tags } from "@lezer/highlight";
import { useEffect, useRef } from "react";

import type { FindResult, FindStep, FindTarget } from "./FindBar";
import { type DocumentKey, type ReadingPositions } from "./readerState";

/** Most matches counted and highlighted in one document. */
const maximumMatches = 5000;

/**
 * The look of the source view, in the interface's own tokens (colours, mono font stack), so it
 * follows light and dark with the rest of the window. The magnification scales the font size
 * through `--source-zoom`. 13 px is the native source view's size (`reader.md` §11).
 */
const sourceTheme = EditorView.theme({
  "&": {
    height: "100%",
    color: "var(--color-text)",
    backgroundColor: "var(--color-content)",
    fontSize: "calc(13px * var(--source-zoom, 1))",
  },
  "&.cm-focused": { outline: "none" },
  // The editable area is the focus target; keyboard focus draws the ring inside the view's edge,
  // where the scroller does not clip it. A pointer click does not (`:focus-visible`).
  "&:has(.cm-content:focus-visible)": {
    outline: "var(--size-focus-ring) solid var(--color-focus-ring)",
    outlineOffset: "-2px",
  },
  ".cm-scroller": { fontFamily: "var(--font-family-mono)", lineHeight: "1.55", overflow: "auto" },
  ".cm-content": { padding: "14px 0", caretColor: "var(--color-text)" },
  ".cm-line": { padding: "0 14px 0 8px" },
  ".cm-cursor": { borderLeftColor: "var(--color-text)" },
  ".cm-gutters": {
    color: "var(--color-text-tertiary)",
    backgroundColor: "var(--color-content)",
    border: "none",
    userSelect: "none",
  },
  ".cm-lineNumbers .cm-gutterElement": { minWidth: "3ch", padding: "0 6px 0 14px" },
  "&.cm-focused > .cm-scroller > .cm-selectionLayer .cm-selectionBackground, .cm-selectionBackground, .cm-content ::selection":
    { backgroundColor: "var(--color-selection-inactive)" },
  "&.cm-focused > .cm-scroller > .cm-selectionLayer .cm-selectionBackground": {
    backgroundColor: "var(--color-selection-active)",
  },
  // The colours of a find match and the selected one match the rendered view's.
  ".cm-find-match": { backgroundColor: "#ffd65a", color: "#151515", borderRadius: "2px" },
  ".cm-find-current": { backgroundColor: "#ff9632", color: "#151515", borderRadius: "2px" },
});

const markdownHighlight = HighlightStyle.define([
  { tag: tags.heading, fontWeight: "600" },
  { tag: tags.strong, fontWeight: "600" },
  { tag: tags.emphasis, fontStyle: "italic" },
  { tag: tags.strikethrough, textDecoration: "line-through" },
  { tag: [tags.link, tags.url], color: "var(--color-accent)" },
  { tag: tags.monospace, color: "var(--color-text-secondary)" },
  { tag: tags.quote, color: "var(--color-text-secondary)" },
  // The markup itself: heading marks, emphasis marks, list bullets, rules.
  {
    tag: [tags.processingInstruction, tags.contentSeparator, tags.meta],
    color: "var(--color-text-tertiary)",
  },
]);

/** One match of a find, as document offsets. */
interface FindMatch {
  from: number;
  to: number;
}

/** Replaces the highlighted matches, and which of them is the selected one (-1 for none). */
const setFindMatches = StateEffect.define<{ matches: readonly FindMatch[]; current: number }>();

const matchMark = Decoration.mark({ class: "cm-find-match" });
const currentMark = Decoration.mark({ class: "cm-find-current" });

const findHighlights = StateField.define<DecorationSet>({
  create: () => Decoration.none,
  update(highlights, transaction) {
    for (const effect of transaction.effects) {
      if (effect.is(setFindMatches)) {
        const { matches, current } = effect.value;
        return Decoration.set(
          matches.map((match, index) =>
            (index === current ? currentMark : matchMark).range(match.from, match.to),
          ),
        );
      }
    }
    return highlights.map(transaction.changes);
  },
  provide: (field) => EditorView.decorations.from(field),
});

/** Every case-insensitive occurrence of `query` in `text`, up to {@link maximumMatches}. */
function findMatches(text: string, query: string): FindMatch[] {
  const folded = text.toLowerCase();
  // A case mapping that changes the text's length would shift offsets; compare exactly then.
  const exact = folded.length !== text.length;
  const haystack = exact ? text : folded;
  const needle = exact ? query : query.toLowerCase();
  const matches: FindMatch[] = [];
  for (
    let at = haystack.indexOf(needle);
    at !== -1 && matches.length < maximumMatches;
    at = haystack.indexOf(needle, at + needle.length)
  ) {
    matches.push({ from: at, to: at + needle.length });
  }
  return matches;
}

interface SourceViewProps {
  /** The saved source text. */
  text: string;
  documentKey: DocumentKey;
  zoom: number;
  positions: ReadingPositions;
  /** Gives the find bar this view's find while the view is shown; `null` when it goes away. */
  onFindTarget: (target: FindTarget | null) => void;
  /** A cited line to bring to the top: its first UTF-8 byte in `text`; `serial` tells repeats apart. */
  reveal?: { byte: number; serial: number } | null;
  onRevealed?: (serial: number) => void;
}

/**
 * The saved source of a document, read-only (SPEC-008 T2.9): CodeMirror 6 with line numbers and
 * markdown highlighting. Text is selectable and copyable; nothing can be edited. The editor lives
 * in a shadow root because the interface's content security policy refuses the style elements
 * CodeMirror adds to a document; in a shadow root it uses constructed style sheets, which the
 * policy does not govern. The scroll position is kept in `positions` and restored when the view
 * is shown again.
 */
export function SourceView({
  text,
  documentKey,
  zoom,
  positions,
  onFindTarget,
  reveal = null,
  onRevealed,
}: SourceViewProps) {
  const hostRef = useRef<HTMLDivElement>(null);
  const viewRef = useRef<EditorView | null>(null);

  useEffect(() => {
    const host = hostRef.current;
    if (host === null) return;
    const root = host.shadowRoot ?? host.attachShadow({ mode: "open" });
    const view = new EditorView({
      parent: root,
      root,
      state: EditorState.create({
        doc: text,
        extensions: [
          EditorState.readOnly.of(true),
          lineNumbers(),
          markdown(),
          syntaxHighlighting(markdownHighlight),
          findHighlights,
          sourceTheme,
        ],
      }),
    });
    viewRef.current = view;

    const saved = positions.get(documentKey, "source");
    if (saved !== null) {
      // Measured layout is needed before the saved offset can be reached.
      view.requestMeasure({
        read: () => null,
        write: () => {
          view.scrollDOM.scrollTop = saved.y;
          view.scrollDOM.scrollLeft = saved.x;
        },
      });
    }
    const remember = () => {
      positions.set(documentKey, "source", { x: view.scrollDOM.scrollLeft, y: view.scrollDOM.scrollTop });
    };
    view.scrollDOM.addEventListener("scroll", remember, { passive: true });

    let matches: FindMatch[] = [];
    let current = -1;
    const select = (index: number): FindResult => {
      current = index;
      const match = matches[index];
      view.dispatch({
        effects: [
          setFindMatches.of({ matches, current }),
          ...(match === undefined ? [] : [EditorView.scrollIntoView(match.from, { y: "center" })]),
        ],
      });
      return { count: matches.length, current: index + 1 };
    };
    const target: FindTarget = {
      find: (query: string, step: FindStep) => {
        if (query === "") {
          target.clear();
          return Promise.resolve({ count: 0, current: 0 });
        }
        if (step === "first") {
          matches = findMatches(view.state.doc.toString(), query);
          // The first match at or below the top of the view, else the first of the document.
          const top = view.lineBlockAtHeight(view.scrollDOM.scrollTop).from;
          const first = matches.findIndex((match) => match.to > top);
          return Promise.resolve(matches.length === 0 ? select(-1) : select(Math.max(first, 0)));
        }
        if (matches.length === 0) return Promise.resolve({ count: 0, current: 0 });
        const count = matches.length;
        return Promise.resolve(select((current + (step === "next" ? 1 : count - 1)) % count));
      },
      clear: () => {
        matches = [];
        current = -1;
        view.dispatch({ effects: setFindMatches.of({ matches, current }) });
      },
    };
    onFindTarget(target);

    return () => {
      onFindTarget(null);
      view.scrollDOM.removeEventListener("scroll", remember);
      view.destroy();
      viewRef.current = null;
    };
  }, [text, documentKey, positions, onFindTarget]);

  // After the editor above exists for this text, so a request made with a new revision still lands.
  useEffect(() => {
    const view = viewRef.current;
    if (reveal === null || view === null) return;
    const bytes = new TextEncoder().encode(text);
    const position = new TextDecoder().decode(bytes.subarray(0, Math.min(reveal.byte, bytes.length))).length;
    view.dispatch({ effects: EditorView.scrollIntoView(position, { y: "start" }) });
    onRevealed?.(reveal.serial);
  }, [reveal, text, onRevealed]);

  useEffect(() => {
    hostRef.current?.style.setProperty("--source-zoom", String(zoom));
    viewRef.current?.requestMeasure();
  }, [zoom]);

  return <div ref={hostRef} className="source-view" role="region" aria-label="Source" />;
}
