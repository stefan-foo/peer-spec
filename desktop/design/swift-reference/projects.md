# Projects feature: UI/UX reconstruction reference (native macOS app)

Purpose: let a React/Tauri build match the Swift app. All paths are relative to `macOS/PeerSpecApp/`. Citations are `file:line` in the current working tree. Values that SwiftUI/AppKit supply by default (not in source) are marked **(system)** and are approximations to reproduce with CSS tokens. Behaviour owned by the Rust core (sorting, filtering, archive membership) is marked **(core)**.

Sources read: `Features/Projects/*`, `App/PeerSpecApp.swift`, `App/PeerSpecCommands.swift`, `App/WorkbenchViewModel.swift` (project parts), `App/InlineNotice.swift`, `Features/Review/RecoveryBlockerViews.swift`, `Features/Agent/InfoHelp.swift`, `docs/features/projects-and-catalog.md`, and the SPEC-001 evidence screenshots. The full-window reference showed the sidebar (header "Projects" with search, ellipsis, plus; group row "Opened specifications"; an expanded spec with one selected document row). No project-specific screenshots exist, so sizes come from code.

## 1. Window and sidebar frame

| Item | Value | Source |
|---|---|---|
| Window | single `Window("Peer Spec")`, default 1280x820, min 900x600, unified toolbar with title hidden | `App/PeerSpecApp.swift:133,142,143,157` |
| Layout | `NavigationSplitView`: sidebar (catalog) + detail (reader, discussions) | `Features/Projects/WorkbenchView.swift:14-20` |
| Sidebar width | min 250, ideal 310, max 440 (pt), user-resizable, collapsible by the system toggle | `WorkbenchView.swift:16` |
| Banners above split view | `WorkbenchFailureBanner`, `FreshStartArchiveBanner` (full width, above sidebar and detail) | `WorkbenchView.swift:9-10` |
| Store refused | replaces the split view with `StoreRefusalView` (centered, max width 520) | `WorkbenchView.swift:11-12`, `StoreRefusalView.swift:14-46` |
| Text selection | enabled app-wide | `WorkbenchView.swift:23` |
| Sidebar material | `.sourceList` outline style (translucent sidebar vibrancy **(system)**); in the screenshot: light grey sidebar, selected row is a rounded grey (inactive) or accent-tinted (active) fill, ~5pt radius | `CatalogTreeView.swift:16` |

Sidebar vertical stack (`WorkbenchView.swift:182-228`), top to bottom:

1. Header row (title "Projects" + 3 icon controls).
2. Search field row (only while search is active).
3. Content area (fills): loading / error / empty / tree.
4. Git control footer (only when a project is selected and a Git snapshot is loading, loaded or failed).

## 2. Sidebar header

`CatalogSidebarHeader` (`WorkbenchView.swift:232-282`). `HStack(spacing: 6)`, padding: horizontal = SwiftUI default (~16pt), top 10, bottom 4 (`:278-280`).

| Element | Spec | Source |
|---|---|---|
| Title "Projects" | `.callout` (about 12pt **(system)**), `.secondary` colour, left-aligned, takes remaining width. Not bold, not uppercase | `:237-240` |
| Search button | SF `magnifyingglass`, borderless button, frame 24x24, tooltip "Search projects and specifications", a11y hint "Reveals and focuses catalog search", id `activate-catalog-search` | `CatalogSearch.swift:44-52` |
| Actions menu | SF `ellipsis`, `.borderlessButton` menu style, indicator hidden, 24x24, tooltip/a11y "Project actions", id `projects-actions` | `WorkbenchView.swift:264-270` |
| Add button | SF `plus`, borderless, 24x24, tooltip "Open Folder…", a11y "Open Folder", id `add-project` | `:271-276` |

Header actions menu items in order (`WorkbenchView.swift:242-263`):

