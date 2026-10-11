# Settings model contracts — 2026-10-11

Current specification: SPEC-015, REQ-094 / T14 / SCN-303. Branch:
`fix/SPEC-015-design-alignment`. This authorized increment resolves alignment **Issue 1**
and review **Risk 1**, following the user's Decisions A and B and proposal §6.6.

## Decision A — Per-model reasoning visibility

`ModelVisibility` now stores `shown_models` and `model_reasoning`, whose entries pair a
provider-qualified model with its shown reasoning efforts. No entry means all supported
levels for that model; a null model list means all discovered models, including future models.
The core owns filtering, supported-level validation, toggle eligibility and default repair.
`ModelPickerState` supplies the shared desktop pickers and Advanced table; TypeScript no longer
implements those rules. Toggles run under one serialized writer, so two windows preserve each
other's edits. At least one reported model and a supported level for each shown model must
remain. Hidden default models or levels move to the first shown model and first shown level.
Both explicit auxiliary defaults and the provider selection are repaired; inheritance stays
inherited. Defaults are written before visibility, and every completed file write publishes
its settings notice. A failed write is reported and can be retried.

The UI has a Show checkbox and supported reasoning toggle buttons in each model row. The
default tables offer only the core's filtered choices. A sole model/level becomes plain text
once selected; an unset Discussions default keeps its setup picker. Auxiliary rows still
offer inheritance as a separate choice. Hidden saved options are never re-added. If the shown
models disappear from discovery, pickers stay empty; Advanced shows an actionable notice and
allows showing an available model, rather than reintroducing hidden models.

## Decision B — Same as Discussions

The core's `ModelDefault` explicitly represents `Inherit` or `Explicit { selection }`.
Missing refiner/diagram preferences follow the app's Discussions model and reasoning. Each
new refinement captures that effective choice in the core; the native diagram action reads
the core's effective diagram default immediately before starting its request. Changing
Discussions propagates to inherited actions; explicit choices remain independent and do not
depend on unrelated Discussions-file corruption. If Discussions itself is unset, refinement
returns a typed unavailable error and diagram repair retains its optional setup-required state.
The existing provider-selection fallback for Discussions is resolved by the core too.

Tauri exposes the explicit preference type. Both desktop auxiliary rows offer Same as
Discussions first, with independent reasoning disabled while inherited. Refiner instructions
can save with inheritance. The UniFFI optional representation keeps its surface: nil means
inheritance for refiner settings, while diagram reads resolve the effective choice in the core.
The native refiner view/check also accepts inherited settings without forcing an explicit model.
No new diagram execution workflow was invented: desktop diagram execution is still outside
this settings increment; the existing native repair workflow receives the resolved preference.
Prompt refinement retains its existing Codex-only provider support. Inheriting a Claude Code
Discussions default resolves that choice and returns the existing unsupported-provider error;
choose an explicit Codex refiner model to use Refine in that case.

## Compatibility 1 — Strict preference upgrades

- `model-visibility.json`: a typed, unknown-field-denying legacy reader accepts the old
  global list. The old set is intersected with every discovered model's supported levels;
  an empty intersection retains that model's first supported level. Unavailable saved models
  retain the old restriction and are intersected when they return. A restricted legacy file
  waits for metadata and remains unmodified if discovery supplies no models. A global null
  list upgrades without requiring metadata. Provider capability changes also reconcile saved
  per-model restrictions, keeping a first supported level and repairing affected defaults.
- `prompt-refinement.json`: version 1's typed optional model upgrades to version 2's explicit
  enum. Null becomes inheritance; existing explicit choices and instructions survive.
- `diagram-repair-defaults.json`: the old typed selection upgrades to the explicit enum.
  An absent file is inheritance; choosing inheritance persists it explicitly.
- Invalid/unknown/missing fields fail without replacing the damaged file. Upgraded files are
  written through the existing owner-only atomic replacement. Older builds reject these new
  preference shapes/version; use this build or later after upgrade. `settings.toml` retains
  its format. **No database schema change or migration.**

## Validation

All Rust commands used `RUSTC_WRAPPER=''` and
`CARGO_TARGET_DIR=$env:LOCALAPPDATA\peerspec-target-015core`. Before the first build,
`cargo clean -p peer-spec-core -p peer-spec-ffi -p peer-spec-desktop` succeeded in that target.
Only the existing dependency junction was used; no npm install/ci ran. The junction was removed
before the commit.

- `pwsh scripts/test-core.ps1 -p peer-spec-core preferences::model_visibility --lib`: **9 passed**.
  Covers typed old-file upgrades and strict failures, per-model supported/nonempty visibility,
  provider-qualified identity, model/level default fallback, inherit/explicit resolution and
  unset Discussions, metadata changes, hidden unavailable models, concurrent windows and
  corrupt auxiliary-file preservation. Legacy provider defaults are resolved/repaired without
  starting the provider and their switches are preserved.
