# Design — SPEC-013 Desktop app updater

Status: **Planned, 2026-10-06. Carried from SPEC-008 design §9.3 (approved 2026-10-05); not re-reviewed.** Inputs: [requirements](requirements.md), [SPEC-008 design](../SPEC-008-tauri-desktop/design.md) (§9 build and release, §7 host), [SPEC-008 design review](../SPEC-008-tauri-desktop/design-review.md) (DR-21, DR-37), [ADR-005](../SPEC-008-tauri-desktop/adrs/005-dependency-gate.md) (dependency gate). The design is reviewed again before implementation, after the hosting decision (Q1) and the key custody decision (Q2).

## 1. Scope

The Tauri app checks a pinned release origin for a newer version, shows it, lets the user postpone it or disable checks, and installs a signed artifact after the quit flow. Linux `.deb` installations only show a notice with a download link. The native macOS app is not updated by this mechanism.

## 2. Per target

| Target | Package (SPEC-008 T5.2) | Update path |
|---|---|---|
| Windows 11 x64 | NSIS per-user installer | Tauri updater |
| macOS 14+ arm64 | `.app` in `.dmg` | Tauri updater |
| Ubuntu 24.04 x64 | `.deb` | In-app notice with a download link; the user installs the new `.deb` and can check the published GPG-signed checksums (SPEC-008 D23, REQ-058.2) |

## 3. Integrity (carried from SPEC-008 §9.3; REV-20, DR-37)

- The Tauri updater verifies each update artifact's signature against the public key embedded in the app before installing; signature checking cannot be disabled.
- The update manifest is not signed, so it is fetched over HTTPS only from the pinned release origin. Integrity rests on TLS and on the artifact signature.
- `requireSignedVersion` is enabled, so the version inside the artifact's signature must match the manifest's version, and `allowDowngrades` stays off (REQ-075.2, SCN-263). A test serves a mismatched manifest.
- The updater private key is stored outside the repository (custody: Q2).

## 4. Installation and the quit flow (DR-21)

Installing an update quits the app. It therefore runs SPEC-008's quit flow first: `prepare_shutdown` drives the quit warning for active turns, queued and running jobs, Git and source operations and unsaved drafts, followed by bounded stop or drain (SPEC-008 T3.5). Cancelling the warning cancels the installation; the downloaded artifact may be kept for the next attempt (REQ-075.1, SCN-264). Interrupted work recovers through the existing recovery paths, as on a normal quit. Updating keeps `~/.peerspec`.

## 5. User control and network discipline (REQ-058.3, REQ-058.5)

- Settings shows the installed version, the available version and its notes, and offers Install, Postpone and a switch for update checks. Postponing reminds later only while checks are enabled (SCN-232).
- With checks disabled the app makes no update request, so SPEC-008's idle no-connection check holds unchanged (SCN-233).
- Update checks never start because a view rendered (SPEC-008 REQ-057.5); they run on a schedule owned by the host or on the user's request.
- The preferences are expected in `settings.toml` with no schema change; confirm at design review.
- Settings and the documentation already disclose provider and web-engine traffic (SPEC-008 REQ-058.5); they add the release origin.

## 6. Dependencies and supply chain

- The Tauri updater plugin (`tauri-plugin-updater`) passes SPEC-008's dependency gate (ADR-005, D27) and is recorded in `supply-chain/approvals.toml` when approved. It was planned for SPEC-008 increment 5 and was never added.
- SPEC-008 D29 moved the app to Tauri 3 alpha with the CEF runtime on Windows and Linux. Whether an updater plugin release exists for that Tauri version and runtime is **unverified**; tauri-specta had no Tauri 3 release (SPEC-008 T2.2), so this is checked first (T0 in the [tasks](tasks.md)).
- The release build signs update artifacts with the updater key in addition to the platform signing of SPEC-008 T5.3, and publishes the manifest to the release origin.

## 7. Risks

| Risk | Mitigation |
|---|---|
| A compromised release origin serves an old signed build as newer | `requireSignedVersion`, no downgrades, mismatched-manifest test (DR-37) |
| Updater key lost or leaked | Custody decision before the first signed update (Q2); a lost key forces manual reinstalls |
| No updater plugin for Tauri 3 with CEF | Checked in T0; if missing, the user decides between waiting, a pinned pre-release or another mechanism |
| A Chromium fix reaches users late because updates are postponed | Q3 |
| An update moves the shared macOS store past the native app's schema | Q4 |
| Until SPEC-013 ships, installed apps learn of nothing | Accepted by SPEC-008 D40 and D31: fixes ship as rebuilt signed installers |