| Group | Item | Enabled when |
|---|---|---|
| 1 | Submenu "Sort projects" (inline picker, checkmark on current): Last update time / Last activity / Manual order | preferences loaded and not saving |
| 1 | Submenu "Sort specifications" (inline picker): Last update time / Last activity / Alphabetical — ascending / Alphabetical — descending | same |
| divider | | |
| 2 | Specification Archive… | always |
| divider | | |
| 3 | Open Specification… (folder panel) | always |
| 3 | Add Specification… | `canStartCreation` |
| divider (only if a project is selected) | | |
| 4 | Rename… ; Close Project | project selected |
| divider (only if a project or a spec of a project is selected) | | |
| 5 | Refresh Project | as above |

Sort menu definitions: `CatalogSortMenus.swift:74-90` (labels `:30-34`, `:64-69`). Menus use `Picker` with `.inline` style so the system draws a checkmark (`:77,83`). Persisted in `presentation.json` as `last_update | last_activity | manual` and `last_update | last_activity | alphabetical_ascending | alphabetical_descending` (`CatalogSortMenus.swift:10-14,44-49`). Sort controls are menu items inside the ellipsis menu, not standalone segmented/popup controls; no `.small/.mini` control sizes are used in the sidebar header (icon size comes from the 24x24 frames). `.controlSize(.small)` appears only in sheets (spinner, "Add location", "remove location" buttons).

## 3. Search

| Item | Spec | Source |
|---|---|---|
| Trigger | magnifier button; menu command "Search projects and specifications" (Cmd-Option-F); Find (Cmd-F) when the sidebar outline has focus | `CatalogSearch.swift:44`, `PeerSpecCommands.swift:79-81`, `CatalogTreeView.swift:27,238-243` |
| Field | `TextField` placeholder "Search projects and specifications", `.roundedBorder`, auto-focused on appear and on each re-activation; padding horizontal 16 (default), vertical 8; row `HStack(spacing: 8)` | `CatalogSearch.swift:12-33` |
| Clear/close | SF `xmark.circle.fill` borderless button, tooltip/a11y "Clear and close search", id `clear-catalog-search`; clears the query and hides the row | `:22-30`, `WorkbenchViewModel.swift:724-727` |
| Escape | `onExitCommand` while visible closes and clears search | `CatalogSearch.swift:41-44` |
| Scope | all projects and specifications, no scope selector; keeps parent context; never changes open document or draft | `docs/features/projects-and-catalog.md` |
| Query handling | every keystroke sets `query` and schedules a catalog view refresh (core filters) **(core)**; while the query is non-blank all projects are force-expanded and cannot be collapsed, and the five-spec limit is lifted | `WorkbenchViewModel.swift:712-715`, `CatalogTreeView.swift:89,134,319-324` |
| Drag disabled | manual reorder is disabled while a query exists | `CatalogTreeView.swift:169,193` |

## 4. Tree structure

Implemented as a native `NSOutlineView` (`.sourceList`, no header, single column, empty selection allowed, single selection) hosting SwiftUI rows (`CatalogTreeView.swift:10-37`). Accessibility label of the tree: "Projects and specifications", id `catalog-tree` (`:25-26`).

```
Project A                [badges] [...]        (folder)       <- disclosure chevron at left
    spec 1                       [!][...]      (doc.text) + relative-path caption
      README.md                                 (document rows only under the SELECTED spec)
      design.md  + path caption
    spec 2 ...
    (after 5 specs) "Show more" / "Show less" link row
    (i) project warning notice row(s)
Project B
Opened specifications            <- group row, only when standalone specs exist, always expanded, not collapsible
    spec ...
```

Order in code (`CatalogTreeView.swift:305-334`): projects first (core sort order), then the "Opened specifications" section appended last. Project children: specifications (limited to the first five plus the selected one unless expanded or searching), Show more/less row, then one notice row per project warning.

### Row types

