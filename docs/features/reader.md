# Reader

Document reading, find, external opening and the inline-discussion rail.

## Desktop reader

The Tauri reader refreshes saved documents on the core's change feed, retaining the reading
position when the same document changes. Documents and the source files of shown inline
discussions are watched independently in each window; navigation and closing release them.
The title bar names the selected specification once, as a plain label, and navigates its documents
without assuming which files it has. Beside the title, tabs for the conventional `requirements.md`,
`design.md` and `tasks.md` appear first, in that order, only for the ones the specification has;
then one **Documents** pop-up lists every document the core's inventory returns: the top-level
Markdown files (the conventional ones leading), each folder as a labelled section, and the files that
are not Markdown under **Other files**, all by real file name, with the shown one checked. A shown
file that has no quick tab is named on the pop-up (its relative path inside a folder), with the full
path as the tooltip. With more than eight documents the menu has a filter field: type anywhere in
the menu, Return chooses the first match. Specifications of other formats show only the pop-up. Left
and Right arrow, Home and End move between tabs, Enter or Space opens one, and **Ctrl+Tab** and
**Ctrl+Shift+Tab** (the Control key on macOS too; View menu, Next file and Previous file) move to the
next and previous document in the pop-up's order. The shown tab has an accent underline on the bar's
lower edge; hairlines set the title off from the app name and from the tabs. In a narrower window
the parts leave in a fixed order: the app name below 860 px of content, the title below 780 and
Read | Source below 660 (Read and Source stay in the View menu); the tabs, the View menu and the
agent status stay. On Home, with no
specification, the title bar has no document tools. The sidebar still lists the files too.

The **View** button (`…`, shown with Read | Source while a document is open) holds **Read** and
**Source** (the shown mode checked, with Ctrl+1 and Ctrl+2; the menu is where they are reached once
the window is too narrow for the Read | Source control), **Zoom out**,
**Zoom in**, **Actual size** (with the current value and the shortcuts; the menu stays open so a
step can be repeated), **Open in editor** and the reveal action. **Open in editor** opens the shown
inventory document using the system's registered application. **Reveal in Explorer** on Windows,
**Reveal in Finder** on macOS, and **Reveal in file manager** on Linux show it in the file manager.
The core verifies inventory membership and file identity,
refuses links and excluded files, and only reveals executable and launcher types. Text must pass
the existing bounded UTF-8 and binary checks; empty files and image documents can be opened.
Editor selection and opening at a particular line remain later work.

Mermaid diagrams follow the app's chosen appearance, including when it differs from the system;
changing appearance replaces the SVG while keeping its viewport and pan/zoom state. The dark
content frame uses `#1e1e1e` like the rest of the reader. Reading positions remain session-only.

A file with outstanding suggested changes has a small change dot on its tab, on its folder tab and
on **More** (whose menu adds "Outstanding changes" to its name). The files come from the core's
outstanding proposals of the specification, including suggestions in resolved discussions.

In the Document view a 14 px **overview** track beside the reader's scroll bar marks where things
are: an accent bar over each open block discussion's passage (from its first to its last block,
with a dot when it needs you) and a diamond for each suggested change placed in the document. Each
mark is a button named after its discussion or suggestion (hover shows the name), and the track's
label counts both. Clicking a mark reveals the discussion's card or the suggestion without
animation; scrolling with the wheel over the track scrolls the document. Focused check:
`npx vitest run src/features/reader src/features/review src/app` in `desktop/`; on screen,
`node scripts/e2e/run.mjs review`.

Focused checks from `desktop/`: `npx vitest run src/app/openDocuments.test.ts
src/app/fileStripModel.test.ts src/app/FileStrip.test.ts src/app/ViewMenu.test.ts
src/app/appCommands.test.ts src/features/reader/DocumentReader.test.ts
src/features/reader/useExternalOpening.test.ts src/features/reader/sharedRenderer.test.ts
src/features/reader/tauriPresentation.test.ts src/features/reader/hostViewport.test.ts`. On screen
(`node scripts/e2e/run.mjs toolbar home reader` after `pwsh scripts/run-desktop.ps1 -BuildOnly`):
the title and the document tabs at 1200 x 800 and maximized without an ellipsis, the open document
switcher with and without a filter, the open View menu,
Home's bare title bar; then edit an open file externally, navigate away and back, close a detached
inline discussion window, and switch appearance with a zoomed diagram.

