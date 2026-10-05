# Peer Spec macOS app shell: UI/UX reconstruction reference

Purpose: let the React/Tauri client reproduce the native macOS app shell closely. Everything in sections 1-8 is current behaviour read from source; section 9 is suggestions only. Paths are relative to `macOS/PeerSpecApp/` unless noted. Line numbers refer to the files as of this branch.

Conventions: "pt" = SwiftUI points (1 CSS px at 1x). SwiftUI semantic font sizes on macOS (approximate, system-defined, not coded): `.body` 13, `.callout` 12, `.subheadline` 11, `.caption`/`.caption2` 10, `.headline` 13 semibold, `.title3` 15, `.title2` 17. Control heights on macOS (approximate, system-defined): regular about 22, small about 19, mini about 16. Where a value is "system default" it is not coded in the repo and must be matched visually.

The full-window reference showed the unified toolbar, error banner, sidebar, discussions navigator and editor. The worker inspector showed the Agent activity popover.

---

## 1. Window structure

### 1.1 Scenes and window

| Item | Value | Source |
|---|---|---|
| Main scene | Single `Window("Peer Spec", id: "workbench")` (not a WindowGroup: one main window) | `App/PeerSpecApp.swift:11` |
| Default size | 1280 x 820 | `App/PeerSpecApp.swift:20` |
| Minimum size | 900 x 600 (no max) | `App/PeerSpecApp.swift:35` |
| Toolbar style | `.unified(showsTitle: false)`: title and toolbar share one row, native title text hidden; the app draws its own breadcrumb title in the toolbar | `App/PeerSpecApp.swift:21` |
| Settings | Separate native `Settings` scene (Cmd+,), fixed 720 x 480 | `App/PeerSpecApp.swift:23-25`, `Features/Agent/ProviderSettingsView.swift:4-27, 144` |
| Appearance | System / Light / Dark applied to `NSApp.appearance` and `preferredColorScheme` | `App/PeerSpecApp.swift:15-18`, `App/AppearancePreference.swift:6-29` |
| Touch Bar | Zoom controls | `App/PeerSpecApp.swift:37` |
| Window content stack | Vertical stack, spacing 0: failure banner, fresh-start banner, then either the store-refusal screen or the split view | `Features/Projects/WorkbenchView.swift:8-22` |
| Text selection | Enabled globally in the workbench (all text selectable) | `Features/Projects/WorkbenchView.swift:23` |

### 1.2 Pane layout (main window)

Two-column `NavigationSplitView` (sidebar + detail). There is no third system column and no system inspector (`.inspector`) anywhere. Secondary panes are in-detail splits, overlays and popovers.

```
+--------------------------------------------------------------------------+
| unified toolbar: [traffic lights] [breadcrumb][sidebar toggle] ... [tools]|
+--------------------------------------------------------------------------+
| WorkbenchFailureBanner (only when alert != nil)                           |
| FreshStartArchiveBanner (only when freshStartArchive != nil)              |
+----------------+---------------------------------------------------------+
| Sidebar        | Detail (one of, see 1.3)                                |
| 250..310..440  |  - Reader: [ content (min 360) | outline (340..420..600)]|
|                |           + overlay inline-discussion rail (right edge) |
| Projects hdr   |  - Discussion navigator (replaces reader, slides in)    |
| search (opt.)  |  - Project overview / archived spec / empty states      |
| catalog tree   |                                                         |
| git footer     |                                                         |
+----------------+---------------------------------------------------------+
```

| Pane | Widths | Contents | Show/hide | Source |
|---|---|---|---|---|
| Sidebar (catalog) | min 250, ideal 310, max 440 | "Projects" header row, optional search field, source-list outline tree, optional Git footer | Native split-view toggle (system sidebar button in toolbar, visible in screenshot right after the breadcrumb); can be collapsed by dragging/toggle | `WorkbenchView.swift:14-16, 179-229` |
| Detail | fills remainder (window min 900 minus sidebar) | `WorkbenchDetail` chooses content | n/a | `Features/Reader/DocumentViews.swift:5-48` |
| Reader content | min 360, flexible | Rendered (WebKit) or Source text | Always when a document is open | `DocumentViews.swift:396` |
| Outline (right) | min 340, ideal 420, max 600; sidebar list style; items indented 10pt per heading level; 2-line clamp | Heading list (click scrolls reader). Inside an `HSplitView` with the reader, so the divider is user-draggable | Toolbar "Outline" button or Cmd+Opt+L; only present when `isOutlineVisible` and outline non-empty (default hidden) | `DocumentViews.swift:289, 406-428`, `App/WorkbenchViewModel.swift:182` |
| Inline-discussion rail | overview strip 28 wide (4 trailing pad, 12 vertical pad); thread list 220 wide; docked column 254; floating card default width 440 (resizable; min 420 width, min 320 height when resizing) | Overlay on the reader's trailing edge: overview/mini-map + counter, thread list, one floating conversation card. Docking reserves 254pt of reader width (via trailing padding) | Collapse/expand button in the strip; pin button docks/floats; Esc closes card then collapses list | `Features/Reader/ReaderDiscussionRail.swift:62, 82-140, 150-212` |
| Discussion navigator (global) | Left list min 180, ideal/initial divider 260, no max; right editor min 340; whole split min height 400 | Left: "Discussions" heading, New, Resolve all, Global/Inline segmented, Show filter menu, session list. Right: conversation editor or "Choose a discussion" empty state | Toolbar "Discussions" button toggles; replaces the reader (full detail area), slides in from trailing edge; Esc closes | `Features/Conversations/DiscussionNavigator.swift:21-112, 143-166`, `DocumentViews.swift:13-24` |
| Activity (agent editing queue) | Popover, default 720 x 520 (`presentationSize`, adjustable) | Editing mode, queue list and details, settings | Toolbar "Activity" button, popover anchored under the button (AppKit `NSPopover`, transient) | `Features/Agent/EditingActivity.swift:40, 355-363, 535-560` |
| Notifications | Popover 360 x 360 | Completed-agent inbox | Toolbar bell | `Features/Agent/AgentNotifications.swift:32-74` |
| Focused inline discussion fallback | Popover 440 wide, height 360 min / 600 ideal / 720 max, arrow on trailing edge | Used in Source mode when the rail card has no geometry | Auto | `DocumentViews.swift:229-241` |

Rules:
- Detail content switch (`WorkbenchDetail`): if discussions visible and a specification is selected, show navigator; else project overview if a project row is selected; else "Archived Specification" empty state if the spec is unavailable; else reader. (`DocumentViews.swift:13-38`)
- Navigator slide transition: move from trailing edge, 0.22 s ease-in-out; Reduce Motion replaces with opacity fade and no animation. Reader/overview swap uses opacity. `.padding(.top, 1)` keeps the split off the titlebar safe area. (`DocumentViews.swift:23, 37, 43-45`)
- Sidebar bottom: when a project is active, a Git footer row ("branch name", `RepositorySidebarControl`) is pinned under the tree with a top divider (`WorkbenchView.swift:222-225`, `Features/Projects/RepositoryControls.swift:4-47`).

### 1.3 Sidebar internals