| Row | Content | Height | Selectable | Expandable | Source |
|---|---|---|---|---|---|
| Section ("Opened specifications") | text, `.caption` bold, `.secondary`; group-row styling by the outline | 28 | no | forced expanded, cannot collapse | `CatalogTreeRow.swift:11-12`, `CatalogTreeView.swift:87,118-122,133` |
| Project | `HStack(spacing: 6)`: `Label(label, "folder")` (1 line), spacer(min 4), [recovery badge], [worktree badge], [spinner while closing], `...` menu | 28 | yes | yes | `CatalogTreeRow.swift:13-26`, `CatalogTreeView.swift:138-145` |
| Specification | `HStack(spacing: 6)`: icon + title (+ caption relative path line), spacer(min 4), [recovery badge], `...` menu | 28 if relative path is empty, else 40 | yes | yes, children are documents shown only when this spec is selected | `CatalogTreeRow.swift:27-52,107-130`, `CatalogTreeView.swift:141,307-317` |
| Document | icon + title (+ caption relative path when title differs from path) | 28, or 40 when title differs from path | yes | no | `CatalogTreeRow.swift:53,75-105`, `CatalogTreeView.swift:142` |
| Notice | `Label(message, "info.circle")`, `.caption`, `.secondary`, 1 line, tooltip = full message. Used for "Loading files…", "No supported files", document failure text, project warnings | 28 | no | no | `CatalogTreeRow.swift:65-67`, `CatalogTreeView.swift:310-312,326-328` |
| Show more / Show less | plain button text in accent colour; ids `show-more-specifications-<id>` / `show-less-specifications-<id>`; selecting the row (click/Return) also toggles | 28 | acts on select, not a catalog selection | no | `CatalogTreeRow.swift:55-64`, `CatalogTreeView.swift:124-129,157-166` |

All row content is `frame(maxWidth: .infinity, maxHeight: .infinity, alignment: .leading)` (`CatalogTreeRow.swift:70`). Indentation and disclosure geometry are outline defaults **(system)**: about 14pt per level, small chevron at the leading edge, ~5pt row radius, ~10pt horizontal inset.

### Row details

**Project row**
- Icon `folder`; name is the editable project label, body font **(system, 13pt)**, primary colour. No secondary text and no date or path in the row (path appears in the Git footer tooltip).
- Badges, left to right (`CatalogTreeRow.swift:17-24`):
  1. Recovery: `exclamationmark.triangle.fill`, orange, tooltip "Needs recovery. Select it to review the options.", a11y "Needs recovery", id `recovery-blocker-badge` (`RecoveryBlockerViews.swift:85-98`). Only when blockers exist for the scope.
  2. Worktree location: 20x20 hit area, `.caption2` secondary, rotated 90 degrees. Main worktree: SF `arrow.triangle.branch`; linked worktree: custom 12x12 vector of two diverging right-pointing arrows, stroke 1.2, round caps. Tooltip: "Main worktree | Linked worktree · <branch | Detached at <7-char sha> | No commits>" then the root path; id `worktree-location-<id>`; image trait (`RepositoryControls.swift:569-624`). Shown when a Git snapshot is cached.
  3. Small `ProgressView`, a11y "Closing <label>", while removal is in flight.
  4. `...` menu: SF `ellipsis`, 12pt semibold, secondary, 28x24 frame, borderless menu without indicator, tooltip/a11y "Actions for <label>", id `project-actions-<id>` (`ProjectActions.swift:4-24`). Always visible (not hover-only).

**Specification row**
- Icon: `doc.text` when available (primary colour); `doc.badge.ellipsis` secondary colour when unavailable (`CatalogTreeRow.swift:122`).
- Title body; second line relative path, `.caption`, secondary, 1 line, VStack spacing 1 (`:111-120`).
- Tooltip: full path; unavailable: "Unavailable: <path>" (`:125`). A11y label: title, or "<title>, unavailable" (`:126-128`).
- Trailing: recovery badge, `...` menu (28x24, id `specification-actions-<id>`, tooltip/a11y "Actions for <title>") with the single item "Rename…" (`CatalogTreeRow.swift:34-52`). Right-click repeats "Rename…".
- The tree normally lists available specs; retained-unavailable rows use the `doc.badge.ellipsis` icon; the archive itself is a sheet (section 8). Membership is decided by the core **(core)**.

