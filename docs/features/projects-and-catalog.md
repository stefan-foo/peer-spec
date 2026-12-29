# Projects and catalog

Projects, specification discovery, catalog search, sorting, renaming and the specification archive.

## Workspace placement

Drag the grip in **Projects**, **Git**, or **Discussions** to a highlighted destination. The grip shows
where the panel will dock before you release it. Press Escape to cancel a drag. With the grip focused,
use Left or Right to dock at that side. Git also supports Down to dock below the workspace. Dropping on
an occupied side brings the moved tool forward. Use the toolbar controls to switch between tools on
the same side. Positions last for the current window. Drag a divider to resize its panel. Side panels
can float over the content in narrow windows.
Focused real-window checks: `node scripts/e2e/run.mjs repository discussions-panel design-view` after
`pwsh scripts/run-desktop.ps1 -BuildOnly`.

## Desktop document navigation

The selected specification's document inventory refreshes on catalog changes, changes to its
open documents, missed change notices, and manual Refresh. The previous list stays visible while
the new inventory loads. The document bar's tabs and **Documents** pop-up list the same inventory
(see [Reader](reader.md)), as does the navigator's Files view. **Add specification…** is available from
the navigator's project actions menu, a project's ⋯ menu and Ctrl+N (Cmd+N on macOS), as well as the
native File menu on macOS and Linux.
File listing reads names and metadata, without loading file contents. A specification above
200 MiB or 2,000 files can still be listed, and its small documents opened. The walk remains
bounded to 10,000 entries and 20 directory levels. Collaboration manifests retain their
separate 200 MiB and 2,000-file limits; opening a file retains its
per-file read limit. Focused core regression: `pwsh scripts/test-core.ps1 -p peer-spec-core
--test reader_selection document_listing`.
Focused checks from `desktop/`: `npx vitest run src/app/entityCache.test.ts
src/app/fileStripModel.test.ts src/app/appCommands.test.ts`.

## Command palette and switcher (desktop)

The title bar's search field, or Ctrl+K (Cmd+K on macOS), opens a compact palette with one field. Type to find, ranked best first, a command (its shortcut shown at the right), a specification (with its project) or a discussion of the shown specification; every typed word must match, and letters typed in order also match. Up and Down move through the results, Return runs or opens the highlighted one, Escape closes, and focus goes back to where it was. A command runs only when the control that handles it is on screen, so unavailable ones are not listed; Quit is never listed. The palette reads the catalog and discussion list the app already keeps and starts no scan or agent. **Ctrl+P** (Cmd+P on macOS) opens the specification switcher from the title bar's breadcrumb: a filter, the project's specifications with their state marks, recent specifications of other projects (their own header, each with its project on a second line, and no header when there are none), and the project's actions. Up or Down on the breadcrumb opens the switcher. In its filter, Down enters the results; Up and Down move between rows and Return opens the focused specification. Escape closes it and restores focus to the breadcrumb. Native menu accelerators also handle these commands while a rendered document has focus. Focused checks from `desktop/`: `npx vitest run src/features/palette src/app/SpecificationSwitcher.test.ts src/app/appCommands.test.ts src/app/appCommandsMacOS.test.ts`; on screen, `node scripts/e2e/run.mjs toolbar specification-switcher`.

## Import with an extension

Open a trusted local project's **⋯** menu or the **Projects** menu for the selected project. Installed extensions can add import actions alongside **Add specification…**. A joined guest copy or read-only checkout cannot receive an import.

