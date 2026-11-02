# Implementation Tasks — SPEC-013 Desktop installer and updater

## Status, scope and inputs

- Status: **Authorized 2026-11-02** by the user's request (requirements D2). Implemented on branch `feature/SPEC-013-installer-updater`; verified on Windows ([evidence](evidence/windows-update-2026-11-02.md)). Not verified: macOS, Linux, SCN-264 on the real window (unit-tested), and the SCN-232/233 network recordings.
- Inputs: [requirements](requirements.md), [design](design.md).
- **Implemented** means code written and type-checked; **Verified on <target>** means that target's listed checks passed. The former gates H1 to H5 are resolved by D2 to D6: hosting is no longer needed (D3), there is a key (D4), the plugin exists (T0), and the user authorized the work.

## T0 Updater plugin availability

- [x] Implemented
- Result (2026-11-02): `tauri-plugin-updater` 3.0.0-alpha.3 requires `tauri ^3.0.0-alpha.4`, the pinned version. Its updater works independently of the web engine (CEF or WKWebView). Three findings shaped the design. The NSIS start through `ShellExecuteW` would place the installer in the application job (D5). The pinned CLI does not write the signed version (D6). The plugin cannot be registered without `plugins.updater` configuration, so the public key lives in `tauri.conf.json`.

## T1 Automatic-check preference (core)

- [x] Implemented
- Objective: `UpdateChecksPreference` in `update-checks.json`, on by default, with `SettingsArea::UpdateChecks`, read and saved by the host's updater.
- Validation: `pwsh scripts/test-core.ps1 -p peer-spec-core update_checks`.
- Traceability: REQ-058.5, REQ-262.1; D8.

## T2 Host updater

- [x] Implemented
- [x] Verified on Windows
- [ ] Verified on macOS (not available)
- Objective: design §4. The plugin is registered, the feed override and its loopback rule apply, and support detection, state, schedule, commands and events work. Windows installs start outside the job with the NSIS arguments; macOS uses install and restart; Linux uses Download.
- Validation: `pwsh scripts/test-core.ps1 -p peer-spec-desktop updates` (feed override rules, NSIS argument escaping, support detection, state transitions).
- Traceability: REQ-058.3, REQ-075, REQ-262, REQ-263; SCN-179, SCN-263, SCN-591 to SCN-596.

## T3 Release tooling

- [x] Implemented
- [x] Verified on Windows
- Objective: `scripts/update-feed.py` (sign, verify, feed), with tests in `scripts/test-update-feed.py`; `package-windows.ps1` writes the feed when a key exists and otherwise skips it with a warning.
- Validation: `python scripts/test-update-feed.py`; `pwsh scripts/package-windows.ps1` with and without the key.
- Traceability: REQ-261; SCN-589, SCN-590; D4, D6.

## T4 Interface

- [x] Implemented
- [x] Verified on Windows
- Objective: design §6. Settings → About → Updates, the title-bar Update button and dialog, the quit flow with purpose `update`, and the Privacy wording.
- Validation: from `desktop/`, `npm run typecheck`, `npx vitest run src/app/quitFlow.test.ts`; `node scripts/e2e/run.mjs updates`.
- Traceability: REQ-262.3 to REQ-262.5, REQ-263.1, REQ-075.1; SCN-232, SCN-264, SCN-591 to SCN-594.

## T5 End-to-end update and uninstall

- [x] Verified on Windows
- Objective: install version A under a test identity into a disposable folder, publish version B to a local feed and update from inside the app (SCN-595). Then serve a tampered or mismatched feed (SCN-263, SCN-596) and uninstall (SCN-597). Record the results in `evidence/`.

## T6 Documentation

- [x] Implemented
- Objective: `docs/features/installation-and-upgrade.md` covers installing, updates, the feed, the key, releasing and uninstalling; `docs/features/settings-and-storage.md` covers the Updates section.

## Traceability

| Requirement | Tasks |
|---|---|
| REQ-058.3 | T2, T5 |
| REQ-058.5 | T1, T2, T4 |
| REQ-075 | T2, T4, T5 |
| REQ-261 | T3 |
| REQ-262 | T1, T2, T4 |
| REQ-263 | T2, T4, T5 |
| REQ-264 | T5, T6 |