**Document row**
- Icons by kind (secondary colour): markdown `doc.richtext`, image `photo`, unsupported `questionmark.square.dashed`, source text `curlybraces` (`CatalogTreeRow.swift:96-102`).
- Tooltip "<relative path> · <formatted file size>" (`:98`).

### Selection, hover, focus

| State | Behaviour | Source |
|---|---|---|
| Selection | Single. Project, specification and document rows are selectable; selection mirrors `model.selection` (programmatic select and clear handled in `update`). Section and notice rows are not selectable | `CatalogTreeView.swift:76-82,124-129` |
| Activate | click or Return/Enter (key codes 36/76, no modifiers) calls `model.select(...)`; other keys use native outline navigation (arrows, type-select) | `:157-166,259-265` |
| Hover | no custom hover on tree rows (system only). Custom hover exists on the Git footer (section 7) | |
| Focus | native sidebar selection tint: accent when outline is first responder, grey otherwise **(system)** | |
| Expansion persistence | `expandedProjectIDs`, `expandedSpecificationIDs` in the model, restored after each reload; adding a project expands and selects it | `CatalogTreeView.swift:84-100`, `WorkbenchViewModel.swift:1051-1053` |
| Expand/collapse animation | 0.12 s; 0 when Reduce Motion is on | `CatalogTreeView.swift:245-258` |

## 5. Context menus and row menus

Project row: right-click and `...` share `ProjectRowActions` (`ProjectActions.swift:28-47`). All items are disabled while that project is closing or a Git operation is running (`:46`).

| Order | Item | Notes |
|---|---|---|
| 1 | Rename… | opens Rename Project sheet; id `rename-project-<id>` |
| 2 | Close Project | async; id `remove-project-<id>` |
| divider | | |
| 3 | Add Specification… | disabled when the project has no discovery roots |
| 4 | Specification Locations… (label becomes "Configure Specification Locations…" when no roots) | opens roots sheet |
| 5 | Git branches and worktrees… (icon `arrow.triangle.branch`) | opens Git browser sheet |
| 6 | Visible specifications… | opens visibility sheet |
| 7 | Refresh | rescans that project |

Specification row: "Rename…" only. Document, section, notice rows: no menu.

Close Project flow (`WorkbenchViewModel.swift:953-1019`): no confirmation dialog. It is refused with an alert when a project/spec form is open ("Project is in use"), when Codex is running ("Codex is still working"), or when a discussion has unsaved work ("Project has unsaved work"). On success the selection is cleared if it was inside the project and the row disappears; source and history are preserved and Add Project later reopens the same verified folder (`docs/features/projects-and-catalog.md`).

## 6. Toolbar, menus, shortcuts owned by this feature

The window toolbar (`WorkbenchView.swift:46-98`) is mostly reader and discussion controls. The Projects feature owns only the title breadcrumb:

| Item | Spec | Source |
|---|---|---|
| Breadcrumb (placement `.navigation`) | "Peer Spec" (`.headline`, fixed size), then a `Divider` 14pt tall with 2pt horizontal padding, then `folder` (tertiary) + project label (secondary, middle truncation), `chevron.right` (caption2 semibold, tertiary), `doc` + spec title, `chevron.right`, `doc.text` + document title (medium weight, layout priority 1). Whole row `.subheadline`, HStack spacing 7. A11y label "Peer Spec, <project>, <spec>, <doc>", same tooltip, id `workbench-title`. Segments appear only when selected | `WorkbenchView.swift:103-175` |

