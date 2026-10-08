# Projects and catalog

Projects, specification discovery, catalog search, sorting, renaming and the specification archive.

## Desktop document navigation

The selected specification's document inventory refreshes on catalog changes, changes to its
open documents, missed change notices, and manual Refresh. The previous list stays visible while
the new inventory loads. The title-bar breadcrumb includes the shown document; its project and
specification segments navigate back to those entries. **Add specification…** is available from
the Projects menu and Ctrl+N (Cmd+N on macOS), as well as the native File menu on macOS and Linux.
Focused checks from `desktop/`: `npx vitest run src/app/entityCache.test.ts
src/app/Breadcrumb.test.ts src/app/appCommands.test.ts`.

## Command palette (desktop)

Ctrl+K (Cmd+K on macOS) opens a compact palette with one field. Type to find, ranked best first, a
command (its shortcut shown at the right), a specification (with its project) or a discussion of the
shown specification; every typed word must match, and letters typed in order also match. Up and Down
move through the results, Return runs or opens the highlighted one, Escape closes, and focus goes
back to where it was. A command runs only when the control that handles it is on screen, so
unavailable ones are not listed; Quit is never listed. The palette reads the catalog and discussion
list the app already keeps and starts no scan or agent. It is keyboard-only for now: the native
menu does not list it yet, and the Swift app has no palette. Focused checks from `desktop/`:
`npx vitest run src/features/palette src/app/appCommands.test.ts`.

## Specification discovery and catalog search

V1's sidebar automatically discovers specs under **`.specs` and `specs`** in each added project. Directories are configurable per project. In Specification locations, press **Tab** to complete project-relative folders, including `.specs`, and continue into nested folders. For ambiguous matches, Tab completes the shared prefix; another Tab opens native choices with arrow-key/Return selection and Escape dismissal. Shift-Tab moves focus backward; Save applies the locations. Native search covers **all projects and specifications** without a scope selector, retains parent context and never changes the open document or draft merely because a row is filtered out.

Inventory and discovery skip names that are not valid Unicode (including unpaired Windows surrogates), naming each skipped entry in the existing warnings. In a case-sensitive directory, all names that collide under case folding are skipped and reported; other documents remain readable. Windows short-name (8.3) references are refused with a reason to use the long name. `.DS_Store`, `Thumbs.db` and `desktop.ini` are excluded on every host, including copied trees; these metadata files also allow interrupted creation stages to be recovered safely. Complete agent captures fail if an inventory has warnings. Focused core checks: `./scripts/test-core.sh -p peer-spec-core files::`, `./scripts/test-core.sh -p peer-spec-core catalog::` and `./scripts/test-core.sh -p peer-spec-core creation::` on macOS; Windows uses the MSVC/SQLite test environment documented in `AGENTS.md` with those filters and `platform::`.

## Rename and close projects

Project rows provide Rename and Close Project. Closing preserves source and local history; Add Project reopens the same verified folder. Active Codex turns block project closure until explicitly stopped or completed. Source identities use persistent volume/file IDs so a remount does not create a false replacement. While Add Project or Specification locations scans a folder, **Cancel** stops the scan and keeps the form and your input.

## Project trust

Adding a project asks **Do you trust the files in this folder?** with no default. An untrusted project can be read, rendered and its Git status inspected, but agent runs, prompt refinement, editing jobs and fetch, branch switch and worktree creation are refused with a message naming the project's trust; no provider or Git process starts. The project menu offers **Trust project** and **Stop trusting project**; stopping trust refuses new work and does not stop work already running. Projects present before schema 12 are trusted. The desktop app shows an "Untrusted" caption on the project row; the native app asks in a later update and adds projects as trusted until then. Focused check: `./scripts/test-core.sh -p peer-spec-core --test project_trust`.

## Cloud-synced folders

A project, or a specification opened on its own, whose folder is synced by OneDrive or another cloud service shows a small warning icon in the desktop project tree. Its tooltip reads: "This folder is synced by OneDrive or another cloud service. Files that are online only are not read; Git and agent commands are not blocked." Peer Spec's own reads skip online-only files (see [Reader](reader.md#online-only-files)), but Git and agent commands run normally and may download files there. The folder counts as synced by the same rule that refuses a data directory in such a location: below `%OneDrive%`, `%OneDriveCommercial%` or `%OneDriveConsumer%`, below a folder carrying cloud-file attributes, or (macOS) below `~/Library/CloudStorage` or `~/Library/Mobile Documents`. Only attributes are read, so the check downloads nothing. The native macOS app does not show the warning yet. Focused checks: `pwsh scripts/test-core.ps1 -p peer-spec-core --lib -- cloud_sync data_directory`.

## Manual project order

Projects → … → Sort projects → Manual order enables drag-and-drop ordering when catalog search is clear. Drag a project name above or below another project; expanded specification rows also provide a drop position after their project. The native insertion indicator shows the saved position, which survives restart. Run `scripts/test-native-project-ordering.sh` for focused native drop and persistence checks.

## Missing specifications and the archive

The project tree shows currently available specifications. Missing roots and specs reconcile quietly after filesystem changes; retained records are available from Projects → … → Specification Archive. Returning folders reuse history only when their filesystem identity verifies. Recreated folders appear separately, preserving the old history in the archive. The archive retains existing discussions and captured history, not uncaptured source files; bulk archive deletion is not yet implemented.

The core file-event source checks configured watch roots every second and re-arms a returning root even when no catalog update or watched ancestor announces it. A failed watch registration is reported once per outage and retried. Focused core check: `./scripts/test-core.sh -p peer-spec-core watch::` (on Windows, use the MSVC and reviewed SQLite core-test wrapper).

## Sort projects and specifications

The Projects menu saves **Sort projects** (Last update time, Last activity, Manual order) and **Sort specifications** (Last update time, Last activity, alphabetical ascending/descending) in `presentation.json`. Manual order supports native project dragging. Each project initially shows five specifications and a Show more row. Show less restores the compact list while keeping the selected specification visible; search includes every specification. Update time comes from the latest filesystem modification time within each specification, collected by the existing bounded discovery walk. Activity comes from posted comments, corrections, agent replies and resolution changes; reading and drafts do not affect it. Project dates are the latest dates of their available specifications.

## Rename specifications

Specification names follow folder renames until you choose **Rename…** from the specification row’s menu. A saved name stays fixed across disk renames and restart; a title supplied during creation is also manual. Local data lives in a schema 12 store; a schema 11 baseline store is upgraded in place in one transaction, after which older builds refuse it as newer. A store from before the baseline is refused unmodified and can be archived with **Start fresh**; see [Settings and storage](settings-and-storage.md#data-directory). Use a separate `--data-directory` to retain state for an older build.