1. Choose the extension's action. For **New folder**, check **Location** and enter a **Folder name**. To update an existing specification, choose its folder under **Destination**. The extension will read its declared document there.
2. Choose **Continue**, then select the files to import. Choose **Review import** and check the destination. Expand **Inspect document** to see the exact text anyone with access to the folder can read. The review lists any [device-only copies](extensions.md#private-document-data) separately.
3. Choose **Import**. A new folder gets one document. Updating an existing one records an undoable change. If the destination or document changed during review, choose it again and check the new result.

The original files stay where they are. If the document was saved but some local copies failed, **Retry local files** saves just the copies. **Open document** continues with the saved document.

## Create specification from a proposal

The core and desktop host can **Create specification** from a reviewed project-discussion
[creation proposal](agent-and-proposals.md#creation-proposals-from-project-discussions-core-and-host). Preview shows the
destination and missing parents; an edited folder needs a fresh preview. Create installs the
whole reviewed manifest through a private stage and one exclusive directory rename. An existing
folder is a conflict naming that folder; its files stay intact and the proposal stays Pending.
The proposed title becomes the specification's manual title. Add specification uses this same
journal with its escaped `README.md` as a one-file manifest.

Each folder and file has intent and completion rows with observed identities; every file is
reopened and verified before publication. On restart, a published folder is registered; a fully
verified stage with publication intent is published; an owned partial stage is removed. Unknown
or replaced entries produce a failed creation offering Discard, which removes only journal-owned
entries and keeps user files. Failed creations do not block other creation or project closure.

Focused core checks: `pwsh scripts/test-core.ps1 -p peer-spec-core --lib -- creation recovery
journal review::creation conversations`, then `--test project_lifecycle --test workbench_flows
--test baseline_store`. On Mac use `./scripts/test-core.sh` with those same arguments. No UI or
real-provider verification is implied by these core checks.

## Specification discovery and catalog search

The navigator checks four project-relative locations by default. Missing folders stay uncreated.

| Location | What appears under the project |
| --- | --- |
| `.specs/` | Each specification with its existing documents, such as requirements, design and tasks |
| `specs/` | Each feature, including [GitHub Spec Kit](https://github.com/github/spec-kit/blob/main/templates/plan-template.md) features |
| `openspec/changes/` | Each [OpenSpec](https://github.com/Fission-AI/OpenSpec/blob/main/docs/concepts.md) change marked **Change**, with its proposal, design, tasks and nested capability files together |
| `openspec/specs/` | Each top-level capability or group marked **Current**, separate from proposed changes of the same name |

The **archive · OpenSpec** row holds the dated folders under `openspec/changes/archive/`. Open **Files** to browse them. This is an ordinary source folder, separate from PeerSpec’s Specification Archive. A top-level capability with nested subfolders also keeps them together. The labels describe standard paths and do not rename files.

Previously added projects retain their saved locations. To include a missing default, open the project menu → **Specification locations…**, choose **Spec Kit** or **OpenSpec**, review the paths and click **Save**. The shortcuts append missing paths and leave your other entries in place. For a different layout use **Add location**. Choose non-overlapping paths. If the project shows only a saved selection, check **Visible specifications…** too. These are regular project locations, also offered in Add specification and listed in project agent context. No external CLI runs.

Focused checks on Windows include `pwsh scripts/test-core.ps1 -p peer-spec-core --test workbench_flows default_locations_group` and `node scripts/e2e/run.mjs spec-layouts` after rebuilding the desktop app.

A direct child folder of a configured location is a specification when it holds at least one file of any type at any depth (Markdown is not required; `.DS_Store`, `Thumbs.db`, `desktop.ini`, `.git`, `node_modules` and the other excluded entries do not count), and it appears and disappears live as files are added and removed; a specification without Markdown opens at its first file. Focused checks: `pwsh scripts/test-core.ps1 -p peer-spec-core a_folder_with_any_file` and `pwsh scripts/test-core.ps1 -p peer-spec-core a_non_markdown_file_makes`. In Specification locations, press **Tab** to complete project-relative folders, including `.specs`, and continue into nested folders. For ambiguous matches, Tab completes the shared prefix; another Tab opens choices with arrow-key/Return selection and Escape dismissal. Shift-Tab moves focus backward; Save applies the locations. Catalog search covers **all projects and specifications** without a scope selector, retains parent context and never changes the open document or draft merely because a row is filtered out.

Inventory and discovery skip names that are not valid Unicode (including unpaired Windows surrogates), naming each skipped entry in the existing warnings. In a case-sensitive directory, all names that collide under case folding are skipped and reported; other documents remain readable. Windows short-name (8.3) references are refused with a reason to use the long name. `.DS_Store`, `Thumbs.db` and `desktop.ini` are excluded on every host, including copied trees; these metadata files also allow interrupted creation stages to be recovered safely. Complete agent captures fail if an inventory has warnings. Focused core checks: `./scripts/test-core.sh -p peer-spec-core files::`, `./scripts/test-core.sh -p peer-spec-core catalog::` and `./scripts/test-core.sh -p peer-spec-core creation::` on macOS; Windows uses the MSVC/SQLite test environment documented in `AGENTS.md` with those filters and `platform::`.

## Rename and close projects

Project rows provide Rename and Close Project. Closing preserves source and local history; Add Project reopens the same verified folder. Active Codex turns block project closure until explicitly stopped or completed. Source identities use persistent volume/file IDs so a remount does not create a false replacement. While Add Project or Specification locations scans a folder, **Cancel** stops the scan and keeps the form and your input.

## Project trust

In **Add project**, answer **Do you trust the files in this folder?** by choosing **Trust** or **Don’t trust**. An untrusted project can be read, rendered and its Git status inspected, but agent runs, prompt refinement, editing jobs and fetch, branch switch and worktree creation are refused with a message naming the project's trust; no provider or Git process starts. The project menu offers **Trust project** and **Stop trusting project**; stopping trust refuses new work and does not stop work already running. Projects present before schema 12 are trusted. The desktop app shows an "Untrusted" caption on the project row, and its project menu persists trust changes. Focused checks: `./scripts/test-core.sh -p peer-spec-core --test project_trust`.

## Synced folders

A project or specification can be in a folder that OneDrive, iCloud Drive or another cloud service synchronizes. PeerSpec treats it like any other local folder: it shows no warning, and files that are online only are downloaded when they are read (see [Reader](reader.md#files-in-onedrive-and-other-synced-folders)).

## Manual project order

Projects → … → Sort projects → Manual order enables drag-and-drop ordering when catalog search is clear. Drag a project name above or below another project; expanded specification rows also provide a drop position after their project. The saved position survives restart.

## Missing specifications and the archive

The project tree shows currently available specifications. Missing roots and specs reconcile quietly after filesystem changes; retained records are available from Projects → … → Specification Archive. Returning folders reuse history only when their filesystem identity verifies. Recreated folders appear separately, preserving the old history in the archive. The archive retains existing discussions and captured history, not uncaptured source files; bulk archive deletion is not yet implemented.

**Visible specifications…** lists one choice per project-relative path, using the current source's name when archived records share that path. Retained and saved paths without current source say **Source unavailable in this checkout**. Choosing them preserves visibility for when their files return, such as after switching to the branch that contains them; it does not restore source files or put unavailable specifications in the navigator. Focused regression: from `desktop/`, `npx vitest run src/features/projects/VisibleSpecificationsDialog.test.ts`.

The core file-event source checks configured watch roots every second and re-arms a returning root even when no catalog update or watched ancestor announces it. A failed watch registration is reported once per outage and retried. Focused core check: `./scripts/test-core.sh -p peer-spec-core watch::` (on Windows, use the MSVC and reviewed SQLite core-test wrapper).

## Sort projects and specifications

The Projects menu saves **Sort projects** (Last update time, Last activity, Manual order) and **Sort specifications** (Last update time, Last activity, alphabetical ascending/descending) in `presentation.json`. Manual order supports dragging projects. Each project initially shows five specifications and a Show more row. Show less restores the compact list while keeping the selected specification visible; search includes every specification. Update time comes from the latest filesystem modification time within each specification, collected by the existing bounded discovery walk. Activity comes from posted comments, corrections, agent replies and resolution changes; reading and drafts do not affect it. Project dates are the latest dates of their available specifications.

## Navigator (desktop)

The desktop app (Windows and Linux) has one navigator on the left for projects and specifications; it is the only navigation column, and the Discussions panel is on the right (see [Discussions](discussions.md#discussions-in-the-desktop-app)). **Ctrl+B** or the title bar's toggle hides and shows it. The navigator has no pin: it takes layout width beside the document while the window is wide enough, and otherwise opens over the content on demand (the shortcut, the toggle, or hovering the window's left edge for 300 ms; it closes on Escape, a click outside or focus leaving it). Its width is changed by dragging its divider (200 to 360 px; double-click restores 248). Its width and whether it is open are saved with the panel's in the core's presentation preferences and survive restart. Wider saved widths load at 360 px; widths below 200 px remain invalid. Its footer row holds the current project's branch (with a dot for local changes; it opens the Git browser), a **Settings** gear that opens Settings on every desktop platform. Theme choices are in Settings → General. When the window is too narrow to leave the document 560 px, the navigator first narrows to 200 px and then opens over the content instead, without changing the saved choice; see the width priority under Discussions. Focused core validation: `pwsh scripts/test-core.ps1 -p peer-spec-core panel_widths_clamp_on_load`.

Menus and popovers (the usage and limits popover, Agent work, info popovers) close on a click anywhere outside them, including in the document or a transcript, and when the window loses the focus. Dialogs that lose nothing when cancelled close on a click on the dimmed window around them, like Escape: confirmations (delete, archive all, clear temporary files, start fresh, recovery), notices, the specification archive, **Suggested changes**, the command palette and **Edit history** (unless its settings or a revised request are being edited). Dialogs with typed input or a running operation (add project, rename, specification locations, visible specifications, Git, share and join) close only with **Cancel** or Escape. Focused checks: `npx vitest run src/components/InfoButton.test.ts src/features/repositories/WorktreeDeletionDialog.test.ts` in `desktop/` and the `frame-focus` scenario.

The navigator is quiet. A project header is its name, a **⋯** menu on hover, focus or selection (**Add specification…**, **Open project page**, **Git branches and worktrees…**, **Specification locations…**, **Visible specifications…**, **Rename…**, **Trust project** or **Stop trusting project**, **Reveal in** the file manager, **Close project**), and a caret on hover that stays visible while the project is collapsed, when the header shows its specification count. A specification is one line with at most one mark at its end: an amber dot when something needs you (a question waits for your answer, a run failed, or the editing queue is paused on a request), a blue dot when changes await your review, or a spinner while the agent works; the tooltip gives the counts. Selecting a specification adds no document rows; the document bar lists its documents. **Collapse all projects** / **Expand all projects** in the header's **Projects** menu collapses or expands every project, and the collapsed projects are remembered across restarts. A project is shown while it holds the selected specification without changing what was saved. The header's **Projects** heading opens the projects menu (collapse or expand all, sort, archive, Add specification…), which starts with the navigator's two views, **Projects** (the default) and **Files**; the header also has the search button (the field it opens, **Ctrl+Shift+F**, or **Ctrl+F** with the project tree focused, shows no count line) and **Add project…**. The **Home** row is the first row of the scrolling list, above the projects. A selected row has a neutral fill and medium weight; a long project ends in a quiet **Show N more** row. The earlier **Ctrl+Alt+S** and **Ctrl+Alt+F** shortcuts no longer exist. **Files** keeps the same tree, header and search, but turns every specification into a folder: a caret before its name expands it, without opening it, over its files as a folder tree in the Documents pop-up's order, with their folders, icons and counts (listed when the specification is first expanded, and again when its files change). Clicking a file opens that specification at that file; clicking the specification's name opens it as in **Projects**. A folder or specification row opens and closes with its caret, Right and Left or (for a folder) a click or Return. The shown file's specification and folders open by themselves and its row is the selected one; the open folders are the Documents pop-up's. The chosen view lasts while the window is open. Focused validation: `node scripts/e2e/run.mjs navigator` (Windows), `node scripts/e2e/run.mjs documents-tree` (Windows), `npx vitest run src/features/projects src/app/windowLayout.test.ts src/app/documentTree.test.ts` in `desktop/` and `pwsh scripts/test-core.ps1 -p peer-spec-core conversations::marks`.

## Rename specifications

Specification names follow folder renames until you choose **Rename…** from the specification row’s menu. A saved name stays fixed across disk renames and restart; a title supplied during the historical reviewed creation workflow is also manual. Specifications created directly by a project agent are discovered under their folder names, without taking the first heading from requirements.md. A store from before the schema 11 baseline is refused unmodified and can be archived with **Start fresh**; see [Settings and storage](settings-and-storage.md#data-directory).

Choosing a specification reopens its last-read document. On a first visit a requirements-based specification opens at `design.md` when present, otherwise `requirements.md`. Other folders prefer `proposal.md`, `spec.md`, `design.md`, then `plan.md`, followed by the first Markdown document or the first available file. See [Reader](reader.md) for document navigation. Check with `node scripts/e2e/run.mjs open-specifications spec-layouts`. The desktop navigator keeps the current specification selected while any of its documents is open, with a persistent accent edge on its row. Focused selection and title-bar switcher checks: in `desktop/`, run `npm test -- src/features/projects/CatalogTree.test.ts src/app/SpecificationSwitcher.test.ts`. The switcher opens below its specification button and follows the button when the window resizes.

The Specifications table on a project page initially shows the first five entries in the current
specification sort order. **Show N more** reveals the remaining entries and **Show less** returns
to five. The navigator search still includes every specification. Clicking a specification's name
or any other cell opens that row's specification. The name button also supports keyboard activation. Clicks on the composer,
headings or page background stay outside these row controls, including on macOS WebKit.
Focused regression: from `desktop/`, `npx vitest run src/features/home/SpecificationList.test.ts`;
real-window coverage: `node scripts/e2e/run.mjs open-specifications` (Windows).