Menu bar and shortcuts (`App/PeerSpecCommands.swift`):

| Command | Shortcut | Line |
|---|---|---|
| File: Add Specification… | Cmd-N | 57-59 |
| File: Open Specification… | Cmd-O | 60-62 |
| File: Open Folder… (add project) | Cmd-Shift-O | 64-66 |
| View: Search projects and specifications | Cmd-Option-F | 79-81 |
| View: Find… (catalog search when sidebar outline focused) | Cmd-F | 71-72 |
| View: Refresh Project | Cmd-R | 82-84 |
| Project menu: Rename… | Cmd-Shift-R | 108-112 |
| Project menu: Close Project | Cmd-Shift-Delete | 113-119 |
| Sheets: default / cancel | Return / Escape | per sheet |
| Outline | Up/Down move, Left/Right collapse/expand, Return activates | `CatalogTreeView.swift:259-265` |

Rename and Close are disabled without a selected project; Refresh is enabled for a project or a spec belonging to a project.

## 7. Sidebar footer: Git control

`RepositorySidebarControl` (`RepositoryControls.swift:4-48`), shown under the tree for the current project (`WorkbenchView.swift:222-225`).

- Structure: `Divider`, then a full-width plain button; outer padding 8h/4v, inner padding 8h/8v.
- Content `HStack(spacing: 8)`: location icon (16pt wide; `arrow.triangle.branch` or linked-arrows vector), title (1 line, middle truncation: branch name, "Detached · <7-sha>", "No commits", "Git…" while loading, "Git unavailable" on failure), spacer, orange 5x5 dot when local changes exist (a11y "Local changes"), `chevron.right` 9pt semibold.
- Typography `.callout`; secondary colour, primary on hover; hover background `primary` at 6% opacity, radius 5.
- Tooltip "Git branches and worktrees · <project label>" plus root path; a11y "Git branches and worktrees for <project>, <title>"; id `repository-control`.
- Click opens the Git browser sheet (600 wide). Related sheets: `RepositoryBrowserSheet` (`:51`), `WorktreeCheckoutSheet` (620 wide, `:303`), `SpecificationVisibilitySheet` (560 wide, `:528`). Their internals (segmented "view" picker, branch list, search field, fetch, delete worktree confirmation) are out of scope here beyond this entry point.

## 8. Sheets and dialogs (add, remove, configure flows)

Common traits: padding 20, `VStack(alignment: .leading, spacing: 16)`, title `.title2.bold()` (Archive: `.title2`), buttons right-aligned in an `HStack` after a `Spacer`; Cancel (Escape) then primary (`.borderedProminent`, Return). Dismissal disabled while the operation runs (`.interactiveDismissDisabled`). Errors use `InlineNotice` (icon + wrapped, selectable message; severities: `exclamationmark.circle.fill` muted red, `exclamationmark.triangle.fill` muted amber, `info.circle.fill` grey; `InlineNotice.swift:6-60`).