- `pwsh scripts/test-core.ps1 -p peer-spec-core agent::refinement --lib`: **4 passed**.
- `pwsh scripts/test-core.ps1 -p peer-spec-core diagnostics --lib`: **23 passed, 1 ignored**
  (the deliberate real-provider startup diagnostic).
- With `CEF_PATH=$env:LOCALAPPDATA\peerspec-cef`,
  `PEER_SPEC_UPDATE_DESKTOP_BINDINGS=1` and
  `pwsh scripts/test-core.ps1 -p peer-spec-desktop bindings --lib`: **2 passed**, generated
  `desktop/src/generated/bindings.ts` from Rust. An initial run required the explicit Specta
  wire-type annotation for the strict optional-field reader; the successful run used it.
- `pwsh scripts/test-core.ps1 -p peer-spec-desktop commands::tests --lib`: **1 passed**
  (capabilities match the declared commands).
- `pwsh scripts/test-core.ps1 -p peer-spec-ffi refinement --lib`: FFI compiled successfully;
  **0 matching tests**. Native Swift compilation and checks were not run on Windows.
- In `desktop/`, `node node_modules/typescript/bin/tsc --noEmit -p tsconfig.json` passed.
  `node node_modules/eslint/bin/eslint.js .` found test-only assertions/guards; after correction,
  the affected file's scoped ESLint check passed. No other lint failures remained.
  `node node_modules/prettier/bin/prettier.cjs --check .` passed; the final test edit also passed
  its scoped formatting check.
- In `desktop/`,
  `node node_modules/vitest/vitest.mjs run src/features/settings src/features/composer src/ipc/prompts.test.ts --configLoader runner --cache=false`:
  **28 files / 124 tests passed**. After the final test-only lint correction, the Advanced table
  test passed its scoped rerun (1 file / 1 test). Tests cover inheritance options and reasoning
  disabling, explicit-to-inherit saves, singleton text, hidden options, instructions preserving
  inheritance, per-model supported buttons and presentation of core toggle eligibility.
- Both changed E2E scenarios passed `node --check`. Changed Rust source trees passed
  `rustfmt --check --edition 2024`; `git diff --check` passed. An unrelated existing formatting
  difference in `renderer_protocol.rs` was left untouched.
- An earlier broader `preferences::` filter had **12 passes and 1 failure** in the existing
  reading-history test's temporary-directory cleanup (`PermissionDenied`, Windows error 5).
  It is outside this increment. No full Rust suite, real-provider model turn, production app
  build or real-window scenario ran.

The Windows test script also printed a `vswhere.exe` lookup warning from its environment loader;
the compiler and the reported tests completed. The documented full build initializer stopped
  at the missing-Python prerequisite; it did not build or launch an app.

## Risk 1 — Remaining mounted and provider verification

Unit and binding checks do not establish real-window layout, focus, resizing, or a real model
turn. Python 3.11.4+ is not available on this session's PATH (the `py` launcher finds no installed
runtime), so the documented full Windows build initializer stopped at its prerequisite check.
The binding tests use the already prepared CEF tree with the MSVC/SQLite test environment;
no dependencies were installed. Rebuild and run the mounted scenarios once the existing host
prerequisites are available. Keep the dependency junction and use `-SkipFrontend` to avoid an install:

```powershell
$env:RUSTC_WRAPPER = ''
$env:CARGO_TARGET_DIR = Join-Path $env:LOCALAPPDATA 'peerspec-target-015core'
cmd /c mklink /J desktop\node_modules ..\peer-spec\desktop\node_modules
# In desktop/:
node node_modules/typescript/bin/tsc --noEmit -p tsconfig.json
node node_modules/vite/bin/vite.js build --configLoader runner
# In the repository root (run-desktop selects its documented peerspec-target):
pwsh scripts/run-desktop.ps1 -SkipFrontend -BuildOnly
node scripts/e2e/run.mjs settings-page settings
cmd /c rmdir desktop\node_modules
```

Review 1200×800 and 1440×900 in light/dark, model-name truncation, inherited/explicit row changes,
per-model level independence, unavailable shown models, save/retry feedback and keyboard focus.
On an Apple Silicon Mac, native refiner changes still require:

```sh
CARGO_BIN="$(command -v cargo)" ./scripts/build-app.sh
./scripts/test-native-conversations.sh
```

## Adversarial review of `17fc26e`

Reviewed `git diff 4f60912..17fc26e` against Decisions A and B. Applied fixes directly on
`fix/SPEC-015-design-alignment`; no dependency installation, schema or preference-wire changes.

- **Issue 1 — Discovery can erase saved choices (fixed).** Model toggles now change only their
  target and retain unavailable saved shown models and their reasoning restrictions. Unknown
  defaults remain explicit unless preferences exclude their model or effort. Default repair is
  independent of visibility-file upgrades: late discovery and capability changes repair hidden
  or unsupported choices even when the visibility file is unchanged. Repeated reads publish no
  further settings notices once repair completes. Empty shown discovery keeps its recovery state.