## Files without a preview

Files that Peer Spec cannot preview offer **Open in browser** for HTML or **Open in native app** for other formats. HTML uses your default browser; other files use their macOS application association. The Open menu lets you choose another application or reveal the file in Finder. These choices preserve your saved reader editor, and failed document previews also offer external opening. Selecting a file does not launch an application. Run `scripts/test-native-external-files.sh` for the focused navigation and destination checks.

## Open in external applications

The native View popover’s Open split button opens the selected file in the last chosen external application, or its macOS default initially. Its menu offers installed editors (including IntelliJ IDEA and VS Code), other registered applications, an application chooser and Finder. Selecting a destination saves it immediately across sessions without opening the file. Only the main Open button launches the selected application (or reveals the file in Finder); external launch errors remain visible.

## Find, selection scrolling and copy

Command-F follows focus: the project tree opens catalog search; the reader opens document search. Command-G and Shift-Command-G find the next and previous matches, Escape closes the find bar, and Option-Command-F always opens catalog search. Dragging a text selection near the reader's top or bottom scrolls and extends it with bounded acceleration. Inline cards and project expansion use short native transitions that respect Reduce Motion. Agent messages and discussions have Copy actions; discussion exports include the original inline passage and all posted messages as Markdown.

## Scroll overview and inline-discussion rail

A narrow overview unifies the reader's vertical scrollbar and inline chats. Its native thumb shows the visible document range and supports dragging and page clicks; equal-width marks beside it show the proportional extent of verified, unresolved passages in the displayed layout. The list's compact header filter offers All, Unresolved and Resolved, defaulting to All and remembering the choice within the window. Its count follows the filtered rows; changing the filter retains an open chat and draft. Resolving or reopening updates the overview without moving the document. Click a tick or the chat button to expand the current document's thread list. Single-clicking a mark or thread opens the floating conversation without moving the document; double-click or Shift-click also reveals its passage. Clicking the open conversation again closes it while preserving its draft. The conversation slides out with the existing composer and live agent progress. Floating lists and conversations keep the document width and text wrapping. Use the pin in the list header to dock it into a separate column beside the document; the filled pin floats it again. Docking uses a short transition, preserves the mounted reader and draft, and is remembered across list collapse and document navigation in the current window. Escape/Close dismisses the conversation, retaining its shared draft; compact windows temporarily hide the floating list while a conversation is open, while docked lists keep their column. Stale or unattached discussions remain available in the discussion browser. Run `scripts/test-native-reader-rail.sh` for the focused mounted regression checks. Use `--status-filter-only` for status filtering, repeated-click dismissal and retained draft/reading-position checks.

The desktop app's rail differs: its entries sit in the margin beside the text, level with their blocks, and open the existing inline card at the block; it has no filter, pin or separate conversation, and narrows to markers in a narrow margin. See **Discussion rail (desktop)** in [Discussions](discussions.md).

## Resize the floating discussion

The floating discussion opened from the inline-chat sidebar can be resized using its left edge, bottom edge or bottom-left corner. Arrow keys work when a grip has focus. The chosen size stays available while switching discussions and documents in that window and fits within the current reader space. Run `scripts/test-native-reader-rail.sh --resize-only` for the focused mounted resize checks.

## Suggestions in an out-of-date document

The reader places an outstanding suggestion's changed passages over the document revision it displays. If the document changed after the suggestion was placed, the reader shows "The displayed document is out of date. Reload it to place this suggestion inline." instead of marking passages, and reloading places it again. A suggestion that cannot be placed for another reason names that reason beside a **Full review** button. Run `./scripts/test-core.sh -p peer-spec-core presentation` for the placement rules.

## Images and changed files