| Sheet | Size | Fields and controls | Behaviour | Source |
|---|---|---|---|---|
| Add Project | width 520 | Grouped `Form`: "Name" field (focused first); "Folder" field + `Choose…` (`.bordered`) opening an `NSOpenPanel` (title "Choose a Project Folder", prompt "Choose", folders only, single). Footer: `Add` (prominent, disabled when name or folder blank or scanning), `Cancel` (`.bordered`). While scanning: small spinner + "Scanning project…" (`.caption`, secondary) at footer left | Choosing a folder fills Name with the folder name only if Name is blank. Cancel during a scan stops the scan and keeps the form; otherwise closes. On success: project added, expanded, selected, form reset, sheet closed. Error shown above buttons, id `add-project-error`. Refused locations (network shares, iCloud/cloud-storage roots, non-writable folders, Retry for the latter) are explained (`docs/features/settings-and-storage.md`) | `ProjectSheets.swift:4-79`, `WorkbenchViewModel.swift:1021-1077` |
| Rename Project | width 440 | one "Name" `.roundedBorder` field (focused); Cancel, Rename (prominent; disabled when blank or busy) | edits the catalog label only; core rechecks the project version | `ProjectActions.swift:53-91` |
| Rename specification | width 440 | same, title "Rename specification" (sentence case) | name becomes manual and survives disk renames and restart | `ProjectActions.swift:93-130` |
| Specification locations | 540 x 390 | Title + info (i) popover; secondary description ("Automatic discovery is disabled for **P**. Add a relative location to enable it." or "Peer Spec searches these locations inside **P**. Existing catalog entries remain visible if a scan fails."); `List` (min height 180) of rows: tab-completing text field (placeholder "Relative location") + `minus.circle` bordered `.small` button (tooltip "Remove location", a11y "Remove <path>"); last list row `Label("Add location","plus")` bordered `.small`; Cancel/Save (Save disabled when any row blank or saving); spinner + "Scanning locations…" while saving | Tab completes a project-relative folder via the core (bounded, cancellable); ambiguous: first Tab completes shared prefix, second Tab opens choices (arrows, Return, Escape); Shift-Tab goes back. Info popover (280pt wide, `.callout`) opens on hover. Cancel during save stops the scan and keeps the draft. Default discovery directories: `.specs` and `specs` | `ProjectSheets.swift:70-166`, `LocationCompletionField.swift:6-26`, `Features/Agent/InfoHelp.swift:4-30` |
| Add Specification | 620 x 570 | Grouped form: Project popup (projects with roots only), Location popup (roots), Title field (focused), Name (folder) field; GroupBox "Destination Preview": spinner "Checking destination…", or Destination (selectable, right aligned) plus "Parent folders to create" (`folder.badge.plus` caption labels), or placeholder "Enter a name to preview the exact destination before creating the specification."; error notice; recovery blocker list; Cancel/Create | exclusive create action; plan produced by the core **(core)** | `ProjectSheets.swift:167-264` |
| Specification Archive | min 580, ideal 680, min height 360 | Title + `Done` (Escape); secondary paragraph ("These specifications are no longer available at their recorded folders. Saved discussions and captured history remain on this Mac. Source files are not restored automatically."); `List` of plain buttons: `archivebox`, title (primary) + path (`.caption`, secondary), spacer, `chevron.right` secondary, vertical padding 4, tooltip "Open retained history for <title>"; empty state `ContentUnavailableView("No Archived Specifications", archivebox)`; id `specification-archive` | click opens the retained record and closes the sheet; no restore or delete | `SpecificationArchive.swift:6-47` |
| Open Specification | `NSOpenPanel`, title "Open Specification", prompt "Open", folders only | adds a standalone spec under "Opened specifications" | `WorkbenchViewModel.swift:1079-1088` |
| Alerts | system alert: "Couldn’t move project", "Couldn’t remove project", "Project is in use", "Codex is still working", "Project has unsaved work" | | `WorkbenchViewModel.swift:687,963-1013` |

## 9. Empty, loading and error states (sidebar content area)

Centred in the remaining sidebar space (`WorkbenchView.swift:187-221`).

| State | Presentation |
|---|---|
| Loading, no data yet | `ProgressView("Loading projects…")` |
| Load failure, no data | `ContentUnavailableView`: icon `exclamationmark.triangle`, title "Projects unavailable", description `InlineNotice` with the error, action `Try again` |
| No projects and no standalone specs, no query | icon `folder`, title "No Projects", text "Add a project or open a specification to begin.", prominent button "Add Project…" |
| No results while searching | same layout, title "No Matches", text "No matching projects or specifications.", bordered button "Clear Search" |
| Specification with no documents | notice row: "Loading files…" / "No supported files" / failure text |
| Project warnings | notice rows under the project (info icon, caption) |

