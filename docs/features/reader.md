# Reader

Document reading, the title and document bars, the overview track, review keys, find, external opening and (macOS) the inline-discussion rail.

## Desktop reader

The Tauri reader (macOS, Windows and Linux) refreshes saved documents on the core's change feed, retaining the reading position when the same document changes. Documents are watched independently in each window; navigation and closing release them. macOS elastic scrolling reports a bounded reading position and a nonnegative renderer viewport. Focused regression: in `desktop/`, `npm test -- src/features/reader/ContentSurface.test.ts`. The native macOS app keeps the sections below that name Command, Finder or WebKit.

**Window and bars.** The reader sits between the navigator and the Discussions panel (see [Projects and catalog](projects-and-catalog.md#navigator-desktop) and [Discussions](discussions.md#discussions-in-the-desktop-app)). Two bars sit above it, and neither wraps.

- The **title bar** holds the navigator toggle (**Ctrl+B**, shown while the navigator is hidden), then the app menu (⋯) on Windows and Linux (Settings, Git branches and worktrees, Add project, Quit), the breadcrumb **project › specification**, a search field, the sharing controls when collaboration is on, the agent status button, the **Discussions** button (**Ctrl+Shift+D**) and the window buttons. Share sits immediately to the right of search; while sharing, the people follow Share. In a title bar of 1000 px or more the search-and-sharing group is centred in the toolbar, between the breadcrumb side and the tools side; without sharing, the 260 px search field itself is centred. In a narrower bar the group flows after the breadcrumb. The navigator and Discussions toggles are editor-style panel icons: the glyph is filled while its region is open (no tinted button), and the Discussions toggle carries a small amber count of discussions that need you. The specification part of the breadcrumb opens the **specification switcher** (**Ctrl+P**): a filter field ("Switch specification…" with its shortcut), the project's specifications under the project's header, each with a second line (last activity and what its state mark counts) and the shown one checked, recent specifications of other projects under their own header, and the project's actions. **F6** and **Shift+F6** move the focus between the navigator, document bar, document, Discussions panel and title bar. The search field, labelled with its shortcut (**Ctrl+K**), opens the command palette. The agent status reads "N need you · N running" and opens **Agent work** (**Ctrl+Shift+A**). As the window narrows the search field shortens (never below 120 px), then the agent status shortens to its counts, then the specification name ends in an ellipsis. Settings stays reachable from the app menu while the navigator is hidden. On Home and project pages the title bar has no specification and no document tools.
- The **document bar** under it, while a specification is open, holds from the start the document tabs and the **More** documents pop-up, then the comment control (pointer mode, see Discussions), **Read | Source**, the zoom value (for example "100%"; **Ctrl+** and **Ctrl−** change it) and the **View** menu (Read, Source, zoom steps, **Find in document**, Open in editor, Reveal). Narrow content columns drop the zoom value first, then shorten the tab labels. While a document loads for longer than 300 ms a 2 px progress line runs under the bar.

**Document tabs.** Tabs for the conventional `README.md`, `requirements.md`, `design.md` and `tasks.md` appear first, in that order, only for the ones the specification has. One **Documents** pop-up lists every document the core's inventory returns: the top-level Markdown files (the conventional ones leading), each folder as a labelled section, and the files that are not Markdown under **Other files**, all by real file name, with the shown one checked. The navigator lists no documents. A shown file that has no quick tab is named on the pop-up (its relative path inside a folder), with the full path as the tooltip. With more than eight documents the menu has a filter field: type anywhere in the menu, Return chooses the first match. Specifications of other formats show only the pop-up. Left and Right arrow, Home and End move between tabs, Enter or Space opens one, and **Ctrl+Tab** and **Ctrl+Shift+Tab** (the Control key on macOS too; View menu, Next file and Previous file) move to the next and previous document in the pop-up's order, also while the keyboard focus is in the document: the document frame passes its Ctrl (Cmd on macOS) shortcuts to the app, except copy, cut, paste, select all, undo and redo, which stay in the document (`frame-focus` scenario). The shown tab is medium weight, and one indicator on the bar's lower edge glides to it (it jumps with Reduce Motion). A blue dot marks a tab with outstanding changes. Without a shown file of its own the pop-up reads **More**.

The **View** button (`…`, shown with Read | Source while a document is open) holds **Read** and **Source** (the shown mode checked, with Ctrl+1 and Ctrl+2; the menu is where they are reached once the window is too narrow for the control), **Zoom out**, **Zoom in**, **Actual size** (with the current value and the shortcuts; the menu stays open so a step can be repeated), **Open in editor** and the reveal action. **Open in editor** opens the shown inventory document using the system's registered application. **Reveal in Explorer** on Windows, **Reveal in Finder** on macOS, and **Reveal in file manager** on Linux show it in the file manager. The core verifies inventory membership and file identity, refuses links and excluded files, and only reveals executable and launcher types. Text must pass the existing bounded UTF-8 and binary checks; empty files and image documents can be opened. Editor selection and opening at a particular line remain later work.

**Reading style and positions.** Font, size (12 to 22 px, default 15), line width (narrow, medium, wide or **Full width**, which sets no maximum and lets the column fill the window) and line spacing are user settings (Settings › General › Reading, see [Settings and storage](settings-and-storage.md#desktop-settings-page)) and apply to documents and discussion messages. Where you stopped reading is saved: the core keeps the last 200 documents read and where each was left (as a fraction of the scrollable height, so it survives another text size or window width) in `reading-history.json`. Restarting the app, or coming back to a document, reopens it at that position, and Home's **Continue** and the switcher's recent specifications come from the same history.

Mermaid diagrams follow the app's chosen appearance, including when it differs from the system; changing appearance replaces the SVG while keeping its viewport and pan/zoom state. The dark content frame uses `#1e1e1e` like the rest of the reader.

A file with outstanding suggested changes has a small change dot on its tab, on its folder tab and on **More** (whose menu adds "Outstanding changes" to its name). The files come from the core's outstanding proposals of the specification, including suggestions in resolved discussions.

**Overview track.** A slim 14 px track at the document's right edge replaces its scroll bar. It shows the visible part of the document, which you drag or jump by clicking the track, and, by position, a bar over each open block discussion's passage (in the attention colour, with a dot, when it needs you) and a diamond for each suggested change placed in the document. Marks are buttons named after their discussion or suggestion (hover shows the name), and the track's label counts both. Clicking a discussion mark shows its thread in the Discussions panel; clicking a suggestion reveals it, without animation. Resolved discussions have no mark. Scrolling stays native (wheel, keyboard and assistive technology use the document's own scroller), and showing readers of a shared specification on the track is not built yet. Focused check: `npx vitest run src/features/reader src/features/review src/app` in `desktop/`; on screen, `node scripts/e2e/run.mjs reader review`.

**Review in the document.** Outstanding suggestions show at the blocks the core placed them on, with **Accept** and **Reject** and a review bar with the position and count (see [Reviewing suggestions](agent-and-proposals.md#reviewing-suggestions-in-the-desktop-app)). With focus in the document, **J** and **K** (and **[** and **]**) move between changes, and **A** and **R** accept or reject the focused change, which is the one last opened by navigation or a click; A and R do nothing without one, so the pointer-mode keys never compete with review. A key decision (or the bar's **Reject R** and **Accept A**) is held for 5 seconds with a toast and **Undo**; **Ctrl+Z** undoes it while the notice shows, and nothing is written to the specification until the time passes or you move on, decide in bulk or leave the document. The pointer buttons decide at once. Validate with `npx vitest run src/features/review` and, on screen, `node scripts/e2e/run.mjs review`.

Focused checks from `desktop/`: `npx vitest run src/app/TitleBar.test.ts src/app/openDocuments.test.ts src/app/fileStripModel.test.ts src/app/FileStrip.test.ts src/app/SpecificationSwitcher.test.ts src/app/ViewMenu.test.ts src/app/appCommands.test.ts src/features/reader`. On screen (`node scripts/e2e/run.mjs toolbar reader` after `pwsh scripts/run-desktop.ps1 -BuildOnly`): the title bar and the document tabs at 1200 x 800 and maximized without an ellipsis, the specification switcher, the open document switcher with and without a filter, the open View menu, Home's bare title bar; then edit an open file externally, navigate away and back, close a detached discussion window, and switch appearance with a zoomed diagram.

## Files without a preview

Files that Peer Spec cannot preview offer **Open in browser** for HTML or **Open in native app** for other formats. HTML uses your default browser; other files use their macOS application association. The Open menu lets you choose another application or reveal the file in Finder. These choices preserve your saved reader editor, and failed document previews also offer external opening. Selecting a file does not launch an application. Run `scripts/test-native-external-files.sh` for the focused navigation and destination checks.

## Open in external applications

The native View popover’s Open split button opens the selected file in the last chosen external application, or its macOS default initially. Its menu offers installed editors (including IntelliJ IDEA and VS Code), other registered applications, an application chooser and Finder. Selecting a destination saves it immediately across sessions without opening the file. Only the main Open button launches the selected application (or reveals the file in Finder); external launch errors remain visible.

## Find, selection scrolling and copy

Command-F follows focus: the project tree opens catalog search; the reader opens document search. Command-G and Shift-Command-G find the next and previous matches, Escape closes the find bar, and Option-Command-F always opens catalog search. Dragging a text selection near the reader's top or bottom scrolls and extends it with bounded acceleration. Inline cards and project expansion use short native transitions that respect Reduce Motion. Agent messages and discussions have Copy actions; discussion exports include the original inline passage and all posted messages as Markdown.

## Scroll overview and inline-discussion rail (macOS)

A narrow overview unifies the reader's vertical scrollbar and inline chats. Its native thumb shows the visible document range and supports dragging and page clicks; equal-width marks beside it show the proportional extent of verified, unresolved passages in the displayed layout. The list's compact header filter offers All, Unresolved and Resolved, defaulting to All and remembering the choice within the window. Its count follows the filtered rows; changing the filter retains an open chat and draft. Resolving or reopening updates the overview without moving the document. Click a tick or the chat button to expand the current document's thread list. Single-clicking a mark or thread opens the floating conversation without moving the document; double-click or Shift-click also reveals its passage. Clicking the open conversation again closes it while preserving its draft. The conversation slides out with the existing composer and live agent progress. Floating lists and conversations keep the document width and text wrapping. Use the pin in the list header to dock it into a separate column beside the document; the filled pin floats it again. Docking uses a short transition, preserves the mounted reader and draft, and is remembered across list collapse and document navigation in the current window. Escape/Close dismisses the conversation, retaining its shared draft; compact windows temporarily hide the floating list while a conversation is open, while docked lists keep their column. Stale or unattached discussions remain available in the discussion browser. Run `scripts/test-native-reader-rail.sh` for the focused mounted regression checks. Use `--status-filter-only` for status filtering, repeated-click dismissal and retained draft/reading-position checks.

The desktop app has no rail, filter or floating conversation: its discussions are in the Discussions panel, and its overview track and anchored pins are described under **Desktop reader** above and in [Discussions](discussions.md#discussions-in-the-desktop-app).

## Resize the floating discussion (macOS)

The floating discussion opened from the inline-chat sidebar can be resized using its left edge, bottom edge or bottom-left corner. Arrow keys work when a grip has focus. The chosen size stays available while switching discussions and documents in that window and fits within the current reader space. Run `scripts/test-native-reader-rail.sh --resize-only` for the focused mounted resize checks.

## Suggestions in an out-of-date document

The reader places an outstanding suggestion's changed passages over the document revision it displays. If the document changed after the suggestion was placed, the reader shows "The displayed document is out of date. Reload it to place this suggestion inline." instead of marking passages, and reloading places it again. A suggestion that cannot be placed for another reason names that reason beside a **Full review** button. Run `./scripts/test-core.sh -p peer-spec-core presentation` for the placement rules.

## Images and changed files

Images in a rendered document load from the saved file on disk, each bound to the revision the document was rendered against. If an image changed on disk after rendering, it shows as unavailable instead of silently differing from the text, and the reader offers the usual reload of the changed document. Checking whether the open document changed on disk compares only the saved file's revision; it does not render the document again. Run `scripts/test-native-reader.sh` for the image URL parsing checks.

## Files in OneDrive and other synced folders

Files in a folder that OneDrive or another sync service keeps are ordinary files. Listing a specification and watching it read only names and file metadata. A file that is kept online only is downloaded by Windows when Peer Spec reads it: when you open the document, when a rendered document shows the image, or when an agent run captures the specification. This is the same as in any editor. If the download fails, for example offline, that document or image reports the read error. Focused check: `pwsh scripts/test-core.ps1 -p peer-spec-core --lib -- files_marked_offline_are_read_like_any_file`.

## Mermaid diagrams

In the Tauri reader, **Fix diagram with agent** starts a source-anchored Agent request with the effective Settings → Diagram repair model and the renderer's error. It validates the saved whole diagram before submitting through the normal composer; a repeated click reopens the same retained draft or discussion. A missing model shows setup guidance, and a failed submission keeps its draft for retry. Comment, Ask and Edit pointer modes still target the diagram itself; the repair button keeps its own action in those modes. Focused checks from `desktop/`: `npx vitest run src/features/reader/sharedRenderer.test.ts src/features/reader/ContentSurface.test.ts src/features/reader/DocumentReader.test.ts src/features/composer/composerSession.test.ts` (local provider stubs, no real model calls).

Mermaid diagrams render in the document. A diagram that carries its own Mermaid configuration (an `%%{init}%%`, `%%{initialize}%%` or `%%{config}%%` directive, or front matter with anything but a one-line `title` or `displayMode`) is not rendered; it shows as unavailable with its source, so a document cannot change the renderer's security settings or restyle the page. Run `npm test` in `desktop/` (`sharedRenderer.test.ts`) for the configuration and loading checks, and `scripts/test-native-reader.sh` and `scripts/test-diagram-zoom.sh` for the native app.

Zoom a diagram with its zoom controls, a touchpad pinch or Ctrl+wheel with the pointer on it; the diagram is drawn again at each size, so it stays sharp. A plain scroll over a diagram at its fitted size scrolls the document. Once zoomed, a scroll that starts on the diagram pans it up to its edge, and a scroll that started on the document keeps scrolling the document when the diagram passes under the pointer. On screen: `node scripts/e2e/run.mjs reader` after `pwsh scripts/run-desktop.ps1 -BuildOnly`.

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

## Tauri reader on macOS

The Tauri app serves the shared renderer from its compiled-in `peerspec-renderer://localhost/index.html` resource into an opaque, sandboxed iframe. WebKit reports frame loads to the host navigation guard, so the macOS host admits that exact renderer document as well as application pages. Other renderer paths, foreign hosts, credentials, ports and query strings are refused. The content CSP, iframe sandbox and application command capabilities are retained.

Build the Tauri bundle with `./scripts/run-desktop.sh --build-only`. Focused regressions: `./scripts/test-core.sh -p peer-spec-desktop --features tauri/custom-protocol app_windows::tests` and `./scripts/test-core.sh -p peer-spec-desktop --features tauri/custom-protocol content::`. Frontend checks, from `desktop/`: `npm test -- src/features/reader/tauriKeyboard.test.ts src/features/reader/tauriPresentation.test.ts src/app/appCommands.test.ts`. A real bundle smoke check on 2026-10-13 confirmed the fixture reader, Mermaid, code highlighting, Read/Source switching and Cmd+F search.

Discussion passage navigation waits for the matching render generation. Anchors loaded during rendering or refresh are sent after rendering, so the overview and **Show in document** keep their source locations. Focused regression: in `desktop/`, run `npm test -- src/features/reader/ContentSurface.test.ts`.


## Desktop find highlight cleanup

Changing Find in document clears the previous highlights immediately while the new query is searched.
An empty query, a query with no matches, closing Find, or leaving its view removes its highlights.
Focused check from `desktop/`: `npm test -- src/features/reader/FindBar.test.ts src/features/reader/tauriFind.test.ts`.
