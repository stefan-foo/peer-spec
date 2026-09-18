# Specification names — 2026-09-18

Specifications follow their verified folder basename until explicitly named. The row's visible menu and context menu expose Rename. Saving a name marks it manual even when it equals the folder basename; creation titles are manual too. Registration updates automatic names and locators together, preserving the filesystem identity and local history. Native controls use the established macOS menu/sheet pattern, initial field focus, Return/Cancel shortcuts, disabled submission while saving and visible errors.

Schema 7 records `title_is_manual`. Per the user's instruction, older schemas are rejected without modification; no title-origin inference or migration is provided. Existing app state was not reset. A separate fresh data directory is required for this build.

Validation:

- Focused workbench, conversation and project lifecycle integration suites: 35 passed.
- `scripts/test-core.sh`: 183 tests passed across the Rust workspace.
- `CARGO_BIN="$(command -v cargo)" ./scripts/build-app.sh` with the Rust toolchain on PATH: complete Apple Silicon app built, generated Swift bindings updated, formatting checked and ad-hoc signing verified.
- `scripts/test-native-projects.sh` compiled the production Swift bridge/model driver. Its sandboxed execution timed out waiting for FSEvents. Running the compiled `.build/project-lifecycle-driver` outside the sandbox passed specification filesystem-name/manual-override checks, restart persistence, selected identity and reading-position checks, plus existing project lifecycle and filesystem reconciliation checks.
- The native regression compares the stable project-relative locator rather than Foundation's spelling of an absolute temporary path.
- `git diff --check`: passed.

The native driver exercises the production view model and bridge, not rendered menu clicks. A visual walkthrough of the new Rename sheet was not performed.