Store refusal screen (replaces the workbench): icon + title + explanation, optional monospaced centred detail, `Retry`, `Start fresh…` (confirmation: "The existing data folder is renamed to a dated archive beside it… Nothing is deleted. Your specification files are not affected."), `Quit Peer Spec` (`StoreRefusalView.swift:14-53`).

## 10. Drag and drop

| Aspect | Behaviour | Source |
|---|---|---|
| What drags | project rows only; payload = project id in custom pasteboard type `com.peerspec.project-order`; local move only | `CatalogTreeView.swift:23-24,168-174` |
| When enabled | sort = Manual order, no search query, preferences not currently saving | `:169,193` |
| Drop targets | root insertion gaps only, never nesting. On a project header: upper half inserts before, lower half after; inside an expanded project: after that project | `:192-211` |
| Indicator | native outline insertion line **(system)** | |
| Commit | `model.moveProject` asks the core for the new manual order and persists it in presentation preferences; survives restart; failure alert "Couldn’t move project" | `WorkbenchViewModel.swift:677-691` |
| Not supported | dragging specs/documents; dropping a folder to add a project | |

## 11. Settings related to projects

- No dedicated Projects pane in Settings. The Settings scene (`PeerSpecApp.swift:145-147`) lists panes Appearance, Inline chat, Capabilities, Prompts, Prompt refiner, Diagram repair, Diagnostics, Agent edits, Storage (`Features/Agent/ProviderSettingsView.swift:56-68`). Screenshot `editing-coordination/actual-agent-settings-light.png`: left list of icon + label rows (selected row rounded accent-tinted), right side grouped label/control rows with trailing `(i)` info buttons, titled "Peer Spec Settings".
- Project preferences (project sort, specification sort, manual order) live in `presentation.json` and are edited from the Projects header menu.
- Storage pane covers the data directory and refused locations; per-project settings live in sheets (Specification locations, Visible specifications, Rename).

## 12. Fonts, colours, spacing summary (tokens)

| Token | Value | Use |
|---|---|---|
| Sidebar title | callout, secondary | "Projects" header |
| Section header | caption bold, secondary | "Opened specifications" |
| Row primary | body (13pt), primary | project/spec/document title |
| Row secondary | caption (~10-11pt), secondary, 1 line | spec relative path, notices |
| Icon colour | primary for available spec, secondary for unavailable spec, document and notice icons | |
| Accent | system accent | selection, Show more/less, prominent buttons |
| Warning | orange | recovery badge, Git local-changes dot |
| Row heights | 28 single-line / 40 two-line | |
| Hit areas | 24x24 header icons, 28x24 row menu, 20x20 worktree badge | |
| Header padding | 16 horizontal, 10 top, 4 bottom | |
| Search row | padding 16h / 8v, gap 8 | |
| Sheets | padding 20; widths 440 / 520 / 540 / 560 / 600 / 620 | |
| Motion | outline expand/collapse 0.12 s, none under Reduce Motion | |

## 13. Accessibility inventory

- Tree: label "Projects and specifications", id `catalog-tree`; native arrow-key and Return handling; unavailable specs announced "<title>, unavailable"; row menus "Actions for <name>"; badges labelled ("Needs recovery", "Local changes", "<Main|Linked> worktree, <checkout>, <path>", "Closing <project>"); breadcrumb collapsed into one element; decorative chevrons hidden.
- Every icon control has both a tooltip (`.help`) and an a11y label; ids are kebab-case with entity ids (listed above).
- Info popovers are buttons labelled by title with the details as hint.

## 14. Icon inventory

Phosphor is MIT, Lucide is ISC. Pick one set; keep weight constant (Phosphor "regular", or "light" for dense rows; Lucide stroke ~1.75 to match SF at 13-16px).

