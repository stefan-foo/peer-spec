# Reader

Document reading, find, external opening and the inline-discussion rail.

## Desktop reader

The Tauri reader refreshes saved documents on the core's change feed, retaining the reading
position when the same document changes. Documents and the source files of shown inline
discussions are watched independently in each window; navigation and closing release them.
The title-bar breadcrumb includes the shown document and selects its parent specification on click.

**Open in editor** opens the shown inventory document using the system's registered application.
Its adjacent menu offers **Reveal in Explorer** on Windows, **Reveal in Finder** on macOS, and
**Reveal in file manager** on Linux. The core verifies inventory membership and file identity,
refuses links and excluded files, and only reveals executable and launcher types. Text must pass
the existing bounded UTF-8 and binary checks; empty files and image documents can be opened.
Editor selection and opening at a particular line remain later work.

Mermaid diagrams follow the app's chosen appearance, including when it differs from the system;
changing appearance replaces the SVG while keeping its viewport and pan/zoom state. The dark
content frame uses `#1e1e1e` like the rest of the reader. Reading positions remain session-only.

Focused checks from `desktop/`: `npx vitest run src/app/openDocuments.test.ts
src/features/reader/DocumentReader.test.ts src/features/reader/DocumentOpenButton.test.ts
src/features/reader/sharedRenderer.test.ts src/features/reader/tauriPresentation.test.ts
src/features/reader/hostViewport.test.ts`. On screen: edit an open file externally, navigate away
and back, close a detached inline discussion window, and switch appearance with a zoomed diagram.

## Files without a preview

Files that Peer Spec cannot preview offer **Open in browser** for HTML or **Open in native app** for other formats. HTML uses your default browser; other files use their macOS application association. The Open menu lets you choose another application or reveal the file in Finder. These choices preserve your saved reader editor, and failed document previews also offer external opening. Selecting a file does not launch an application. Run `scripts/test-native-external-files.sh` for the focused navigation and destination checks.

## Open in external applications

The reader toolbar’s Open split button opens the selected file in the last chosen external application, or its macOS default initially. Its menu offers installed editors (including IntelliJ IDEA and VS Code), other registered applications, an application chooser and Finder. Selecting a destination saves it immediately across sessions without opening the file. Only the main Open button launches the selected application (or reveals the file in Finder); external launch errors remain visible.

## Find, selection scrolling and copy

Command-F follows focus: the project tree opens catalog search; the reader opens document search. Command-G and Shift-Command-G find the next and previous matches, Escape closes the find bar, and Option-Command-F always opens catalog search. Dragging a text selection near the reader's top or bottom scrolls and extends it with bounded acceleration. Inline cards and project expansion use short native transitions that respect Reduce Motion. Agent messages and discussions have Copy actions; discussion exports include the original inline passage and all posted messages as Markdown.

## Scroll overview and inline-discussion rail

A narrow overview unifies the reader's vertical scrollbar and inline chats. Its native thumb shows the visible document range and supports dragging and page clicks; equal-width marks beside it show the proportional extent of verified, unresolved passages in the displayed layout. The list's compact header filter offers All, Unresolved and Resolved, defaulting to All and remembering the choice within the window. Its count follows the filtered rows; changing the filter retains an open chat and draft. Resolving or reopening updates the overview without moving the document. Click a tick or the chat button to expand the current document's thread list. Single-clicking a mark or thread opens the floating conversation without moving the document; double-click or Shift-click also reveals its passage. Clicking the open conversation again closes it while preserving its draft. The conversation slides out with the existing composer and live agent progress. Floating lists and conversations keep the document width and text wrapping. Use the pin in the list header to dock it into a separate column beside the document; the filled pin floats it again. Docking uses a short transition, preserves the mounted reader and draft, and is remembered across list collapse and document navigation in the current window. Escape/Close dismisses the conversation, retaining its shared draft; compact windows temporarily hide the floating list while a conversation is open, while docked lists keep their column. Stale or unattached discussions remain available in the discussion browser. Run `scripts/test-native-reader-rail.sh` for the focused mounted regression checks. Use `--status-filter-only` for status filtering, repeated-click dismissal and retained draft/reading-position checks.

## Resize the floating discussion

The floating discussion opened from the inline-chat sidebar can be resized using its left edge, bottom edge or bottom-left corner. Arrow keys work when a grip has focus. The chosen size stays available while switching discussions and documents in that window and fits within the current reader space. Run `scripts/test-native-reader-rail.sh --resize-only` for the focused mounted resize checks.

## Suggestions in an out-of-date document

The reader places an outstanding suggestion's changed passages over the document revision it displays. If the document changed after the suggestion was placed, the reader shows "The displayed document is out of date. Reload it to place this suggestion inline." instead of marking passages, and reloading places it again. A suggestion that cannot be placed for another reason names that reason beside a **Full review** button. Run `./scripts/test-core.sh -p peer-spec-core presentation` for the placement rules.

## Images and changed files

Images in a rendered document load from the saved file on disk, each bound to the revision the document was rendered against. If an image changed on disk after rendering, it shows as unavailable instead of silently differing from the text, and the reader offers the usual reload of the changed document. Checking whether the open document changed on disk compares only the saved file's revision; it does not render the document again. Run `scripts/test-native-reader.sh` for the image URL parsing checks.

## Online-only files

On Windows, a file that OneDrive (or another sync service using Windows cloud files) keeps online only is never read by Peer Spec, so opening a specification downloads nothing. The file list shows a note for it: "The file is online only, so Peer Spec did not read or download it. Make it available on this device (in OneDrive: Always keep on this device) to read it." Opening such a document shows the same message, and an online-only image in a document appears as "Image unavailable" with that note below the document. The check uses the file's attributes before any data is read and repeats it on the handle that reads, so a file freed up after the list was loaded is refused too; a file freed up during the read itself can still be downloaded (accepted, D26). Make the file available on the device and refresh. Git and agent commands are not covered by this; see the cloud-folder warning in [Projects and catalog](projects-and-catalog.md). macOS does not detect dataless files yet. Focused checks: `pwsh scripts/test-core.ps1 -p peer-spec-core --lib -- placeholders online_only`; the OneDrive proof is `python scripts/proof.py p6`, which creates, frees up and deletes a disposable folder in your OneDrive.

## Mermaid diagrams

Mermaid diagrams render in the document. A diagram that carries its own Mermaid configuration (an `%%{init}%%`, `%%{initialize}%%` or `%%{config}%%` directive, or front matter with anything but a one-line `title` or `displayMode`) is not rendered; it shows as unavailable with its source, so a document cannot change the renderer's security settings or restyle the page. Run `npm test` in `desktop/` (`sharedRenderer.test.ts`) for the configuration and loading checks, and `scripts/test-native-reader.sh` and `scripts/test-diagram-zoom.sh` for the native app.

## Large documents

Long specifications (up to the 2 MB text limit, with many tables, code blocks and diagrams) open, refresh and resize without stalling: the reader positions its discussion markers and block controls in a few passes, sizes all diagrams together, and copies diagrams it rendered before when a document is refreshed or opened again instead of drawing them anew. Every block stays in the page, so find, selection, heading links and reading positions work as in a short document. A document still waits for its diagrams to finish before it replaces the one shown (about 0.1 s a diagram, at most 20). Run `npx vitest run src/features/reader/sharedRenderer.test.ts` in `desktop/` for the focused checks, and `node .specs/SPEC-008-tauri-desktop/evidence/reader-performance/drive.mjs renderer vendor/renderer/vendor large 3` (an installed Chrome, Windows path by default, `CHROME` to override) for the timings.
