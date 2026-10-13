# Settings and composer alignment — 2026-10-11

Branch: `fix/SPEC-015-design-alignment`. Scope: REQ-088, REQ-090, REQ-094 and SCN-303,
compared with proposal sections 5, 6.6, 6.7 and the prototype's markup, CSS and JavaScript.

1. Settings is portalled above the entire mounted workspace, including the title bar. Its
   siblings are inert; workspace commands are suspended except Quit and opening Settings.
   Opening Settings does not dismiss an unpinned navigator through its outside-focus listener.
   The app menu sits at the far left in both pinned and hidden navigator states. The page uses
   the prototype's 250 ms scale/opacity entrance, with an opacity-only reduced-motion entrance.
2. Form controls align in a 240 px column. Model defaults share one table; theme uses the shared
   segmented control. The existing global visibility controls prevent hiding the last model or
   the last compatible reasoning level of any shown model. A hidden default moves to the first
   shown model and its first shown level.
3. The shared segmented control uses equal intrinsic grid columns so its labels fit the selected
   pill. Floating Comment has no options ellipsis; the target-kind/quote line is retained because
   the prototype has exactly that structure. The field uses the paper surface and the controls
   stay on one row with the standard disabled square Send.
4. Model chips align to the 28 px Send control. A single visible model/level is a span without a
   menu, chevron or tab stop. Menus never re-add hidden saved models or reasoning levels.

## Issue 1 — Preference contract decision pending

Resolved by the user's subsequent Decisions A and B. The historical finding below describes the
earlier pass; implementation and compatibility evidence are in
[settings-model-contracts.md](settings-model-contracts.md).

True "Same as Discussions" inheritance and independent reasoning visibility per model are not
implemented in this pass. Core `PromptRefinementSettings.model = None` explicitly means setup is
required, rather than inheritance; `ModelVisibility.shown_reasoning_efforts` is global. Existing
files reject unknown fields. Changing either requires coordinated core semantics, compatibility,
bindings and behavioral tests. The user was asked whether to preserve these contracts or extend
them, including how unset and existing explicit defaults should behave. No answer was received
before the independent frontend changes were committed. The Advanced checkbox groups and copy
button remain until that decision; they do not yet match the prototype's per-model toggle table.

## Validation

- TypeScript passed: in `desktop/`, `node node_modules/typescript/bin/tsc --noEmit -p tsconfig.json`.
- ESLint ran across `desktop/`; after reported lint errors were fixed, affected files passed their
  scoped rerun. Prettier check passed across `desktop/` after the final edits.
- Scoped Vitest ran 30 files / 135 tests: 29 files / 134 tests passed; the new Settings search test
  failed because assigning the input value directly did not dispatch React's change. After using
  the native setter, the final relevant rerun passed 7 files / 28 tests (Settings shell, defaults,
  visibility, theme, model control, app commands and segmented control).
  `--configLoader runner --cache=false` avoids caches in the junction's target.
- Frontend production bundle passed: `node node_modules/vite/bin/vite.js build --configLoader runner`.
- The sandbox's npm wrapper selects an unavailable roaming npm installation, so the installed
  project binaries were called directly. No dependencies were installed.
- Shared-target package clean was attempted with `RUSTC_WRAPPER=""` and
  `CARGO_TARGET_DIR=%LOCALAPPDATA%\peerspec-target`. Windows denied removal of
  `debug\deps\peer_spec_desktop.exe`; existing Peer Spec processes were left running.
  The host build therefore did not start. No Rust source or bindings changed.
- Real-window scenarios and screenshot comparison of the modified app were not run. Script
  updates add regression assertions for segment label containment/equal widths, empty Comment's
  absent ellipsis/disabled Send, workspace shortcut suspension, and the relocated app menu selector.
- The three changed E2E scenario files passed `node --check`; `git diff --check` passed.

After the shared executable is released, with the junction recreated as instructed:

```powershell
$env:RUSTC_WRAPPER = ''
$env:CARGO_TARGET_DIR = Join-Path $env:LOCALAPPDATA 'peerspec-target'
cargo clean -p peer-spec-core -p peer-spec-ffi -p peer-spec-desktop
# From desktop/: typecheck and rebuild the frontend using the existing tools.
pwsh scripts/run-desktop.ps1 -SkipFrontend -BuildOnly
node scripts/e2e/run.mjs settings-page settings comment-anywhere toolbar appearance
```

## Remaining visual checks

The rebuilt app still needs comparison at representative widths in light/dark, including an
unpinned navigator restored after Back, a narrow composer with running/refinement controls,
model truncation, keyboard focus, and Settings draft confirmation. Unit tests and CSS inspection
do not prove these properties. General's font picker and size slider also still differ from the
prototype's segmented font picker and stepper; their existing reading behavior was retained.