Images in a rendered document load from the saved file on disk, each bound to the revision the document was rendered against. If an image changed on disk after rendering, it shows as unavailable instead of silently differing from the text, and the reader offers the usual reload of the changed document. Checking whether the open document changed on disk compares only the saved file's revision; it does not render the document again. Run `scripts/test-native-reader.sh` for the image URL parsing checks.

## Files in OneDrive and other synced folders

Files in a folder that OneDrive or another sync service keeps are ordinary files. Listing a specification and watching it read only names and file metadata. A file that is kept online only is downloaded by Windows when Peer Spec reads it: when you open the document, when a rendered document shows the image, or when an agent run captures the specification. This is the same as in any editor. If the download fails, for example offline, that document or image reports the read error. Focused check: `pwsh scripts/test-core.ps1 -p peer-spec-core --lib -- files_marked_offline_are_read_like_any_file`.

## Mermaid diagrams

Mermaid diagrams render in the document. A diagram that carries its own Mermaid configuration (an `%%{init}%%`, `%%{initialize}%%` or `%%{config}%%` directive, or front matter with anything but a one-line `title` or `displayMode`) is not rendered; it shows as unavailable with its source, so a document cannot change the renderer's security settings or restyle the page. Run `npm test` in `desktop/` (`sharedRenderer.test.ts`) for the configuration and loading checks, and `scripts/test-native-reader.sh` and `scripts/test-diagram-zoom.sh` for the native app.

## Large documents

Long specifications (up to the 2 MB text limit, with many tables, code blocks and diagrams) open, refresh and resize without stalling: the reader positions its discussion markers and block controls in a few passes, sizes all diagrams together, and copies diagrams it rendered before when a document is refreshed or opened again instead of drawing them anew. Every block stays in the page, so find, selection, heading links and reading positions work as in a short document. A document still waits for its diagrams to finish before it replaces the one shown (about 0.1 s a diagram, at most 20). Run `npx vitest run src/features/reader/sharedRenderer.test.ts` in `desktop/` for the focused checks, and `node .specs/SPEC-008-tauri-desktop/evidence/reader-performance/drive.mjs renderer vendor/renderer/vendor large 3` (an installed Chrome, Windows path by default, `CHROME` to override) for the timings.

## Native macOS adaptation

The native title bar names the selected specification. Existing Requirements, Design and Tasks
files get quick buttons; All documents lists the real inventory in conventional/top-level,
folder and other-file groups, with a filter above eight files. Control–Tab and Control–Shift–Tab
wrap in that order. Choosing a file returns from Discussions. Home has no document tools.

The View popover holds Read/Source, zoom controls, external editor selection and Reveal in Finder.
Read/Source also remain in the native Reader menu. Bounded title/file labels and separate toolbar
items keep All documents and View usable at the 900-point minimum window width. Nonconventional
document names collapse to the All documents icon in compact windows; the selected path remains
in its tooltip and accessibility value. External opening uses the core's click-time identity and
inventory checks; executable/launcher files only
reveal. The current core refuses unsupported binary formats such as PDF/ZIP through this API, so
those files report a visible refusal from the checked Open/Reveal actions.

Skipped inventory entries have a warning popover. Outstanding-change dots and inline suggestions
come from the core's specification-wide outstanding proposal read, including resolved discussions.
Native per-file discussion rails and exact-source/full review remain available; the Tauri unified
scope list, specification-wide bulk review bar and suggestion overview marks are separate native
UI follow-ups.

Core-owned filesystem events update reader/catalog state. Detached inline editors register their
source documents independently of the main reader and release only their own registration when
closed. Focused checks after building: `scripts/test-native-reader.sh`,
`scripts/test-native-reader-rail.sh`, `scripts/test-diagram-zoom.sh`,
`scripts/test-native-external-files.sh`, and
`scripts/test-native-conversations.sh --open-document-views-only`. `scripts/test-native-adaptation.sh`
checks Home, palette, inventory and compact-window document controls.
The default mode requires foreground keyboard focus. Hosted CI uses
`scripts/test-native-adaptation.sh --without-palette-focus`, which explicitly skips
the palette check and runs the remaining checks.