| Element | Spec | Source |
|---|---|---|
| Header row | `HStack` spacing 6; "Projects" in `.callout` secondary, left; right: search button (24x24), ellipsis menu (24x24), plus button (24x24); `.padding(.horizontal)` (16), top 10, bottom 4 | `WorkbenchView.swift:235-281` |
| Search field | Hidden until activated. Rounded-border text field "Search projects and specifications" + `xmark.circle.fill` borderless clear button; horizontal pad 16, vertical 8; auto-focus on activate; Esc closes | `Features/Projects/CatalogSearch.swift:8-40` |
| Tree | AppKit `NSOutlineView`, `.sourceList` style, no header, single selection, empty selection allowed, drag-reorder of projects only in Manual sort with no query | `Features/Projects/CatalogTreeView.swift:10-30, 134-146, 187-200` |
| Row heights | 28 default; specification and document rows 40 when they show a secondary path line (caption, secondary, one line) | `CatalogTreeView.swift:135-142` |
| Section row | "Opened specifications" group row: `.caption` bold, secondary; not collapsible | `CatalogTreeRow.swift:12`, `CatalogTreeView.swift:124-126, 137-139` |
| Project row | `Label(folder icon)` (1 line), spacer, optional recovery warning badge, worktree badge, 16pt spinner while closing, trailing "..." menu 28x24 (`ellipsis`, 12 semibold, secondary) | `CatalogTreeRow.swift:14-27` |
| Specification row | Icon `doc.text` (or `doc.badge.ellipsis` secondary when unavailable), title + optional caption path line, badge, "..." menu 28x24 (only "Rename..."); tooltip = path ("Unavailable: path" when unavailable) | `CatalogTreeRow.swift:28-50, 154-177` |
| Document row | Kind icon (secondary): markdown `doc.richtext`, image `photo`, unsupported `questionmark.square.dashed`, source text `curlybraces`; tooltip "relative/path - 12 KB" | `CatalogTreeRow.swift:79-104` |
| "Show more"/"Show less" | Plain button text in accent colour. Projects show only first 5 specifications (plus the selected one) unless expanded or searching | `CatalogTreeRow.swift:54-62`, `CatalogTreeView.swift:300-309` |
| Inline note rows | `info.circle` + `.caption` secondary, 1 line, tooltip full text. Used for "Loading files...", "No supported files", project warnings | `CatalogTreeRow.swift:66-67`, `CatalogTreeView.swift:292-298` |
| Expansion | Project expanded persistently, forced expanded while searching; section never collapses; expand/collapse 0.12 s animation, 0 s under Reduce Motion | `CatalogTreeView.swift:70-85, 148-153, 186-200` |
| Return key | Activates the selected row (same as click) | `CatalogTreeView.swift:201-207` |

Sidebar empty/loading states: spinner "Loading projects..." centred; failure shows `exclamationmark.triangle` "Projects unavailable" + `InlineNotice` + "Try again"; empty shows `folder` "No Projects" (or "No Matches" while searching) with prominent "Add Project..." or bordered "Clear Search" (`WorkbenchView.swift:187-220`).

### 1.4 Detached windows and sheets

| Window | Spec | Source |
|---|---|---|
| Detached discussion | Native `NSWindow`, titled/closable/miniaturizable/resizable, content 680 x 700, centred; title = discussion title or "Chat Draft"; content is the conversation editor with default padding; closing is vetoed while the session is closing; released on close | `Features/Conversations/ConversationViews.swift:427-460` |
| Proposal review ("Suggested changes") | Native `NSWindow`, 880 x 680, min 620 x 420, resizable, centred; cannot close while a decision is being applied | `Features/Review/ProposalReviewSession.swift:250-268` |
| Add project sheet | Width 520, padding 20, grouped form; title `.title2` bold; footer: optional spinner + "Scanning project..." (`.caption` secondary), spacer, Cancel (bordered, Esc), Add (prominent, Return); dismiss disabled while scanning; Name field auto-focused | `Features/Projects/ProjectSheets.swift:4-70` |
| Rename project / specification sheets | Width 440, padding 20, VStack spacing 16, `.title2` bold title, rounded text field, inline error notice, Cancel (Esc) + prominent Rename (Return); Rename disabled while saving or empty (trimmed) | `Features/Projects/ProjectActions.swift:52-90, 92-130` |
| Specification locations sheet | Title `.title2` bold + info-help popover; list min height 180; per-row minus button (bordered, small); "Add location" bordered small | `ProjectSheets.swift:72-130` |
| Specification archive sheet | min width 580 (ideal 680), min height 360, padding 20; title `.title2` + "Done" (Esc); list rows: `archivebox`, title, caption path, trailing `chevron.right` | `Features/Projects/SpecificationArchive.swift:8-47` |
| Info popover (`InfoHelp`) | `info.circle` secondary button; opens on hover and click; popover 280 wide, `.callout`, padding 12, text selectable | `Features/Agent/InfoHelp.swift:1-33` |

Sheets presented from the main window: add project, archive, root settings, new specification, rename project, rename specification (`WorkbenchView.swift:24-41`); Git browser/worktree sheets via `RepositoryPresentationHost` (`:42`).

---

## 2. Toolbar

All toolbar content is attached to the detail column (`WorkbenchView.swift:19`), so it is one row in the unified title bar to the right of the sidebar column. Controls use the default toolbar control size (regular, icon-only labels, system toolbar bezels). The sidebar itself has no toolbar items except the system sidebar toggle.

### 2.1 Items in order (left to right)