- **Issue 2 — Refiner admission depends on an unrelated default (fixed).** The actual startup path
  captures instructions, the effective auxiliary choice and provider switches under one writer.
  It constructs the execution configuration from that choice, without requiring a provider-wide
  model default. Explicit choices do not read Discussions. Unsupported refinement providers and
  disabled Codex are refused before scratch creation. Existing provider opening still validates
  unknown models and unsupported efforts before starting a thread.
- **Issue 3 — Invalid data is handled inconsistently (fixed).** Visibility, diagram and Discussions
  JSON readers now report `InvalidInput` with the file name. A blank legacy provider default is
  rejected instead of being returned as a configured choice. A reported model without reasoning
  levels returns `Unavailable` before filtering or migrating files. Desktop refresh failures clear
  stale picker snapshots and surface the core error; TypeScript adds no preference validation.
  A regression test exposed Serde accepting extra fields on the internally tagged unit `Inherit`
  variant despite `deny_unknown_fields`. Its custom typed reader uses an empty struct variant
  to reject those fields for both preferences and incoming commands, retaining the existing
  valid `{ "kind": "inherit" }` shape.
- **Issue 4 — Singleton controls remain interactive (fixed).** Settings renders each selected
  singleton model or reasoning choice as text independently. Unset Discussions keeps its setup
  picker; auxiliary defaults retain their inheritance choice. The model text can truncate within
  the existing control column and has a full-name tooltip.

Simplification: reused `wire::required_option`, removed the duplicate optional-field reader,
duplicate explicit-model validation and the unused refinement loader, reused capability
reconciliation for legacy reasoning upgrades, and shared idempotent default repair between reads
and saves. Tauri remains a forwarding boundary; its exported types and checked-in bindings keep
the same contract. Native diagram repair continues resolving the effective core default just
before its existing action; no desktop diagram execution workflow was added.

Regression coverage includes missing/unknown/mixed legacy fields with byte preservation, null
global upgrades without metadata, unavailable shown models returning with changed levels,
provider-qualified identity, unknown explicit defaults, empty capability lists, delayed default
repair without extra notices, actual refinement refusal paths, captured execution selections
without a provider-wide default, singleton/setup/inheritance presentation and failed picker refreshes.

### Review validation

All Rust commands used `RUSTC_WRAPPER=''` and
`CARGO_TARGET_DIR=$env:LOCALAPPDATA\peerspec-target-015core`, through the documented Windows script.

- `pwsh scripts/test-core.ps1 -p peer-spec-core preferences::model_visibility --lib`:
  **15 passed**. The initial pass had 14 passes and one failure exposing the malformed inheritance
  acceptance described in Issue 3; all 15 passed after fixing the reader.
- `pwsh scripts/test-core.ps1 -p peer-spec-core agent::refinement --lib`: **7 passed**.
- `pwsh scripts/test-core.ps1 -p peer-spec-core diagnostics --lib`: **23 passed, 1 ignored**
  (the deliberate real-provider diagnostic).
- With `CEF_PATH=$env:LOCALAPPDATA\peerspec-cef`,
  `pwsh scripts/test-core.ps1 -p peer-spec-desktop bindings --lib`: **2 passed**.
  The checked-in bindings match Rust; regeneration was unnecessary because valid wire shapes
  did not change. The desktop crate compiled. The script printed its existing `vswhere.exe`
  lookup warning; the compiler and tests completed successfully.
- In `desktop/`, `node node_modules/typescript/bin/tsc --noEmit -p tsconfig.json`,
  `node node_modules/eslint/bin/eslint.js .`, and
  `node node_modules/prettier/bin/prettier.cjs --check .`: **passed**.
- In `desktop/`,
  `node node_modules/vitest/vitest.mjs run --configLoader runner --cache=false --maxWorkers=4`:
  **123 files passed / 608 tests passed**, with **1 file / 1 test failing** because the new mock
  supplied a raw IPC failure instead of the `CommandError` delivered by the wrapper. After fixing
  only that test fixture,
  `node node_modules/vitest/vitest.mjs run src/features/composer/AgentModels.test.ts --configLoader runner --cache=false`:
  **1 file / 5 tests passed**. Typecheck ran again, and that final test file passed scoped ESLint
  and Prettier checks. The other 123 files' results remain applicable; the full suite was not repeated.
- Changed Rust sources passed `rustfmt --check --edition 2024 --config skip_children=true`;
  `git diff --check` passed. The dependency junction was used without npm install/ci and removed
  before committing. No full Rust suite or real-provider call ran.

Mounted Windows and native macOS verification remain deferred as described in Risk 1 above;
unit tests do not establish real-window layout or a model turn. Still to run with the existing
host prerequisites: `pwsh scripts/run-desktop.ps1 -SkipFrontend -BuildOnly` after the documented
frontend build, then `node scripts/e2e/run.mjs settings-page settings`; on an Apple Silicon Mac,
`CARGO_BIN="$(command -v cargo)" ./scripts/build-app.sh` and `./scripts/test-native-conversations.sh`.