| SF Symbol | Meaning / where | Phosphor | Lucide |
|---|---|---|---|
| `folder` | project row, breadcrumb, empty state | `Folder` | `folder` |
| `doc.text` | available specification, breadcrumb document | `FileText` | `file-text` |
| `doc` | breadcrumb specification | `File` | `file` |
| `doc.badge.ellipsis` | unavailable specification | `FileDashed` | `file-clock` |
| `doc.richtext` | markdown document | `FileMd` or `Article` | `file-text` |
| `photo` | image document | `Image` | `image` |
| `curlybraces` | source-text document | `BracketsCurly` | `braces` |
| `questionmark.square.dashed` | unsupported file | `FileDashed` | `file-question` |
| `magnifyingglass` | catalog search | `MagnifyingGlass` | `search` |
| `xmark.circle.fill` | clear and close search | `XCircle` (fill) | `circle-x` |
| `ellipsis` | project / row actions | `DotsThree` | `ellipsis` |
| `plus` | add project, add location | `Plus` | `plus` |
| `minus.circle` | remove location | `MinusCircle` | `circle-minus` |
| `info.circle` | notice rows, info popover | `Info` | `info` |
| `info.circle.fill` | information severity | `Info` (fill) | `info` |
| `exclamationmark.triangle(.fill)` | recovery badge, error state, warning | `Warning` | `triangle-alert` |
| `exclamationmark.circle.fill` | error severity | `WarningCircle` (fill) | `circle-alert` |
| `chevron.right` | breadcrumb separator, archive row, Git footer | `CaretRight` | `chevron-right` |
| outline disclosure triangle | expand/collapse (system) | `CaretRight` / `CaretDown` | `chevron-right` / `chevron-down` |
| `chevron.up.chevron.down` | branch picker | `CaretUpDown` | `chevrons-up-down` |
| `archivebox` | archive entries, empty archive | `Archive` | `archive` |
| `arrow.triangle.branch` | Git, main worktree | `GitBranch` | `git-branch` |
| custom diverging arrows | linked worktree | `GitFork` or `ArrowsSplit` | `git-fork` or `split` |
| `folder.badge.plus` | parent folder to be created | `FolderPlus` | `folder-plus` |
| `checkmark` | selected branch / picker checkmark | `Check` | `check` |
| `checkmark.circle` | clean repository | `CheckCircle` | `circle-check` |
| `circle.fill` (orange 5pt) | local changes dot | CSS dot | CSS dot |
| `lock` | locked worktree | `Lock` | `lock` |
| `arrow.down` | fetch branches | `ArrowDown` | `arrow-down` |
| `bubble.left.and.bubble.right` | Discussions toolbar toggle (adjacent) | `Chats` | `messages-square` |
| `list.bullet.indent` | Outline toggle (adjacent) | `ListBullets` | `list-tree` |
| `internaldrive` | Settings Storage pane | `HardDrives` | `hard-drive` |

## 15. UX improvement opportunities (suggestions only, not current behaviour)

1. Reveal the row `...` menus on hover, focus and selection in the React tree; in Swift they are always visible, which adds noise at 310pt width.
2. Show the project path or branch as a secondary line or tooltip on project rows; today the path is only discoverable through the Git footer tooltip.
3. Add a confirmation or an undo toast for Close Project; it currently closes immediately.
4. Offer a visible sort control (small popup) near the title showing the active sort, plus a drag handle in Manual mode, instead of burying sort in the `...` menu.
5. Add an explicit unavailable/archived badge and a "Locate…" action on unavailable spec rows (a locate panel already exists in the model, `WorkbenchViewModel.swift:1090`).
6. Support dropping a folder onto the sidebar to add a project, and validate the path as the user types.
7. Show a match count and highlight matched text during search.
8. Persist sidebar scroll position and expansion across launches; use a `tree` ARIA role with `aria-expanded` and roving tabindex.
9. Auto-expand the five-spec limit when the selected spec is outside it (already true in Swift) and make the limit configurable.
10. Add a Projects settings pane for sort defaults, default discovery roots and cloud-folder warnings.
