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
