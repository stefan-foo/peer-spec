# Inline chat disclosure preferences — 2026-10-04

The user authorized remembering the inline chat sidebar's explicit expanded/collapsed choice across app launches and checking consistency with other personal settings.

## Research and storage decision

[IntelliJ's persistent state documentation](https://plugins.jetbrains.com/docs/intellij/persisting-state-of-components.html) describes application/project state owners, serialized state, default values for absent settings and separate cache storage. [Its directory documentation](https://www.jetbrains.com/help/idea/directories-used-by-the-ide-to-store-settings-caches-plugins-and-logs.html) separates personal configuration from system caches. [Apple's UserDefaults documentation](https://developer.apple.com/documentation/Foundation/UserDefaults) provides native persistent app preferences. These support treating an explicit presentation choice as durable personal configuration rather than disposable cache.

Peer Spec already centralizes personal state in the selected data directory, defaulting to `~/.peerspec`. Rust owns `presentation.json` for appearance, external application, discussion tab layout, catalog sorting/manual ordering and inline chat docking. Other settings use their existing responsibility-specific files; discussion drafts and history remain in SQLite. The production UI does not introduce UserDefaults/AppStorage or a second preference store. The existing atomic sibling-file replacement, file/directory synchronization, checked reads and save-error presentation are retained. Temporary-file clearing excludes the presentation file.

## Behavior and compatibility

- Add `inline_chat_rail_expanded` to the presentation snapshot with a missing-field default of `false`, preserving older settings files. Invalid value types still fail loading.
- The native disclosure saves immediately through the shared preference owner. Escape first closes the selected discussion; with none selected, it saves collapse. Successful persistence precedes the published choice, and save failure preserves current visibility and reports the error.
- Explicit expansion/collapse survives restart, docking changes and unrelated preference saves. Opening a specific chat may temporarily reveal its list, preserving the user's saved disclosure choice. The preference applies across documents in the selected data directory.
- The existing pin/dock preference and storage implementation remain intact. The additive UniFFI snapshot field requires regenerated Swift bindings and the matched Rust/native build; no database migration or new dependency is required.

## Validation

- `scripts/test-core.sh -p peer-spec-core --lib preferences::tests`: all six tests passed, including legacy defaulting, expanded/collapsed restart state, invalid saved data and independent preference storage.
- `CARGO_BIN="$(command -v cargo)" scripts/build-app.sh` (Rust toolchain directory on PATH): complete release app, Rust formatting, regenerated bindings, packaging and ad-hoc signature verification passed. The first attempt stopped when another task changed `EditingActivity.swift`; retry succeeded.
- `scripts/test-native-reader-rail.sh --disclosure-persistence-only`: passed from `.build/preferences-check-snapshot`, an isolated copy of native sources and the rebuilt FFI/app. The three affected production preference/reader files matched the working sources. A concurrent edit interrupted the original compilation; the snapshot retained the shared module cache and isolated only source paths. GUI execution needed window-server access outside the command sandbox. Assertions covered mounted disclosure and pin actions, restored app models, unrelated preference saves, temporary disclosure, failed replacement and successful retry.
- Actual rebuilt application: copied the signed production bundle to a separate validation identity, retaining its actual SwiftUI window/toolbar configuration and using disposable five-chat data. Through native UI automation, expanded and docked the list, quit and relaunched, and confirmed five restored rows plus the selected pin. Collapsed through the disclosure, quit and relaunched again, and confirmed the collapsed control and full reader width. Checked complete rendered windows at 1280 × 820 points in dark system appearance: reader, toolbar, project tree, chat header/list and overview stayed usable. Floating and docked expansion were inspected; no agents ran.
- Native `cacheDisplay` snapshots do not include rendered WebKit pixels, so visual conclusions use the computer-use screenshots of the fully rendered windows. Those partial bitmap captures were discarded. The rail's focus-dependent Escape handler uses the save path; pressing Escape with only the workbench window focused did not invoke that handler. Keyboard focus variants and other window sizes were not separately verified in this increment.
- `git diff --check`: passed. No dependencies were added; unrelated working-tree changes were retained.