| # | Placement | Item | Control | SF Symbol | Tooltip (`.help`) | Enabled / state rules | Source |
|---|---|---|---|---|---|---|---|
| 1 | `.navigation` (leading) | Breadcrumb title "Peer Spec" > folder > spec > document | Non-interactive composite (not a button); accessible as one element; tooltip is the full path | `folder`, `doc`, `doc.text`, separators `chevron.right` | Joined "Peer Spec, repo, spec, doc" | Segments appear only when a repo, spec or document is selected | `WorkbenchView.swift:47-49, 103-176` |
| 2 | `.navigation` (conditional) | Discuss selection / Reattach here (+ "Cancel Reattachment" text button) | Button, label icon-only in toolbar | `text.bubble` | "Discuss selected text or diagram" / "Reattach this discussion to the selection" | Only shown while a text/diagram selection exists or a discussion awaits reattachment; disabled when current mode has no selection | `DocumentViews.swift:242-270` |
| 3 | `.automatic` | Flexible spacer | `Spacer` | - | - | Pushes the next group to the trailing side | `WorkbenchView.swift:50-52` |
| 4 | `.primaryAction` group (trailing) | Discussions | Toggle-style button (tinted accent when on) | `bubble.left.and.bubble.right` | On: "Hide discussions (Escape)"; off: "Browse global and inline discussions" | Disabled with no selected specification; a11y value Shown/Hidden | `WorkbenchView.swift:54-63` |
| 5 | same | Notifications | Button + popover (360x360); badge count text `.caption` bold monospaced digits beside the icon | `bell` / `bell.badge.fill` (when unread > 0) | "Agent notifications" | Shown only when conversations workspace loaded; label "Notifications, N unread" | `AgentNotifications.swift:13-31`, `WorkbenchView.swift:64-66` |
| 6 | same | Activity | AppKit icon-only rounded button hosting an `NSPopover` anchored below it, frame 32 x 22 | `list.bullet.rectangle` | "Activity" | Shown only with a selected specification and agent settings; selected state while popover open | `EditingActivity.swift:355-363, 415-440` (anchor button), `WorkbenchView.swift:67-69` |
| 7 | same | Open file externally | Split `Menu` with primary action (icon+label "Open", fixed size). Icon = preferred app's real icon at 16x16, else system symbol | `arrow.up.forward.app` | "Open in <App>" / "Open in the default browser" / "Open in the default application" | Shown when spec available and a document selected; disabled while preferences load/save. Menu: Open in browser/default application; Use default application; installed editors (IntelliJ, VS Code, Cursor, Sublime, TextEdit...) with app icons; Other application...; Reveal in Finder (`folder` icon) | `Features/Reader/ExternalFileOpenButton.swift:35-76`, `WorkbenchView.swift:70-76` |
| 8 | same | Presentation "Read / Source" | Segmented picker, fixed width 150, text labels | none | none (a11y id `reader-mode`) | Disabled with no document snapshot or for source-text documents (forced Source) | `WorkbenchView.swift:77-88` |
| 9 | same | Zoom | `ControlGroup` of 3 buttons: zoom out (icon), percent text (monospaced digits, e.g. "100%", resets to actual size), zoom in (icon). Step x/÷ 1.2; range 0.5 to 4 | `minus.magnifyingglass`, `plus.magnifyingglass` | "Zoom Out (Cmd -)", "Actual Size (Cmd 0)", "Zoom In (Cmd +)" | Group disabled with no document; out disabled at <= 50 %, in at >= 400 % | `Features/Reader/ReaderZoomControls.swift:1-37`, `WorkbenchView.swift:89` |
| 10 | same | Outline | Toggle button (icon-only) | `list.bullet.indent` | "Hide outline" / "Show outline" | Disabled when the document has no headings | `WorkbenchView.swift:90-97` |

Notes:
- Overflow: when the window is narrow SwiftUI/AppKit moves trailing items into the standard `>>` overflow menu (visible at the right of the screenshot). No custom overflow code or priorities exist; item 1 (breadcrumb) truncates first via per-segment `lineLimit(1)` + middle truncation, and the document segment has `layoutPriority(1)` so it shrinks last.
- There is no global search field in the toolbar; catalog search lives in the sidebar header and document find is a bar inside the reader (Cmd+F).
- Window controls (close/minimise/zoom) are standard traffic lights; `NativeCloseButton` re-uses the genuine AppKit close button inside custom panel headers at its native size (`App/NativeCloseButton.swift:7-54`).

### 2.2 Breadcrumb typography (item 1)

`HStack` spacing 7; "Peer Spec" `.headline`, fixed size; then a 14pt-tall `Divider` with 2pt horizontal padding when any segment exists; rows use `.subheadline`; leading icons `.tertiary`; texts secondary, 1 line, middle truncation; the document name is `.medium` weight in primary colour; chevron separators `.caption2` semibold `.tertiary` and hidden from accessibility (`WorkbenchView.swift:121-176`).

### 2.3 Sidebar header controls

| Control | Type | Symbol | Tooltip / a11y | Behaviour | Source |
|---|---|---|---|---|---|
| Search | Borderless button 24x24 | `magnifyingglass` | "Search projects and specifications" (hint "Reveals and focuses catalog search") | Shows and focuses search field (also Cmd+Opt+F) | `CatalogSearch.swift:43-58` |
| Project actions | Borderless menu, no indicator, 24x24 | `ellipsis` | "Project actions" | Sort projects (submenu, inline radio: Manual order / Last update time / Last activity), Sort specifications (Last update time / Last activity / Alphabetical - ascending / descending), divider, Specification Archive..., divider, Open Specification..., Add Specification... (disabled if cannot create), [if project selected: divider, Rename..., Close Project], [if project context: divider, Refresh Project]. Sort items disabled while preferences load/save (checkmark shows current) | `WorkbenchView.swift:242-270`, `CatalogSortMenus.swift:131-148` |
| Add project | Borderless button 24x24 | `plus` | Tooltip "Open Folder...", a11y "Open Folder" | Opens Add Project sheet | `WorkbenchView.swift:271-276` |

---

## 3. Menus and commands

Source: `App/PeerSpecCommands.swift`. Menus act on the focused window's model (`@FocusedObject`); items are disabled when no window model exists.

| Menu | Item | Shortcut | Enabled when | Line |
|---|---|---|---|---|
| File (replaces New Item group) | Add Specification... | Cmd+N | `canStartCreation` | 9-10 |
| | Open Specification... | Cmd+O | model present | 12-13 |
| | (divider) | | | 15 |
| | Open Folder... | Shift+Cmd+O | model present | 16-17 |
| View (after sidebar group) | Appearance > inline picker System / Light / Dark | none | preferences loaded and not saving | 21, `AppearancePreference.swift:36-52` |
| | (divider) | | | 22 |
| | Find... | Cmd+F | always (routes: focused finder, discussion transcript, document, else catalog search) | 23-24 |
| | Find in discussion... | Ctrl+F | always | 25-26 |
| | Find next | Cmd+G | always | 27-28 |
| | Find previous | Shift+Cmd+G | always | 29-30 |
| | Search projects and specifications | Opt+Cmd+F | model present | 31-33 |
| | Refresh Project | Cmd+R | project or a project-owned spec selected | 34-36 |
| | Show / Hide Outline (label toggles) | Opt+Cmd+L | model present | 37-39 |
| Reader (custom menu) | Read | Cmd+1 | document selected | 42-44 |
| | Source | Cmd+2 | document selected | 45-47 |
| | (divider) | | | 48 |
| | Zoom In | Cmd++ | document selected | 49-51 |
| | Zoom Out | Cmd+- | document selected | 52-54 |
| | Actual Size | Cmd+0 | document selected | 55-57 |
| Project (custom menu) | Rename... | Shift+Cmd+R | project selected | 60-64 |
| | Close Project | Shift+Cmd+Delete | project selected | 65-70 |
| App menu | Settings... (system Cmd+,), Quit/Restart handled by lifecycle gate (see 4.6) | system | | `PeerSpecApp.swift:23`, `PeerSpecLifecycle.swift:148` |

Wording notes: some labels are Title Case with trailing "..." (File menu, Rename...), others sentence case ("Find in discussion...", "Find next", "Search projects and specifications") — the app's UI rule is sentence case (`AGENTS.md` Native UI), so new web labels should be sentence case.

Other keyboard bindings in shell UI: Esc closes (in priority order) catalog search (`CatalogSearch.swift:36-39`), discussion navigator (`DocumentViews.swift:21`), inline rail card then list (`ReaderDiscussionRail.swift:143-146`), find bar, popovers; Return on a catalog row activates it (`CatalogTreeView.swift:201-207`); sheets: Esc = cancel, Return = default action.

### Context menus

| Target | Items | Source |
|---|---|---|
| Project row (right-click) and its "..." menu | Rename...; Close Project; divider; Add Specification... (disabled when project has no roots); Specification Locations... / Configure Specification Locations... (when none); Git branches and worktrees... (icon `arrow.triangle.branch`); Visible specifications...; Refresh. All disabled while closing or while a Git operation runs | `ProjectActions.swift:28-48`, `CatalogTreeRow.swift:25` |
| Specification row (right-click and "..." menu) | Rename... | `CatalogTreeRow.swift:33-49` |
| Open-externally button | See toolbar item 7 | `ExternalFileOpenButton.swift:36-57` |
| Conversation editor "More discussion actions" menu, "Open in window" | Present in the conversation editor (out of scope for details) | `Features/Conversations/ConversationViews.swift:32-35` |

---

## 4. Notices, errors, recovery blockers, alerts

### 4.1 InlineNotice (the one non-modal feedback component)

`App/InlineNotice.swift:6-69`

| Property | Value |
|---|---|
| Layout | HStack top-aligned, spacing 8: severity icon (hidden from AX) then VStack (spacing 3): optional title (`.semibold`) then message; full width, left aligned |
| Font | `.callout` (about 12pt); text colour `.primary` (not tinted); selectable; multi-line, never truncated (`fixedSize` vertical) |
| Padding | 10 on all sides |
| Surface | `Color.primary` at 3.5 % opacity fill (very light neutral tint), corner radius 6 |
| Border | 1pt inside stroke in the severity accent at 24 % opacity (65 % when macOS "Increase contrast" is on) |
| Icon | Coloured with the accent; no coloured fill behind it |
| A11y | One combined element: label "<Severity>: <Title>. <message>" |

Severity table (icon is as important as colour, per the doc comment):

| Severity | SF Symbol | Label | Accent light (rgb) | Accent dark (rgb) |
|---|---|---|---|---|
| error | `exclamationmark.circle.fill` | Error | 0.62, 0.25, 0.24 (about #9E403D) | 0.88, 0.57, 0.55 (about #E0918C) |
| warning | `exclamationmark.triangle.fill` | Warning | 0.53, 0.37, 0.16 (about #875E29) | 0.85, 0.69, 0.43 (about #D9B06E) |
| information | `info.circle.fill` | Information | system secondary (grey) | system secondary (grey) |

(`InlineNotice.swift:10-14, 18-22, 33-45`.) In the screenshot the error notice shows a dark-red filled circle, bold title, then wrapped message lines, on a faint pinkish-grey surface with a rose border.

### 4.2 Application banners (above the split view)

| Banner | Layout | Content | Dismiss | Source |
|---|---|---|---|---|
| Workbench failure | HStack spacing 8: scrollable notice (max height 150, grows to fit up to that) + dismiss `xmark` borderless button; padding 12; opaque window-background fill; not modal; selection and drafts untouched | `alert.title` / `alert.message` / severity from `WorkbenchAlert`. Titles are plain sentences, usually "Couldn't <verb> <noun>" or "<Thing> could not be <verb>" (see 4.4) | Tooltip + label "Dismiss"; id `dismiss-workbench-error` | `InlineNotice.swift:86-112` |
| Fresh-start archive | Same layout, `.information` severity | Title "Peer Spec started with a new data folder", message "Your earlier data folder was kept at <path>. Delete it when you no longer need it." | Tooltip/label "Dismiss notice" | `InlineNotice.swift:116-141` |

The same failure banner is also shown at the top of the Settings window (`ProviderSettingsView.swift:7-10`). Only one alert is held at a time (`@Published var alert: WorkbenchAlert?`, `WorkbenchViewModel.swift:185`); a new one replaces the old.

### 4.3 Error presentation by code

`App/WorkbenchErrorPresentation.swift` is the single mapping from the core's stable error `code` to severity and wording; presentation is by code, never by parsing messages; an unknown code shows the core message as an error (lines 3-8, 80).

| Code(s) | Severity | Shown text |
|---|---|---|
| invalid_input, unavailable, storage, io, invalid_encoding, recovery_required, not_found, store_refused, git_failed | error | Core message as-is |
| conflict, limit | warning | Core message as-is |
| not_admitted | information | "Peer Spec is busy right now. Try again in a moment." + detail line = core message |
| cancelled | information | "The operation was cancelled." (not shown as failure by callers that cancelled) |
| outcome_unknown | warning | "It is not known whether this finished. Check the current state before trying again." + detail |
| git_network | error | "Git could not reach the remote. Check your network connection and try again." + detail |
| git_authentication | error | "Git could not sign in to the remote. Check your credentials and try again." + detail |
| git_conflict | warning | "Git stopped because of a conflict. Resolve it in the repository, then try again." + detail |
| git_interrupted | warning | "Git was interrupted before it finished. Try again." + detail |
| mode_change_pending | information | "Editing input waits for the selected mode to take effect. Try again in a moment." + detail |
| agent_capacity | information | "Every Codex session is in use. Try again when one finishes." + detail |
| steering_target_ended | warning | "The Codex turn ended before this message could steer it. Nothing was sent and your draft is kept." + detail |
| closed | error | "Peer Spec has closed its data folder. Restart Peer Spec to continue." + detail |
| native (non-core) | error | Localized description |

Wording pattern: first sentence says what happened; second sentence (when a remedy exists) says what to do ("Try again...", "Check ...", "Restart ..."); the original core message goes on a second line as detail. `text` = summary + newline + detail. A `context` (e.g. a file path) is put on its own first line (`WorkbenchViewModel.swift:98-106`). Examples of banner titles: "Couldn't open specification", "Couldn't locate specification", "Couldn't move project", "Couldn't remove project", "Unable to save preferences", "Unable to open file", "Live updates are interrupted", "File changes are not observed", "Document check failed", "Specification refresh failed", "Codex is still working" (grep `WorkbenchViewModel.swift` for `WorkbenchAlert(`).

### 4.4 Recovery blockers

Persistent, non-modal warnings tied to a scope (specification, project, discussion); each action asks for confirmation first.

| Piece | Spec | Source |
|---|---|---|
| Placement | Specification scope: top of the reader (safe-area inset, bar material background, padding 8). Project scope: a "Needs recovery" section of the project overview list (padding 0). Catalog badge on affected rows | `DocumentViews.swift:186-193`, `RecoveryBlockerViews.swift:12-28, 85-95, 100-111` |
| Content | `InlineNotice` severity warning with title and message (diagnostic + guidance); optional second `InlineNotice` (error, title "The action did not finish") with the core's refusal reason | `RecoveryBlockerViews.swift:31-39` |
| Buttons | HStack spacing 8, bordered, `.small`: action buttons (Complete, Revert, Abandon (keep files), Discard) and "Show activity" when the remedy is in Activity; small spinner while resolving; buttons disabled while resolving | `RecoveryBlockerViews.swift:41-65`, `RecoveryBlockerText.swift:7-13` |
| Confirmation | Native confirmation dialog, title visible, message = precise disk effect, destructive-role button for Revert and Discard, Cancel | `RecoveryBlockerViews.swift:67-82`, `RecoveryBlockerText.swift:15-23` |
| Badge | `exclamationmark.triangle.fill` orange; tooltip "Needs recovery. Select it to review the options." | `RecoveryBlockerViews.swift:85-95` |

Titles/messages: "Source change partly applied", "Source change needs a decision", "Specification creation failed", "A Codex run could not be recovered", "The editing queue could not be restored". Confirmation titles: "Complete this source change?", "Restore the original files?", "Keep the files and release the specification?", "Discard this failed creation?". The messages in `RecoveryBlockerText.swift:47-110` always state exactly what happens to files on disk and what is left alone.

### 4.5 Other in-pane notices

| Where | Pattern | Source |
|---|---|---|
| Document changed on disk | Bar under the toolbar: callout text "This document has changed on disk.", spacer, "Reload" button; padding 8, bar material | `DocumentViews.swift:194-204` |
| Stale source reveal | Floating overlay at the top of the reader: warning triangle label, padding 10, `.regularMaterial`, corner radius 8 | `DocumentViews.swift:207-217` |
| Document unavailable | Empty-state with `exclamationmark.triangle`, path in `.headline`, `InlineNotice`, optional "Open in..." button | `DocumentViews.swift:147-159` |
| Project warnings | "Needs attention" list section with warning notices | `DocumentViews.swift:79-85` |

### 4.6 Modal alerts and confirmation dialogs (native `NSAlert` / `.alert`)

| Trigger | Title | Body (summary) | Buttons | Source |
|---|---|---|---|---|
| Quit/restart with agents running | "Agent sessions are still working." | "Quitting/Restarting stops the active sessions. Your discussions and saved work will remain available." + bullet list of consequences (turns stopped, queued requests paused not cancelled, etc.) | "Keep working" (default), "Stop sessions and quit/restart" | `PeerSpecLifecycle.swift:120-137, 12-48` |
| Quit/restart with non-agent work | "Peer Spec is still working." | "...interrupts the work below..." + bullets | "Keep working", "Quit anyway"/"Restart anyway" | same |
| Draft not saved | "Some draft text could not be saved." | "Keep Peer Spec open to retry saving. Quitting now discards unsaved changes." (restart variant differs) | "Keep working", "Quit without saving" (not on restart) | `PeerSpecLifecycle.swift:197-203` |
| Stop failed | "Codex has not confirmed it stopped." | Presented error text | "Keep working" | `PeerSpecLifecycle.swift:240-246` |
| Close failed | "Peer Spec could not finish closing its data folder." | Error + "Quitting releases the folder." | "Quit" | `PeerSpecLifecycle.swift:269-273` |
| Delete discussion | `Delete "<title>"?` / "Delete untitled discussion?" | "This <global/inline> discussion's N messages and M drafts will be deleted. Source files stay unchanged. Retained history: ..." | "Delete" (destructive), "Cancel"; sheet on the key window | `Features/Conversations/DiscussionDeletion.swift:26-45` |
| Discard deleted discussion | "Close deleted discussion?" | explains remaining editors are discarded | "Discard and close" (destructive), "Cancel" | same `:15-22` |
| Run queued request now | "Run this request now?" | "Runs alongside other sessions. Their changes may conflict." | "Cancel" (Return default), "Run now" | `EditingActivity.swift:254-259` |
| Start fresh (store refusal) | "Start fresh?" | explains rename-to-archive, nothing deleted | "Cancel", "Start fresh" | `StoreRefusalView.swift:49-54` |
| Clear temporary files / Delete worktree | `.alert` | out of shell scope | | `StorageSettingsView.swift:165`, `RepositoryControls.swift:137` |

Pattern: warning style, primary non-destructive choice is the default (Return) for stop/run actions; destructive buttons carry the destructive role; every confirmation states what is kept ("Source files stay unchanged", "Nothing is deleted").

### 4.7 Store refusal screen (replaces the whole split view)

Centred `ContentUnavailableView` (`StoreRefusalView.swift:13-48`): large symbol + title; explanation text; selectable monospaced `.callout` detail (path / reason), max width 520; optional "Start fresh failed" notice; actions: "Retry" (default; only for in-use / not writable), "Start fresh..." (default; only when earlier data needs it), "Quit Peer Spec". Variants:

| Refusal | Symbol | Title |
|---|---|---|
| in use | `lock` | Data folder in use |
| needs fresh start | `externaldrive.badge.exclamationmark` | Earlier data cannot be opened |
| created by newer version | `externaldrive.badge.exclamationmark` | Data created by a newer version |
| not writable | `exclamationmark.triangle` | Data folder not writable |
| network share | `exclamationmark.triangle` | Data folder on a network share |
| cloud-synced root | `exclamationmark.triangle` | Data folder in a cloud-synced location |
| not a data directory | `exclamationmark.triangle` | Folder is not a data folder |
| sqlite mismatch | `exclamationmark.triangle` | Unsupported SQLite library |

Explanations are in `StoreRefusalView.swift:87-106` (each ends in a remedy). The holder description reads "<interface> (process <pid>, started <abbreviated date time>)" or "An unknown application".

---

## 5. Typography and sizing

### 5.1 Fonts

| Use | Font | Source |
|---|---|---|
| Breadcrumb app name | `.headline` | `WorkbenchView.swift:124` |
| Breadcrumb segments | `.subheadline`; document `.medium` | `WorkbenchView.swift:160, 156` |
| Breadcrumb chevrons | `.caption2` semibold | `WorkbenchView.swift:172` |
| Sidebar header title | `.callout`, secondary | `WorkbenchView.swift:238` |
| Sidebar section / group rows | `.caption` bold, secondary | `CatalogTreeRow.swift:12` |
| Sidebar path sub-line | `.caption`, secondary, 1 line | `CatalogTreeRow.swift:161-166` |
| Row "..." glyphs | system 12 semibold, secondary | `CatalogTreeRow.swift:37-39` |
| Notice text | `.callout` (title `.semibold`) | `InlineNotice.swift:61, 53` |
| Notification badge count | `.caption` bold, monospaced digits | `AgentNotifications.swift:24-25` |
| Notifications popover | title `.headline`; row first line `.callout` bold; second `.callout` 2 lines | `AgentNotifications.swift:35, 56-57` |
| Zoom percent | default toolbar text, monospaced digits | `ReaderZoomControls.swift:19-20` |
| Sheet titles | `.title2` bold (archive: `.title2` regular) | `ProjectSheets.swift:14`, `ProjectActions.swift:62`, `SpecificationArchive.swift:11` |
| Settings section title | `.title3` semibold | `ProviderSettingsView.swift:108` |
| Discussion heading | `.headline` | `DiscussionNavigator.swift:23` |
| Discussion row title / status | default 1 line / `.caption` secondary 1 line | `DiscussionNavigator.swift:216-221` |
| Rail row / list counters | `.caption`, `.caption2` | `ReaderDiscussionRail.swift:175, 169` |
| Empty-state / callouts | `.callout`; empty state titles use system `ContentUnavailableView` (large title weight, see screenshot "No Messages Yet" about 22pt bold, grey) | various |
| Monospaced detail (store refusal) | `.callout.monospaced()` | `StoreRefusalView.swift:20` |
| Info popover text | `.callout`, 280 wide | `InfoHelp.swift:28-33` |
| Git footer | `.callout`; chevron system 9 semibold | `RepositoryControls.swift:28-34` |

### 5.2 Sizes, spacing, radii, separators

| Token | Value | Where |
|---|---|---|
| Notice padding / radius / border | 10 / 6 / 1 (24 % or 65 % opacity) | `InlineNotice.swift:62-67` |
| Banner padding | 12 | `InlineNotice.swift:106, 135` |
| Banner max height | 150 | `InlineNotice.swift:96` |
| Sheet padding | 20 (width 440 rename, 520 add project) | sheets |
| Sheet VStack spacing | 16 | sheets |
| Sidebar header paddings | horizontal 16, top 10, bottom 4, item spacing 6 | `WorkbenchView.swift:236, 278-280` |
| Sidebar icon buttons | 24 x 24 (row menus 28 x 24) | `WorkbenchView.swift:267, 273`; `CatalogTreeRow.swift:37-42` |
| Sidebar search paddings | horizontal 16, vertical 8, item spacing 8 | `CatalogSearch.swift:11, 29-30` |
| Sidebar rows | 28 / 40 high | `CatalogTreeView.swift:135-142` |
| Git footer row | padding 8 x 8 inside, outer 8 x 4, hover fill `primary` 6 %, radius 5, top Divider | `RepositoryControls.swift:35-45` |
| Rail overview strip | 28 wide, `.regularMaterial` radius 8, 8 % border | `ReaderDiscussionRail.swift:166-168` |
| Rail thread list | 220 wide, `.regularMaterial`, radius 12 when floating (0 docked), 12 % border, shadow black 10 % radius 8 y 3 | `ReaderDiscussionRail.swift:221-228` |
| Rail row | padding 8, radius 7, selected fill accent 14 % | `ReaderDiscussionRail.swift:253-263` |
| Rail list buttons | pin button 24 x 24; toggle 28 x 28; filter menu small, width 100 | `ReaderDiscussionRail.swift:150-195` |
| Discussion row | vertical pad 3, radius 5, selected fill accent 16 %; unread dot 8 blue; spinner 16 | `DiscussionNavigator.swift:211-243` |
| Rail row unread dot | 6, accent | `ReaderDiscussionRail.swift:244` |
| Navigator paddings | left 12, right 16 | `DiscussionNavigator.swift:90, 109` |
| Settings | 720 x 480; left nav 175 wide (padding 12, rows padding 10/9, radius 7, selected accent 14 %, background secondary 5 %), content padding 24 | `ProviderSettingsView.swift:88-143` |
| Appearance previews | height 88, inner radius 8, outer ring radius 12, ring 2 accent (selected) or 1 secondary 25 %; grid spacing 16; label `.callout` with checkmark.circle.fill / circle | `AppearancePreference.swift:58-110` |
| Separators | Divider (1pt) under Git footer top, rail docked leading edge, thread list header | various |
| Bar surfaces | `Material.bar` for recovery list and changed-on-disk bar; window background colour for banners and docked rail | `RecoveryBlockerViews.swift:25`, `DocumentViews.swift:202` |

Control sizes: toolbar controls regular; recovery buttons `.controlSize(.small)` bordered; discussion New/Resolve all `.small`, bordered (default), `fixedSize`; spinners `.small` (16pt frame in rows); `.mini` spinner in queue rows (`EditingActivity.swift:813`); root-settings buttons `.small`.

Colour tokens used in the shell (semantic, to be remapped in CSS): primary/secondary/tertiary label, accent colour, window background, `Color.primary` at 3.5 %, 6 %, 8 %, 12 % opacity as hairlines/hover fills, orange (warning badge, local-changes dot), blue 8pt (unread dot in navigator), accent (unread in rail).

---

## 6. States and motion

| State | Behaviour | Source |
|---|---|---|
| Selection (sidebar) | Native source-list highlight; selection driven by model; non-selectable: section rows, notices | `CatalogTreeView.swift:124-132` |
| Selection (lists) | Discussion rows accent 16 %, rail rows accent 14 %, settings nav accent 14 %, rounded 5-7 | see 5.2 |
| Hover | Git footer: text secondary to primary, fill primary 6 %; info popover opens on hover; every icon button has tooltip via `.help`; sidebar "..." menus always visible (reserved space) | `RepositoryControls.swift:15-40`, `InfoHelp.swift:19` |
| Toggle emphasis | Discussions button tinted accent when active; Activity button shows pressed/selected while popover open; pin icon accent + `pin.fill` when docked | `WorkbenchView.swift:63` |
| Focus | Search field auto-focuses on show; sheets focus first field; Return/Esc map to default/cancel; focus returns by native defaults | `CatalogSearch.swift:18, 33-35`, sheets |
| Empty states | `ContentUnavailableView` style: big grey symbol, bold title, secondary description, optional prominent/bordered buttons. Cases: No Projects / No Matches; Projects unavailable; Choose a Document (`doc.text.magnifyingglass`, "Select a supported file to read its saved content."); No Supported Documents; Document unavailable; Peer Spec can't preview this file (`doc`, with "Open in browser/native app" prominent); Archived Specification (`archivebox`, View Discussions / Locate... / Review Specification Locations...); No discussions; Choose a discussion; No Messages Yet; No Notifications ("Completed agent answers and suggestions appear here."); No Archived Specifications; Automatic discovery is off (`pause.circle` row) | `WorkbenchView.swift`, `DocumentViews.swift`, `AgentNotifications.swift`, `DiscussionNavigator.swift`, `SpecificationArchive.swift` |
| Loading | Centred system progress with text: "Loading projects...", "Loading files...", "Loading document..."; in-row small spinner for closing project ("Closing <name>" a11y label), running agent ("Codex is working"), recovery action; sheet footer "Scanning project..."; settings "Saving...", then "Settings saved" with `checkmark.circle.fill` | `WorkbenchView.swift:189`, `DocumentViews.swift:137-146`, `CatalogTreeRow.swift:22`, `ProviderSettingsView.swift:150-160` |
| Progress style | Only indeterminate spinners; no determinate bars in the shell | n/a |
| Transient notices | Banners persist until dismissed; no auto-dismiss, no toast, no sound | `InlineNotice.swift` |
| Disabled | Controls disabled (not hidden) when the action is temporarily unavailable (zoom, outline, discussions, mode picker); items are hidden when the object does not exist (Activity, external open, bell) | toolbar table |
| Drafts and position | Reading positions and drafts persist per document/mode/zoom through navigation (`readingPosition(for:mode:)`); view recreated by `.id(key)` per document | `DocumentViews.swift:298-302, 430` |

### Motion table

| Motion | Duration / curve | Reduce Motion | Source |
|---|---|---|---|
| Navigator slide in/out | 0.22 s easeInOut, move from trailing | animation removed; opacity transition | `DocumentViews.swift:23, 45` |
| Rail show/hide, dock/float | 0.18 s easeInOut (list and strip), card selection 0.18 s easeOut; move from trailing + opacity | animation nil; opacity only | `ReaderDiscussionRail.swift:80-81, 133-136` |
| Inline discussion tab strip scroll | 0.18 s easeInOut | nil | `DocumentViews.swift:636` |
| Sidebar expand/collapse | 0.12 s (AppKit group), implicit animation | 0 s, no implicit animation | `CatalogTreeView.swift:187-200` |
| Reader content and layout changes | Explicitly un-animated (`transaction animation = nil`) so WebKit lays out once at final width | n/a | `DocumentViews.swift:22, 36, 398` |

Everything else uses system default animation. The web port should read `prefers-reduced-motion` and swap slides for fades/instant, matching this table.

---

## 7. Accessibility and keyboard navigation

### 7.1 Patterns

| Pattern | Detail | Source |
|---|---|---|
| Stable identifiers | Every key control has an identifier (kebab-case): `toggle-discussions`, `agent-notifications`, `agent-activity`, `open-file-externally`, `reader-mode`, `reader-zoom`, `toggle-outline`, `workbench-title`, `projects-actions`, `add-project`, `activate-catalog-search`, `catalog-search`, `clear-catalog-search`, `catalog-tree`, `dismiss-workbench-error`, `workbench-error-banner`, `fresh-start-notice`, `project-overview`, `document-outline`, `recovery-<action>-<id>`, `store-refusal*`, `toggle-inline-chat-rail`, `dock-inline-chat-rail`, `inline-chat-row-<id>`, `appearance-<choice>` | grep `accessibilityIdentifier` |
| Labels | Icon-only buttons always have an explicit a11y label equal to the tooltip ("Dismiss", "Open Folder", "Project actions", "Clear and close search", "Actions for <name>"); the window title breadcrumb is one element reading "Peer Spec, repo, spec, doc" | e.g. `WorkbenchView.swift:161-164` |
| Values / traits | Discussions toggle exposes value Shown/Hidden; appearance cards expose label + "Selected"/"Not selected" + isSelected; rail pin exposes value Docked/Floating | `WorkbenchView.swift:62`, `AppearancePreference.swift:79-82` |
| Hints | Search button hint "Reveals and focuses catalog search" | `CatalogSearch.swift:54` |
| Severity by icon and text | Notices are announced with severity word, not colour; icon hidden from AX | `InlineNotice.swift:50, 70` |
| Increase contrast | Notice border opacity 24 % to 65 % | `InlineNotice.swift:67` |
| Custom actions | Rail rows: "Show in document" action in addition to press | `ReaderDiscussionRail.swift:272` |
| Combined rows | Discussion and rail rows are single AX elements whose label concatenates title, status, queue position, "Codex is working", "Unread" | `DiscussionNavigator.swift:245`, `ReaderDiscussionRail.swift:273-290` |
| Badges | Warning/recovery and unread indicators carry labels ("Needs recovery", "Unread", "Locked worktree", "Local changes") | various |
| Native close | `NativeCloseButton` sets AX label and tooltip to the panel's label | `NativeCloseButton.swift:13-16` |
| Selectable text | All text selectable, including notices and error paths | `WorkbenchView.swift:23`, `InlineNotice.swift:77` |

### 7.2 Keyboard navigation

- Sidebar tree: arrow keys navigate, Left/Right expand/collapse (native outline), Return activates (`CatalogTreeView.swift:201-207`), Cmd+F focuses catalog search when the tree has focus (`CatalogTreeView.swift:179-183`).
- Tab order is the native key-view loop; sheets focus the first input (`@FocusState`); `defaultAction` = Return, `cancelAction` = Esc.
- Escape stack: see section 3.
- Info popovers are keyboard activatable (button) in addition to hover.
- Cmd+1 / Cmd+2 switch Read/Source; Cmd +/-/0 zoom; Cmd+Opt+L outline; Cmd+Opt+F search catalog; Ctrl+F finds in discussion; Cmd+F finds in the focused region; Cmd+G / Shift+Cmd+G next/previous match; Cmd+R refresh project; Cmd+N/O/Shift+O file actions.
- Tab/arrow completion fields: location completion supports Tab, Shift-Tab, arrow keys, Return, Esc (`ProjectSheets.swift:77`, `LocationCompletionField.swift`).
- Multi-line composer: Return sends, Shift+Return newline, Esc dismisses discussion (`ConversationViews.swift:408-418`).

---

## 8. Icon inventory (SF Symbols used in shell scope)

Phosphor names use the kebab-case of the web package (`@phosphor-icons/react`, e.g. `ChatsCircle` = `chats-circle`); prefer weight `regular` (or `light`). Lucide names are the kebab-case names. Names are best matches by meaning; confirm each exists in the pinned package version when importing (a few Lucide names were renamed across releases, e.g. `circle-alert`, `triangle-alert`, `circle-check`, `circle-x`, `square-arrow-out-up-right`, `panel-right`, `scan-text`). "fill" = use the Phosphor `fill` weight or filled Lucide variant by CSS fill.

| SF Symbol | Where | Meaning | Phosphor | Lucide |
|---|---|---|---|---|
| `bubble.left.and.bubble.right` | Discussions toggle; empty states; settings "Inline chat" | Discussions | `chats-circle` | `messages-square` |
| `bell` / `bell.badge.fill` | Notifications | Inbox; unread | `bell` / `bell-ringing` (fill) | `bell` / `bell-dot` |
| `list.bullet.rectangle` | Activity; empty queue | Agent activity queue | `list-bullets` | `list-checks` or `list` |
| `arrow.up.forward.app` | Open externally; "Open in window" | Open in external app | `arrow-square-out` | `square-arrow-out-up-right` |
| `minus.magnifyingglass` | Zoom out | Zoom out | `magnifying-glass-minus` | `zoom-out` |
| `plus.magnifyingglass` | Zoom in | Zoom in | `magnifying-glass-plus` | `zoom-in` |
| `list.bullet.indent` | Outline toggle | Document outline | `list-bullets` or `text-indent` | `list-tree` |
| `text.bubble` | Discuss selection; rail collapsed toggle | Start discussion on selection | `chat-text` | `message-square-text` |
| `sidebar.right` | Rail expanded toggle | Collapse right panel | `sidebar-simple` (mirror if needed) | `panel-right` |
| `pin` / `pin.fill` | Dock rail | Pin / docked | `push-pin` / `push-pin` (fill) | `pin` / `pin` (fill) |
| `magnifyingglass` | Catalog search | Search | `magnifying-glass` | `search` |
| `xmark` | Dismiss banner, close settings | Close | `x` | `x` |
| `xmark.circle.fill` | Clear search | Clear field | `x-circle` (fill) | `circle-x` |
| `ellipsis` | Row/menu actions | More | `dots-three` | `ellipsis` |
| `plus` | Add project; add location | Add | `plus` | `plus` |
| `minus.circle` | Remove location | Remove | `minus-circle` | `circle-minus` |
| `chevron.right` | Breadcrumb separator; list disclosure; Git footer | Next / disclosure | `caret-right` | `chevron-right` |
| `chevron.up.chevron.down` | Branch picker | Select | `caret-up-down` | `chevrons-up-down` |
| `chevron.left` (rail tabs) | Tab strip scroll | Previous | `caret-left` | `chevron-left` |
| `folder` | Project row; breadcrumb; empty state | Project folder | `folder` | `folder` |
| `folder.badge.plus` | Add-folder row | Add folder | `folder-plus` | `folder-plus` |
| `doc` | Breadcrumb spec; unsupported preview | Generic file | `file` | `file` |
| `doc.text` | Specification row; breadcrumb document | Text document | `file-text` | `file-text` |
| `doc.richtext` | Markdown file row | Markdown | `file-text` (or `markdown-logo`) | `file-text` |
| `photo` | Image file row | Image | `image` | `image` |
| `photo.badge.exclamationmark` | Image failure | Broken image | `image-broken` | `image-off` |
| `questionmark.square.dashed` | Unsupported file row | Unknown type | `file-dashed` | `file-question` |
| `curlybraces` | Source text row | Source code | `brackets-curly` | `braces` |
| `doc.badge.ellipsis` | Unavailable specification | Missing/archived file | `file-dashed` | `file-clock` |
| `doc.text.magnifyingglass` | Choose a document | Pick a document | `file-search` | `file-search` |
| `archivebox` | Archive, archived spec | Archive | `archive` | `archive` |
| `pause.circle` | Discovery off | Paused | `pause-circle` | `circle-pause` |
| `exclamationmark.circle.fill` | Error notice | Error | `warning-circle` (fill) | `circle-alert` |
| `exclamationmark.triangle(.fill)` | Warning notice; recovery badge; failure empty states | Warning | `warning` | `triangle-alert` |
| `info.circle(.fill)` | Info notice; info help; note rows | Information | `info` | `info` |
| `exclamationmark.circle` | Queue blocked | Blocked | `warning-circle` | `circle-alert` |
| `lock` | Store in use; locked worktree | Locked | `lock` | `lock` |
| `externaldrive.badge.exclamationmark` | Data folder incompatibility | Storage problem | `hard-drives` | `hard-drive` |
| `desktopcomputer` | System appearance note | Follow system | `desktop` | `monitor` |
| `checkmark.circle(.fill)` / `circle` | Appearance card, settings saved, Resolve all, Git clean | Selected / done | `check-circle` / `circle` | `circle-check` / `circle` |
| `checkmark` | Selected branch | Selected | `check` | `check` |
| `circle.fill` | Notification unread dot; local changes | Unread / dirty | `circle` (fill) | `circle` (fill) |
| `square.and.pencil` | New global discussion | New | `note-pencil` | `square-pen` |
| `arrow.triangle.branch` | Git browser, worktrees | Branch | `git-branch` | `git-branch` |
| `arrow.clockwise` | Git refresh | Refresh | `arrow-clockwise` | `refresh-cw` |
| `arrow.down` | Fetch branches; move later | Down | `arrow-down` | `arrow-down` |
| `arrow.up` | Move earlier | Up | `arrow-up` | `arrow-up` |
| `network` | Remote branch | Remote | `globe` | `globe` |
| `play.fill` / `pause.fill` | Queue resume / pause | Play / pause | `play` / `pause` | `play` / `pause` |
| `clock` | Pending mode | Waiting | `clock` | `clock` |
| `arrow.triangle.2.circlepath` | Worker context | Reset context | `arrows-clockwise` | `refresh-cw` |
| `trash` | Delete discussion | Delete | `trash` | `trash-2` |
| `doc.on.doc` | Copy discussion | Copy | `copy` | `copy` |
| `chevron.left.forwardslash.chevron.right` | Show message source | Code | `code` | `code` |
| `arrow.uturn.backward` | Reopen discussion | Undo resolve | `arrow-u-up-left` | `undo-2` |
| `pencil` | Rename discussion | Edit | `pencil-simple` | `pencil` |
| `link` / `link.badge.plus` | Attached / unattached anchor | Link | `link` / `link-simple-break` | `link` / `link-2-off` |
| `scope` | Reveal source | Locate | `crosshair` | `crosshair` |
| `text.viewfinder` | Show in document | Locate text | `text-aa` or `crosshair-simple` | `scan-text` |
| `arrow.left.to.line` | First messages | Jump to start | `skip-back` | `arrow-left-to-line` |
| `bubble.left` | No messages yet | Message | `chat-circle` | `message-square` |
| `plus` (rail) | New discussion on block | Add | `plus` | `plus` |
| Settings sections | `paintpalette`, `bubble.left.and.bubble.right`, `puzzlepiece.extension`, `text.alignleft`, `wand.and.stars`, `wrench.and.screwdriver`, `ladybug`, `pencil.and.outline`, `internaldrive` | Settings nav | `palette`, `chats-circle`, `puzzle-piece`, `text-align-left`, `magic-wand`, `wrench`, `bug`, `pencil-line`, `hard-drive` | `palette`, `messages-square`, `puzzle`, `align-left`, `wand-sparkles`, `wrench`, `bug`, `pencil-line`, `hard-drive` |
| `rectangle.dashed`-style window icon in Activity header (screenshot only; system) | n/a | n/a | n/a | n/a |

Sizes: toolbar and header icons render at the system toolbar size (about 15-16pt, regular weight); in-row glyphs about 12-14pt; empty-state symbols about 28-48pt in secondary/tertiary grey. Recommend a 16px / 1.5 stroke default and 20px in toolbar.

---

## 9. UX improvement opportunities (suggestions, NOT current behaviour)

1. Toolbar grouping: ten trailing items compete for width; group into discussions/notifications/activity | open/mode | zoom/outline with visual separators and collapse zoom (and optionally Activity) into a "View" overflow before the system `>>` hides arbitrary items. Give mode picker a tooltip (currently none) and the percent button a clearer reset affordance.
2. Consistent label casing: File/Project menus use Title Case ("Add Specification...", "Close Project") while View uses sentence case ("Find next"); standardise on the sentence case the project rules already require, including sidebar menus ("Add Project...", "No Projects", "Open Specification...").
3. Settings: single global toggles with persistent confirmation text could use inline saved indicators per field rather than a bottom Save bar for some sections.
4. Notices: add a "Copy details" action (text is selectable but there is no one-click copy) and an expandable detail section for the second-line core message; keep the 150pt clamp but add a visible scroll hint. Consider a short auto-fade of information-severity banners (never errors).
5. Only one workbench alert at a time; a second failure silently replaces the first. Offer a count or a small history popover ("2 notices") so nothing is lost.
6. Recovery blockers on the project overview are easy to miss; mirror a count in the sidebar header or Git footer. Offer a "Show affected files" link in confirmations.
7. Discussions toggle replaces the reader entirely; consider keeping the reader visible (resizable side pane, like the outline) so users can read and discuss simultaneously on wide windows, and persist pane widths.
8. Right-side outline minimum of 340pt is wide for a table of contents; allow narrower (about 220) and auto-hide below a window width.
9. Sidebar: add inline "+" for specifications in a project row, keyboard shortcut hints in menu tooltips, an explicit visible filter chip when a search query is active, and hover-only row actions with a persistent focus/keyboard-reachable equivalent for touch/pen.
10. Empty states: add the relevant shortcut and a drag-and-drop hint for adding a folder; show a skeleton rather than centred spinner text for loading.
11. Accessibility for the web port: provide a visible focus ring on every custom control, `aria-live="polite"` for banners (assertive for errors), `role="alert"` only for the top error, and honour `prefers-contrast` (65 % border), `prefers-reduced-motion` and forced-colors.
12. Tooltips: several icon buttons have tooltips only (no visible label); on the web, pair tooltips with `aria-label` and delay (about 500 ms) and show shortcuts consistently using the platform glyphs (Cmd on macOS, Ctrl elsewhere).
13. Breadcrumb: make segments clickable (select project / specification) and copyable; currently it is display-only.
14. Quit confirmation wording and button labels are good; add the count summary to the title ("3 sessions are still working") for scannability.
